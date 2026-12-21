//! Compiles [`ScenarioIr`] into self-contained Dota 7.42a Lua VScript with inline assertions,
//! structured `ORACLE_JSON` property captures, and clean arena isolation between batched runs.

use crate::observe::fixed_to_f64;
use core::fmt::{self, Write as _};

use super::catalog::{
    MAP_HALF, deg_to_forward_xy, dota_control_modifier, dota_damage_type_const,
    dota_spawn_unit_name, dota_status_expr, dota_team_const, dotaoss_to_dota_xy, is_toggle_item,
    resolve_ability_key, resolve_hero_key, resolve_item_key,
};
use super::ir::{
    AssertionIr, AssertionKind, CheatOpIr, CheckpointIr, DamageKindIr, DotaBugRef, HeroSetupIr,
    ModifierSetupIr, OrderIr, Pos2, ScenarioIr, StatusFlagKind, StepIr, UnitSetupIr,
    UnsupportedReason, WaitEventIr,
};

/// Options controlling VScript code generation.
#[derive(Clone, Debug)]
pub struct VscriptOptions {
    /// Emit inline Lua comments explaining each timeline step and assertion.
    pub comments: bool,
    /// Extra settle ticks after the final step before running entity cleanup.
    pub settle_ticks: u32,
    /// Default FOW viewer radius around the scenario anchor when `all_vision` is enabled.
    pub vision_radius: i32,
}

impl Default for VscriptOptions {
    fn default() -> Self {
        Self {
            comments: true,
            settle_ticks: 2,
            vision_radius: 3000,
        }
    }
}

/// Reason a [`ScenarioIr`] could not be compiled to Dota 7.42a VScript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompileError {
    Unsupported(UnsupportedReason),
    UnknownHero(String),
    UnknownItem(String),
    UnknownAbility(String),
    UnknownActor(String),
    EmptyScenario,
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported(r) => write!(f, "scenario uses non-VScript feature: {r:?}"),
            Self::UnknownHero(k) => write!(f, "unknown hero key '{k}'"),
            Self::UnknownItem(k) => write!(f, "unknown item key '{k}'"),
            Self::UnknownAbility(k) => write!(f, "unknown ability key '{k}'"),
            Self::UnknownActor(id) => write!(f, "unknown actor reference '{id}'"),
            Self::EmptyScenario => write!(f, "scenario has no heroes or units"),
        }
    }
}

impl std::error::Error for CompileError {}

/// Compiles `scenario` into a clean, self-contained Dota 7.42a Lua VScript with inline assertions.
///
/// The emitted script works both standalone (`script_reload_code <file>.lua`) and inside the
/// headless batch runner (`_G.ORACLE_BATCH_MODE = true`, returning `{ name, run }`).
pub fn compile_to_vscript(
    scenario: &ScenarioIr,
    options: &VscriptOptions,
) -> Result<String, CompileError> {
    if let Some(reason) = &scenario.unsupported {
        return Err(CompileError::Unsupported(reason.clone()));
    }
    if scenario.setup.heroes.is_empty() && scenario.setup.units.is_empty() {
        return Err(CompileError::EmptyScenario);
    }
    validate_scenario(scenario)?;

    let mut out = String::with_capacity(8192);
    emit_header(&mut out, scenario);
    emit_runtime_helpers(&mut out);
    emit_scenario_body(&mut out, scenario, options);
    emit_footer(&mut out, scenario);
    Ok(out)
}

fn validate_scenario(scenario: &ScenarioIr) -> Result<(), CompileError> {
    let mut actors: Vec<&str> = Vec::new();
    for h in &scenario.setup.heroes {
        if resolve_hero_key(&h.hero_key).is_none() {
            return Err(CompileError::UnknownHero(h.hero_key.clone()));
        }
        for ab in &h.abilities {
            if resolve_ability_key(&ab.ability_key).is_none() {
                return Err(CompileError::UnknownAbility(ab.ability_key.clone()));
            }
        }
        for it in &h.items {
            if resolve_item_key(it).is_none() {
                return Err(CompileError::UnknownItem(it.clone()));
            }
        }
        if let Some(neutral) = &h.neutral_item {
            for key in core::iter::once(&neutral.artifact_key).chain(&neutral.enchantment_key) {
                if resolve_item_key(key).is_none() {
                    return Err(CompileError::UnknownItem(key.clone()));
                }
            }
        }
        actors.push(h.id.as_str());
    }
    for u in &scenario.setup.units {
        actors.push(u.id.as_str());
    }
    for step in &scenario.steps {
        match step {
            StepIr::Order {
                actor,
                order,
                expect_rejected,
            } => {
                check_actor(&actors, actor)?;
                validate_order(&actors, order)?;
                if expect_rejected.is_some() && matches!(order, OrderIr::Stop | OrderIr::Hold) {
                    return Err(not_observable(
                        "whether Dota rejects a stop or hold order: it changes nothing to observe",
                    ));
                }
            }
            StepIr::Cheat { op } => validate_cheat(&mut actors, op)?,
            StepIr::BindSummon {
                actor,
                owner,
                ability_key,
                ..
            } => {
                check_actor(&actors, owner)?;
                if resolve_ability_key(ability_key).is_none() {
                    return Err(CompileError::UnknownAbility(ability_key.clone()));
                }
                actors.push(actor.as_str());
            }
            StepIr::BindIllusion { actor, owner, .. } => {
                check_actor(&actors, owner)?;
                actors.push(actor.as_str());
            }
            StepIr::BindCourier { actor, owner } => {
                check_actor(&actors, owner)?;
                actors.push(actor.as_str());
            }
            StepIr::Checkpoint(cp) => {
                for a in &cp.capture_actors {
                    check_actor(&actors, a)?;
                }
                for a in &cp.assertions {
                    check_actor(&actors, &a.actor)?;
                    if let AssertionKind::VisibleTo { viewer, .. } = &a.kind {
                        check_actor(&actors, viewer)?;
                    }
                    if let AssertionKind::DamageTakenEq {
                        damage_kind: Some(_),
                        ..
                    }
                    | AssertionKind::DamageTakenRange {
                        damage_kind: Some(_),
                        ..
                    }
                    | AssertionKind::DamageTakenBeatRange {
                        damage_kind: Some(_),
                        ..
                    } = &a.kind
                    {
                        return Err(not_observable(
                            "damage of one type: Dota's entity_hurt event does not carry the damage type",
                        ));
                    }
                }
            }
            StepIr::WaitUntil { event, .. } => match event {
                WaitEventIr::Damage { victim, .. } => check_actor(&actors, victim)?,
                WaitEventIr::Status { actor, .. }
                | WaitEventIr::Effect { actor, .. }
                | WaitEventIr::Death { actor }
                | WaitEventIr::CastComplete { actor, .. }
                | WaitEventIr::ItemUsed { actor, .. }
                | WaitEventIr::Arrived { actor, .. }
                | WaitEventIr::HealthDecreased { actor, .. } => check_actor(&actors, actor)?,
                WaitEventIr::AbilityCooldownReady { actor, ability_key } => {
                    check_actor(&actors, actor)?;
                    if resolve_ability_key(ability_key).is_none() {
                        return Err(CompileError::UnknownAbility(ability_key.clone()));
                    }
                }
                WaitEventIr::ItemCooldownReady { actor, item_key } => {
                    check_actor(&actors, actor)?;
                    if resolve_item_key(item_key).is_none() {
                        return Err(CompileError::UnknownItem(item_key.clone()));
                    }
                }
                WaitEventIr::RuneGone { rune } => check_actor(&actors, rune)?,
            },
            StepIr::AdvanceTicks { .. } => {}
        }
    }
    Ok(())
}

/// A scenario check the real client gives no way to observe: the export fails instead of passing.
fn not_observable(what: &str) -> CompileError {
    CompileError::Unsupported(UnsupportedReason::Other(format!(
        "the oracle cannot check {what}"
    )))
}

fn check_actor(actors: &[&str], actor: &str) -> Result<(), CompileError> {
    if actors.contains(&actor) {
        Ok(())
    } else {
        Err(CompileError::UnknownActor(actor.to_string()))
    }
}

fn validate_order(actors: &[&str], order: &OrderIr) -> Result<(), CompileError> {
    match order {
        OrderIr::AttackUnit { target } => check_actor(actors, target),
        OrderIr::CastNoTarget { ability_key }
        | OrderIr::CastPoint { ability_key, .. }
        | OrderIr::CastVector { ability_key, .. }
        | OrderIr::ToggleAbility { ability_key }
        | OrderIr::ToggleAuto { ability_key }
        | OrderIr::LearnAbility { ability_key } => {
            if resolve_ability_key(ability_key).is_none() {
                return Err(CompileError::UnknownAbility(ability_key.clone()));
            }
            Ok(())
        }
        OrderIr::GiveItem { item_key, target } => {
            if resolve_item_key(item_key).is_none() {
                return Err(CompileError::UnknownItem(item_key.clone()));
            }
            check_actor(actors, target)
        }
        OrderIr::CastTarget {
            ability_key,
            target,
        }
        | OrderIr::CastVectorUnit {
            ability_key,
            target,
            ..
        } => {
            if resolve_ability_key(ability_key).is_none() {
                return Err(CompileError::UnknownAbility(ability_key.clone()));
            }
            check_actor(actors, target)
        }
        OrderIr::UseItemNoTarget { item_key }
        | OrderIr::UseItemPoint { item_key, .. }
        | OrderIr::ToggleItem { item_key }
        | OrderIr::BuyItem { item_key }
        | OrderIr::SellItem { item_key }
        | OrderIr::DropItem { item_key, .. } => {
            if resolve_item_key(item_key).is_none() {
                return Err(CompileError::UnknownItem(item_key.clone()));
            }
            Ok(())
        }
        OrderIr::UseItemTarget { item_key, target } => {
            if resolve_item_key(item_key).is_none() {
                return Err(CompileError::UnknownItem(item_key.clone()));
            }
            check_actor(actors, target)
        }
        OrderIr::MoveTo { .. }
        | OrderIr::AttackMove { .. }
        | OrderIr::Stop
        | OrderIr::Hold
        | OrderIr::LearnTalent { .. }
        | OrderIr::SwapItems { .. } => Ok(()),
    }
}

fn validate_cheat<'a>(actors: &mut Vec<&'a str>, op: &'a CheatOpIr) -> Result<(), CompileError> {
    match op {
        CheatOpIr::SetVitals { actor, .. }
        | CheatOpIr::SetPools { actor, .. }
        | CheatOpIr::SetFacing { actor, .. }
        | CheatOpIr::Teleport { actor, .. }
        | CheatOpIr::Dispel { actor, .. }
        | CheatOpIr::ResetCooldowns { actor, .. }
        | CheatOpIr::GrantUpgrade { actor, .. }
        | CheatOpIr::LevelUp { actor, .. }
        | CheatOpIr::MaxAbilities { actor }
        | CheatOpIr::Suicide { actor }
        | CheatOpIr::Respawn { actor }
        | CheatOpIr::Invulnerable { actor, .. }
        | CheatOpIr::DestroyUnit { actor } => check_actor(actors, actor),
        CheatOpIr::GrantItem { actor, item_key } => {
            check_actor(actors, actor)?;
            if resolve_item_key(item_key).is_none() {
                return Err(CompileError::UnknownItem(item_key.clone()));
            }
            Ok(())
        }
        CheatOpIr::LearnAbilityCheat { actor, ability_key } => {
            check_actor(actors, actor)?;
            if resolve_ability_key(ability_key).is_none() {
                return Err(CompileError::UnknownAbility(ability_key.clone()));
            }
            Ok(())
        }
        CheatOpIr::Hit {
            attacker, target, ..
        } => {
            if let Some(a) = attacker {
                check_actor(actors, a)?;
            }
            check_actor(actors, target)
        }
        CheatOpIr::ApplyControl { caster, target, .. }
        | CheatOpIr::ApplySpellImmunity { caster, target, .. } => {
            if let Some(c) = caster {
                check_actor(actors, c)?;
            }
            check_actor(actors, target)
        }
        CheatOpIr::SpawnUnit { unit } => {
            actors.push(unit.id.as_str());
            Ok(())
        }
        CheatOpIr::SpawnRune { id, .. } => {
            actors.push(id.as_str());
            Ok(())
        }
        CheatOpIr::PlantTree { .. }
        | CheatOpIr::TimeOfDay { .. }
        | CheatOpIr::MarkDamageWindow { .. } => Ok(()),
    }
}

fn lua_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn lua_vec(pos: Pos2) -> String {
    let (dx, dy) = dotaoss_to_dota_xy(pos);
    format!("ground_vec({dx}, {dy})")
}

fn emit_header(out: &mut String, scenario: &ScenarioIr) {
    writeln!(out, "-- Auto-generated Dota 7.42a VScript oracle scenario").expect("write to String");
    writeln!(out, "-- Scenario: {}", scenario.name).expect("write to String");
    if let Some(src) = &scenario.source {
        writeln!(out, "-- Source: {src}").expect("write to String");
    }
    writeln!(
        out,
        "-- Schema v{} | Heroes: {} | Steps: {} | Assertions: {}",
        scenario.schema_version,
        scenario.setup.heroes.len(),
        scenario.steps.len(),
        scenario.assertion_count()
    )
    .expect("write to String");
    let tp_off: Vec<&str> = scenario
        .setup
        .heroes
        .iter()
        .filter(|h| !h.teleport_requires_halt)
        .map(|h| h.id.as_str())
        .collect();
    if !tp_off.is_empty() {
        writeln!(
            out,
            "-- TP hold mode: ownerless (teleport_requires_halt=false) for [{}]",
            tp_off.join(", ")
        )
        .expect("write to String");
    }
    if !scenario.setup.all_vision {
        writeln!(out, "-- Vision mode: fog of war (dota_all_vision 0)").expect("write to String");
    }
    writeln!(out).expect("write to String");
}

fn emit_runtime_helpers(out: &mut String) {
    writeln!(out, "local MAP_HALF = {MAP_HALF:.1}").expect("write to String");
    out.push_str(
        r#"
local function json_escape(s)
  s = tostring(s)
  s = s:gsub("\\", "\\\\"):gsub('"', '\\"'):gsub("\n", "\\n"):gsub("\r", "\\r"):gsub("\t", "\\t")
  return '"' .. s .. '"'
end

local function json_encode(v)
  local tv = type(v)
  if v == nil then return "null" end
  if tv == "boolean" then return v and "true" or "false" end
  if tv == "number" then
    if v ~= v or v == math.huge or v == -math.huge then return "null" end
    return string.format("%.4f", v):gsub("0+$", ""):gsub("%.$", "")
  end
  if tv == "string" then return json_escape(v) end
  if tv == "table" then
    local n = #v
    local is_array = true
    local count = 0
    for k, _ in pairs(v) do
      count = count + 1
      if type(k) ~= "number" or k < 1 or k > n or math.floor(k) ~= k then
        is_array = false
      end
    end
    local parts = {}
    if is_array and count == n then
      for i = 1, n do parts[i] = json_encode(v[i]) end
      return "[" .. table.concat(parts, ",") .. "]"
    else
      local keys = {}
      for k, _ in pairs(v) do keys[#keys + 1] = tostring(k) end
      table.sort(keys)
      for i, k in ipairs(keys) do
        parts[i] = json_escape(k) .. ":" .. json_encode(v[k])
      end
      return "{" .. table.concat(parts, ",") .. "}"
    end
  end
  return json_escape(tostring(v))
end

local function emit_json(prefix, tbl)
  print(prefix .. " " .. json_encode(tbl))
end

-- The runner may move a whole scenario to another spot of Dota's map (`_G.ORACLE_SHIFT`, reported
-- with every run); every Dota position goes through `ground_vec` and every capture back out.
local ORACLE_SHIFT = _G.ORACLE_SHIFT or {x = 0, y = 0}

local function ground_vec(dx, dy)
  local v = Vector(dx + ORACLE_SHIFT.x, dy + ORACLE_SHIFT.y, 0)
  v.z = GetGroundHeight(v, nil)
  return v
end

local function safe_valid(u)
  return u ~= nil and not u:IsNull()
end

local function safe_alive(u)
  return safe_valid(u) and u.IsAlive ~= nil and u:IsAlive()
end

local function clear_auto_attributes(u)
  if not safe_valid(u) then return end
  local attr = u:FindAbilityByName("special_bonus_attributes")
  if attr and attr:GetLevel() > 0 then attr:SetLevel(0) end
  u:RemoveModifierByName("modifier_special_bonus_attributes")
  if u.CalculateStatBonus then u:CalculateStatBonus(true) end
end

local function find_item_by_name(u, name)
  if not safe_valid(u) then return nil end
  for slot = 0, 16 do
    local it = u:GetItemInSlot(slot)
    if it and not it:IsNull() and it:GetName() == name then
      return it
    end
  end
  return nil
end

local function item_in_inventory(u, target)
  if not safe_valid(u) or not safe_valid(target) then return false end
  for slot = 0, 16 do
    local it = u:GetItemInSlot(slot)
    if it == target then
      return true
    end
  end
  return false
end

local function read_magic_resist(u)
  if not safe_valid(u) then return 0 end
  local ok, val = pcall(function() return u:Script_GetMagicalArmorValue(nil) end)
  if ok and type(val) == "number" then return val end
  return 0
end

local function read_statuses(u)
  local out = {}
  if not safe_alive(u) then return out end
  if u:IsStunned() then out[#out + 1] = "stunned" end
  if u:IsSilenced() then out[#out + 1] = "silenced" end
  if u:IsRooted() then out[#out + 1] = "rooted" end
  if u:IsMuted() then out[#out + 1] = "muted" end
  if u:IsHexed() then out[#out + 1] = "hexed" end
  if u:IsDisarmed() then out[#out + 1] = "disarmed" end
  if u:IsAttackImmune()
    and not u:HasModifier("modifier_dark_willow_shadow_realm_buff")
    and not u:HasModifier("modifier_ringmaster_the_box_buff")
    and not u:HasModifier("modifier_phoenix_supernova_hiding")
    and not u:HasModifier("modifier_obsidian_destroyer_astral_imprisonment_prison")
  then out[#out + 1] = "ethereal" end
  if (u.IsDebuffImmune and u:IsDebuffImmune()) or u:IsMagicImmune() then out[#out + 1] = "debuff_immune" end
  if u:IsInvulnerable() then out[#out + 1] = "invulnerable" end
  if u:IsInvisible() then out[#out + 1] = "invisible" end
  if u:PassivesDisabled() then out[#out + 1] = "broken" end
  if u.IsTaunted and u:IsTaunted() then out[#out + 1] = "taunted" end
  if (u.IsPhased and u:IsPhased()) or (u.HasNoCollision and u:HasNoCollision()) or u:HasModifier("modifier_phased") then out[#out + 1] = "phased" end
  return out
end

local function capture_actor(name, u, dmg_total)
  if not safe_valid(u) or not u.IsAlive then
    return {
      actor = name, alive = false, hp = 0, max_hp = 0, mana = 0, max_mana = 0,
      pos = {x = 0, y = 0}, armor = 0, magic_resist = 0, move_speed = 0,
      attack_damage_min = 0, attack_damage_max = 0, statuses = {},
      damage_taken_total = math.floor((dmg_total or 0) + 0.5),
    }
  end
  local p = u:GetAbsOrigin()
  local alive = u:IsAlive()
  local dmin = u:GetBaseDamageMin()
  local dmax = u:GetBaseDamageMax()
  local bonus_ok, bonus = pcall(function() return u:GetAverageTrueAttackDamage(nil) end)
  if bonus_ok and type(bonus) == "number" then
    local spread = math.max(0, math.floor((dmax - dmin) / 2))
    dmin = math.floor(bonus - spread)
    dmax = math.ceil(bonus + spread)
  end
  return {
    actor = name,
    alive = alive,
    hp = alive and u:GetHealth() or 0,
    max_hp = u:GetMaxHealth(),
    mana = alive and u:GetMana() or 0,
    max_mana = u:GetMaxMana(),
    pos = {x = p.x + MAP_HALF - ORACLE_SHIFT.x, y = p.y + MAP_HALF - ORACLE_SHIFT.y},
    armor = u:GetPhysicalArmorValue(false),
    magic_resist = read_magic_resist(u),
    move_speed = u:GetIdealSpeed(),
    attack_damage_min = dmin,
    attack_damage_max = dmax,
    statuses = read_statuses(u),
    damage_taken_total = math.floor((dmg_total or 0) + 0.5),
  }
end

-- Puts a unit where the scenario says, the way Dota places units (FindClearSpaceForUnit). A spot
-- Dota will not stand a unit on (its hull overlaps blocked terrain, a tree or another unit) is a
-- setup error: a unit forced there with SetAbsOrigin can never move again.
local function place_exact(name, u, p)
  FindClearSpaceForUnit(u, p, true)
  local o = u:GetAbsOrigin()
  local dx, dy = o.x - p.x, o.y - p.y
  if math.abs(dx) > 0.01 or math.abs(dy) > 0.01 then
    error(string.format("%s cannot stand at DotaOSS (%.1f, %.1f): Dota's placement moves it by (%.1f, %.1f) off blocked terrain, a tree or a unit",
      name, p.x + MAP_HALF - ORACLE_SHIFT.x, p.y + MAP_HALF - ORACLE_SHIFT.y, dx, dy), 0)
  end
end

local function hero_gold(u)
  if not safe_valid(u) then return 0 end
  local pid = u:GetPlayerOwnerID()
  if pid ~= nil and pid >= 0 and PlayerResource then return PlayerResource:GetGold(pid) end
  return 0
end

local function count_items(u, name)
  local n = 0
  if not safe_valid(u) then return 0 end
  for slot = 0, 16 do
    local it = u:GetItemInSlot(slot)
    if it and not it:IsNull() and it:GetName() == name then n = n + 1 end
  end
  return n
end

-- What a unit looks like before an order, so the next tick can tell whether Dota took it.
local function order_state(u, kind, obj, name)
  if kind ~= "move" and kind ~= "attack" and kind ~= "buy" and not safe_valid(obj) then
    error("missing ability or item for " .. kind)
  end
  local s = { kind = kind, obj = obj, name = name, idle = u:IsIdle(), moving = u:IsMoving(),
    pos = u:GetAbsOrigin(), mana = u:GetMana(), gold = hero_gold(u), items = name and count_items(u, name) or 0 }
  if kind == "attack" then
    s.attacking, s.target = u:IsAttacking(), u:GetAttackTarget()
  elseif kind == "cast" or kind == "item" then
    s.active = obj:IsInAbilityPhase() or obj:IsChanneling() or u:GetCurrentActiveAbility() == obj
  end
  if obj ~= nil and not obj:IsNull() then
    s.cd = obj:GetCooldownTimeRemaining()
    s.level = obj:GetLevel()
    s.hidden = obj.IsHidden and obj:IsHidden() or false
    s.toggle = obj.GetToggleState and obj:GetToggleState() or false
    s.charges = obj.GetCurrentCharges and obj:GetCurrentCharges() or 0
    s.slot = obj.GetItemSlot and obj:GetItemSlot() or -1
  end
  return s
end

-- Whether Dota took an order: its effect on the unit, the ability or the item one tick later.
local function order_taken(u, s)
  if not safe_valid(u) then return nil end
  local obj = s.obj
  local started = (s.idle and not u:IsIdle()) or (not s.moving and u:IsMoving())
  if s.kind == "move" then
    if s.moving and u:IsMoving() then return nil end
    return started or (u:GetAbsOrigin() - s.pos):Length2D() > 0.5
  elseif s.kind == "attack" then
    local target = u:GetAttackTarget()
    if (s.attacking or s.target ~= nil) and target == s.target then return nil end
    return started or (not s.attacking and u:IsAttacking()) or (target ~= nil and target ~= s.target)
  elseif s.kind == "cast" or s.kind == "item" then
    if obj:IsNull() then return s.kind == "item" end
    local active = obj:IsInAbilityPhase() or obj:IsChanneling() or u:GetCurrentActiveAbility() == obj
    if s.active and active then return nil end
    return started or active
      or obj:GetCooldownTimeRemaining() > s.cd + 0.01 or u:GetMana() < s.mana - 0.5
      or (obj.IsHidden and obj:IsHidden() ~= s.hidden)
      or (obj.GetToggleState and obj:GetToggleState() ~= s.toggle)
      or (obj.GetCurrentCharges and obj:GetCurrentCharges() ~= s.charges) or false
  elseif s.kind == "learn" then
    return obj ~= nil and not obj:IsNull() and obj:GetLevel() > s.level
  elseif s.kind == "buy" then
    return hero_gold(u) < s.gold or count_items(u, s.name) > s.items
  elseif s.kind == "sell" or s.kind == "drop" then
    if obj:IsNull() or count_items(u, s.name) < s.items then return true end
    -- Even a legal in-shop sale can be a no-op on a dedicated server. An unchanged
    -- item alone cannot prove the order was rejected. A drop may still be approaching.
    return nil
  elseif s.kind == "swap" then
    return obj ~= nil and not obj:IsNull() and obj:GetItemSlot() ~= s.slot
  end
  return false
end
"#,
    );
}

/// Ticks between creating the scenario's units and its first step.
const SETUP_SETTLE_TICKS: u32 = 1;

fn emit_scenario_body(out: &mut String, scenario: &ScenarioIr, options: &VscriptOptions) {
    let sc_name = lua_str(&scenario.name);
    writeln!(out, "local function run_scenario(on_done)").expect("write to String");
    writeln!(out, "  local scenario_name = {sc_name}").expect("write to String");
    writeln!(out, "  local actors = {{}}").expect("write to String");
    writeln!(out, "  local spawned = {{}}").expect("write to String");
    writeln!(out, "  local temp_trees = {{}}").expect("write to String");
    writeln!(out, "  local fow_viewers = {{}}").expect("write to String");
    writeln!(out, "  local wait_elapsed = 0").expect("write to String");
    writeln!(out, "  local damage_taken = {{}}").expect("write to String");
    writeln!(out, "  local damage_taken_by_infl = {{}}").expect("write to String");
    writeln!(out, "  local damage_windows = {{}}").expect("write to String");
    writeln!(out, "  local damage_windows_by_infl = {{}}").expect("write to String");
    writeln!(out, "  local checkpoint_hp = {{}}").expect("write to String");
    writeln!(out, "  local checkpoint_xp = {{}}").expect("write to String");
    writeln!(out, "  local last_order_rejected = {{}}").expect("write to String");
    writeln!(out, "  local last_ready_elapsed = {{}}").expect("write to String");
    writeln!(out, "  local pending_order_checks = {{}}").expect("write to String");
    writeln!(out, "  local damage_hits = {{}}").expect("write to String");
    writeln!(out, "  local damage_hits_by_infl = {{}}").expect("write to String");
    writeln!(out, "  local damage_windows_hits = {{}}").expect("write to String");
    writeln!(out, "  local damage_windows_hits_by_infl = {{}}").expect("write to String");
    writeln!(out, "  local pre_cast_snap = {{}}").expect("write to String");
    writeln!(out, "  local pre_item_snap = {{}}").expect("write to String");
    writeln!(out, "  local pre_dmg_snap = nil").expect("write to String");
    writeln!(out, "  local pre_dmg_infl_snap = nil").expect("write to String");
    writeln!(out, "  local function snap_pre_order_dmg()").expect("write to String");
    writeln!(
        out,
        "    local dt = {{}}; for k, v in pairs(damage_taken) do dt[k] = v end"
    )
    .expect("write to String");
    writeln!(
        out,
        "    local di = {{}}; for k, m in pairs(damage_taken_by_infl) do local c = {{}}; for ik, iv in pairs(m) do c[ik] = iv end; di[k] = c end"
    ).expect("write to String");
    writeln!(out, "    pre_dmg_snap = dt; pre_dmg_infl_snap = di").expect("write to String");
    writeln!(out, "  end").expect("write to String");
    writeln!(out, "  local ent_to_actor = {{}}").expect("write to String");
    writeln!(
        out,
        "  local expected_checks = {}",
        scenario.assertion_count()
    )
    .expect("write to String");
    writeln!(out, "  local raw_read_count = {}", scenario.raw_reads.len())
        .expect("write to String");
    writeln!(out, "  local assertions_total = 0").expect("write to String");
    writeln!(out, "  local assertions_passed = 0").expect("write to String");
    writeln!(out, "  local assertions_failed = 0").expect("write to String");
    writeln!(out, "  local assertions_xfail = 0").expect("write to String");
    writeln!(out, "  local assertions_xpass = 0").expect("write to String");
    if let Some(bug) = &scenario.expected_dota_bug {
        writeln!(
            out,
            "  local scenario_dota_bug = {{ id = {}, reason = {} }}",
            lua_str(&bug.id),
            lua_str(&bug.reason)
        )
        .expect("write to String");
    } else {
        writeln!(out, "  local scenario_dota_bug = nil").expect("write to String");
    }
    writeln!(out, "  local fatal_error = nil").expect("write to String");
    let hz = dotaoss_proto::TickRate::DOTA.per_second();
    writeln!(out, "  local tick_duration = 1.0 / {hz}.0").expect("write to String");
    writeln!(out, "  local current_tick = 0").expect("write to String");
    writeln!(out, "  local anchor = {}", lua_vec(scenario.setup.anchor)).expect("write to String");

    // Snapshot pre-existing entities around arena so cleanup only removes entities spawned during this scenario.
    out.push_str(
        r#"  local pre_existing = {}
  for _, e in ipairs(Entities:FindAllInSphere(anchor, 4500)) do
    if safe_valid(e) then pre_existing[e:entindex()] = true end
  end

  local function record_assert(cp, aid, actor, prop, passed, expected, actual, bug_id, bug_reason)
    assertions_total = assertions_total + 1
    local eff_bug = nil
    if bug_id ~= nil then
      eff_bug = { id = bug_id, reason = bug_reason or "" }
    elseif scenario_dota_bug ~= nil then
      eff_bug = scenario_dota_bug
    end
    local outcome = passed and "pass" or "fail"
    if eff_bug ~= nil then
      if passed then
        assertions_passed = assertions_passed + 1
        assertions_xpass = assertions_xpass + 1
        outcome = "xpass"
      else
        assertions_xfail = assertions_xfail + 1
        outcome = "xfail"
      end
    else
      if passed then
        assertions_passed = assertions_passed + 1
      else
        assertions_failed = assertions_failed + 1
      end
    end
    local payload = {
      type = "assert",
      scenario = scenario_name,
      checkpoint = cp,
      id = aid,
      actor = actor,
      property = prop,
      passed = passed,
      outcome = outcome,
      expected = tostring(expected),
      actual = tostring(actual),
      tick = current_tick,
    }
    if eff_bug ~= nil then
      payload.expected_dota_bug = eff_bug
    end
    emit_json("ORACLE_JSON", payload)
  end

  local function assert_eq(cp, aid, actor, prop, actual, expected, bug_id, bug_reason)
    record_assert(cp, aid, actor, prop, actual == expected, expected, actual, bug_id, bug_reason)
  end

  local function assert_range(cp, aid, actor, prop, actual, lo, hi, bug_id, bug_reason, source)
    local ok = type(actual) == "number" and actual >= lo and actual <= hi
    local expected = string.format("[%s, %s]", tostring(lo), tostring(hi))
    if source then expected = expected .. " from " .. source end
    record_assert(cp, aid, actor, prop, ok, expected, actual, bug_id, bug_reason)
  end

  local function assert_bool(cp, aid, actor, prop, actual, expected, bug_id, bug_reason)
    local b = actual and true or false
    record_assert(cp, aid, actor, prop, b == expected, expected, b, bug_id, bug_reason)
  end

  -- The Dota side sees floats. Keep the source of each rounding interval here,
  -- so an exported case cannot supply a free margin.
  local function float_step(value)
    if value == 0 then return 0 end
    local _, exponent = math.frexp(math.abs(value))
    return 2^(exponent - 24)
  end

  local function assert_stat(cp, aid, actor, prop, actual, expected, ...)
    -- One floating-point step and the truncation of the Q16.16 projection.
    local step = float_step(expected) + 1/65536
    assert_range(cp, aid, actor, prop, actual, expected - step, expected + step, ...)
  end

  local function assert_cooldown(cp, aid, actor, prop, actual, expected, ...)
    -- The engine subtracts game time from a floating-point expiry. Ready is exact.
    local step = expected == 0 and 0 or float_step(GameRules:GetGameTime() + expected)
    assert_range(cp, aid, actor, prop, actual, expected - step, expected + step, ...)
  end

  local function assert_cooldown_10hz(cp, aid, actor, prop, actual, lo, hi, ...)
    -- Live Dota 7.42a steps cooldown getters on a 10 Hz think clock anchored at cast/use + 1 tick
    -- and ends cooldowns up to 4 ticks after nominal expiry (probe P-06). Callers must read on
    -- live's 0.1 s grid (multiples of 3 ticks from cast/use): off-grid reads quantize down up to
    -- ~0.09 s below nominal and are rejected by this lag-only window (0.002 s float32 epsilon
    -- below `lo`, up to 4 ticks = +0.135 s above `hi`).
    local adj_lo = math.max(0, lo - 0.002)
    local adj_hi = hi + (4.0 / 30.0) + 0.002
    assert_range(cp, aid, actor, prop, actual, adj_lo, adj_hi, ...)
  end

  local function assert_cooldown_ready_10hz(cp, aid, actor, prop, actual, lo, hi, ...)
    -- `IsCooldownReady()` flips true 0..4 ticks after nominal expiry on live's 10 Hz clock (P-06).
    -- Lag-only: zero early slack (0.002 s float32 representation epsilon only) and up to 4 ticks lag.
    local adj_lo = math.max(0, lo - 0.002)
    local adj_hi = hi + (4.0 / 30.0) + 0.002
    assert_range(cp, aid, actor, prop, actual, adj_lo, adj_hi, ...)
  end

  local function assert_missing_ability(cp, aid, actor, prop, expected, ability_key, bug_id, bug_reason)
    record_assert(cp, aid, actor, prop, false, expected, "missing ability: " .. tostring(ability_key), bug_id, bug_reason)
  end

  local function assert_whole(cp, aid, actor, prop, actual, expected, ...)
    -- Whole-number displays can differ by a final fractional point. Death is exact.
    local step = (prop == "hp" and (actual == 0 or expected == 0)) and 0 or 1
    assert_range(cp, aid, actor, prop, actual, expected - step, expected + step, ...)
  end

  -- Each hit and the final sum can round by half a point. Never absorb a missing hit.
  local function damage_rounding(hits) return 0.5 * ((hits or 0) + 1) end

  local function resolve_order_checks()
    local keep = {}
    for _, c in ipairs(pending_order_checks) do
      if current_tick >= c.due then
        local taken = order_taken(c.unit, c.obs)
        if taken == nil then
          if c.expect_rejected ~= nil then
            error("cannot determine outcome of " .. c.obs.kind .. " order for " .. c.actor)
          end
          raw_read_count = raw_read_count + 1
        else
          last_order_rejected[c.actor] = not taken
          if c.expect_rejected ~= nil then
            assert_bool("order", "order_rejected_" .. c.due, c.actor, "order_rejected." .. c.obs.kind, not taken, c.expect_rejected)
          end
        end
      else
        keep[#keep + 1] = c
      end
    end
    pending_order_checks = keep
  end

  local hurt_listener = ListenToGameEvent("entity_hurt", function(ev)
    local vid = ev.entindex_killed
    local name = vid and ent_to_actor[vid] or nil
    if name then
      local dmg = ev.damage or 0
      damage_taken[name] = (damage_taken[name] or 0) + dmg
      damage_hits[name] = (damage_hits[name] or 0) + 1
      local infl_key = "__attack__"
      if ev.entindex_inflictor then
        local inf = EntIndexToHScript(ev.entindex_inflictor)
        if inf and not inf:IsNull() and inf.GetAbilityName then
          infl_key = inf:GetAbilityName()
        end
      end
      local map = damage_taken_by_infl[name]
      if not map then map = {}; damage_taken_by_infl[name] = map end
      map[infl_key] = (map[infl_key] or 0) + dmg
      local hits = damage_hits_by_infl[name]
      if not hits then hits = {}; damage_hits_by_infl[name] = hits end
      hits[infl_key] = (hits[infl_key] or 0) + 1
    end
  end, nil)

  local function cleanup()
    if hurt_listener then
      StopListeningToGameEvent(hurt_listener)
      hurt_listener = nil
    end
    for _, t in ipairs(temp_trees) do
      if safe_valid(t) then UTIL_Remove(t) end
    end
    for _, u in ipairs(spawned) do
      if safe_valid(u) then UTIL_Remove(u) end
    end
    for _, e in ipairs(Entities:FindAllInSphere(anchor, 4500)) do
      if safe_valid(e) and not pre_existing[e:entindex()] then
        local cn = e:GetClassname()
        if cn == "dota_item_drop" or cn == "npc_dota_creature" or cn == "npc_dota_ward_base"
           or cn == "npc_dota_ward_base_truesight" or string.find(cn, "npc_dota_") then
          UTIL_Remove(e)
        end
      end
    end
    if GridNav and GridNav.RegrowAllTrees then
      GridNav:RegrowAllTrees()
    end
    for _, fv in ipairs(fow_viewers) do
      if RemoveFOWViewer and fv[2] ~= nil then RemoveFOWViewer(fv[1], fv[2]) end
    end
    Convars:SetInt("dota_all_vision", 1)
    if SendToServerConsole then SendToServerConsole("dota_all_vision 1") end
  end

  -- Reuse a bounded pool of bot seats per team (<= 24/team; Dota caps ~28 bot seats/team) so
  -- large multi-case batches never exhaust player controllers.
  local MAX_SEATS_PER_TEAM = 24
  local function ensure_seat_owner(team, slot)
    _G.__oracle_team_seats = _G.__oracle_team_seats or {}
    local pool = _G.__oracle_team_seats[team]
    if not pool then
      pool = {}
      _G.__oracle_team_seats[team] = pool
    end
    local idx = (slot % MAX_SEATS_PER_TEAM) + 1
    local pid = pool[idx]
    if pid ~= nil then
      local p = PlayerResource and PlayerResource:GetPlayer(pid) or nil
      if p ~= nil then return p end
    end
    if GameRules and GameRules.AddBotPlayerWithEntityScript then
      local key = tostring(team) .. ":" .. tostring(idx)
      local ok, bot = pcall(function()
        return GameRules:AddBotPlayerWithEntityScript("npc_dota_hero_wisp", "oracle_" .. key, team, "", false)
      end)
      if ok and bot and not bot:IsNull() then
        local bpid = bot:GetPlayerOwnerID()
        UTIL_Remove(bot)
        if bpid ~= nil and bpid >= 0 then
          pool[idx] = bpid
          return PlayerResource and PlayerResource:GetPlayer(bpid) or nil
        end
      end
    end
    return nil
  end
"#,
    );

    // Arena setup (tree regrow, vision, time of day, heroes, units, trees).
    // Attach the step thinker to `dota_gamerules` (a map-load entity at entindex ~93, permanently
    // lower than every hero/unit spawned in any batch case), so Dota always runs `oracle_step`
    // before the scenario's units even after edict recycling across large multi-case batches.
    writeln!(
        out,
        "  local thinker = (Entities and Entities.FindByClassname) and Entities:FindByClassname(nil, \"dota_gamerules\") or nil\n  local thinker_owned = false\n  if not safe_valid(thinker) then\n    thinker = SpawnEntityFromTableSynchronous(\"info_target\", {{targetname = \"oracle_thinker\"}})\n    thinker_owned = true\n  end"
    ).expect("write to String");
    writeln!(out, "  local setup_ok, setup_err = pcall(function()").expect("write to String");
    writeln!(
        out,
        "    if GridNav and GridNav.RegrowAllTrees then GridNav:RegrowAllTrees() end"
    )
    .expect("write to String");
    if scenario.setup.heroes.iter().any(|h| h.no_auto_attack) {
        writeln!(
            out,
            "    Convars:SetInt(\"dota_player_units_auto_attack_mode\", 0)"
        )
        .expect("write to String");
        writeln!(
            out,
            "    Convars:SetInt(\"dota_player_units_auto_attack_after_spell\", 0)"
        )
        .expect("write to String");
    }
    if scenario.setup.all_vision {
        let dur_secs = (scenario.total_ticks() / u32::from(hz)).max(1) + 30;
        let r = options.vision_radius;
        writeln!(out, "    Convars:SetInt(\"dota_all_vision\", 1)").expect("write to String");
        writeln!(
            out,
            "    if SendToServerConsole then SendToServerConsole(\"dota_all_vision 1\") end"
        )
        .expect("write to String");
        writeln!(
            out,
            "    fow_viewers[#fow_viewers + 1] = {{ DOTA_TEAM_GOODGUYS, AddFOWViewer(DOTA_TEAM_GOODGUYS, anchor, {r}, {dur_secs}, false) }}"
        )
        .expect("write to String");
        writeln!(
            out,
            "    fow_viewers[#fow_viewers + 1] = {{ DOTA_TEAM_BADGUYS, AddFOWViewer(DOTA_TEAM_BADGUYS, anchor, {r}, {dur_secs}, false) }}"
        )
        .expect("write to String");
    } else {
        writeln!(out, "    Convars:SetInt(\"dota_all_vision\", 0)").expect("write to String");
        writeln!(
            out,
            "    if SendToServerConsole then SendToServerConsole(\"dota_all_vision 0\") end"
        )
        .expect("write to String");
    }
    // Unconditionally reset time of day (day = 0.25 unless night == Some(true)) so prior
    // night cases in a batch never bleed into later daytime scenarios.
    let tod = if scenario.setup.night == Some(true) {
        "0.75"
    } else {
        "0.25"
    };
    writeln!(out, "    GameRules:SetTimeOfDay({tod})").expect("write to String");
    let mut rad_slot = 0usize;
    let mut dire_slot = 0usize;
    for hero in &scenario.setup.heroes {
        let team_slot = match hero.team {
            super::ir::TeamIr::Radiant => {
                let s = rad_slot;
                rad_slot += 1;
                s
            }
            super::ir::TeamIr::Dire | super::ir::TeamIr::Neutral => {
                let s = dire_slot;
                dire_slot += 1;
                s
            }
        };
        emit_hero_setup(out, hero, team_slot, options.comments);
    }
    for hero in &scenario.setup.heroes {
        emit_hero_post_modifiers(out, hero, &scenario.setup.heroes);
    }
    for unit in &scenario.setup.units {
        emit_unit_setup(out, unit, "    ");
    }
    for tree in &scenario.setup.trees {
        writeln!(
            out,
            "    do local t = CreateTempTree({}, {:.2}); if t then temp_trees[#temp_trees + 1] = t end end",
            lua_vec(tree.pos),
            tree.duration_secs.max(1.0)
        ).expect("write to String");
    }
    writeln!(out, "  end)").expect("write to String");
    out.push_str(
        r#"  if not setup_ok then
    fatal_error = "setup: " .. tostring(setup_err)
    cleanup()
    if safe_valid(thinker) then
      thinker:SetContextThink("oracle_step", nil, 0)
      if thinker_owned then UTIL_Remove(thinker) end
    end
    emit_json("ORACLE_CASE_RESULT", {
      scenario = scenario_name, passed = false,
      assertions_total = assertions_total, assertions_passed = assertions_passed,
      assertions_failed = assertions_failed, ticks = current_tick, error = fatal_error,
    })
    if on_done then on_done() end
    return
  end
"#,
    );

    // Compile scenario steps into a causal event-driven step machine (zero fixed magic padding).
    writeln!(out, "  local steps = {{}}").expect("write to String");
    // Dota 7.42a loses the first tick of an order given on the first frame after a unit is
    // created (a walk ends one tick short): one tick passes between setup and the first step.
    writeln!(
        out,
        "  steps[#steps + 1] = {{ kind = \"advance\", ticks = {SETUP_SETTLE_TICKS} }}"
    )
    .expect("write to String");
    for (step_idx, step) in scenario.steps.iter().enumerate() {
        // An accepted `UseItem*`/`ToggleItem` order followed immediately by a 1-tick sync and
        // `WaitUntil(ItemUsed)` executes synchronously inside Dota's `ExecuteOrderFromTable`:
        // advancing 1 tick before `ItemUsed` shifts instant items +1 tick late relative to
        // `DotaOSS`. Polling `ItemUsed` starting on the order tick resolves instant items at
        // `dt = 0` (matching `DotaOSS`) while non-instant items still wait tick-by-tick.
        if let StepIr::AdvanceTicks { ticks: 1 } = step
            && step_idx > 0
            && let Some(StepIr::Order {
                actor: order_actor,
                order:
                    OrderIr::UseItemNoTarget { item_key }
                    | OrderIr::UseItemTarget { item_key, .. }
                    | OrderIr::UseItemPoint { item_key, .. }
                    | OrderIr::ToggleItem { item_key },
                expect_rejected: None,
            }) = scenario.steps.get(step_idx - 1)
            && let Some(StepIr::WaitUntil {
                event:
                    WaitEventIr::ItemUsed {
                        actor: wait_actor,
                        item_key: wait_item,
                    },
                ..
            }) = scenario.steps.get(step_idx + 1)
            && wait_actor == order_actor
            && wait_item == item_key
        {
            continue;
        }
        match step {
            StepIr::AdvanceTicks { ticks } => {
                if *ticks > 0 {
                    writeln!(
                        out,
                        "  steps[#steps + 1] = {{ kind = \"advance\", ticks = {ticks} }}"
                    )
                    .expect("write to String");
                }
            }
            StepIr::WaitUntil { event, max_ticks } => {
                emit_wait_step(out, event, (*max_ticks).max(1), options.comments);
            }
            StepIr::Order {
                actor,
                order,
                expect_rejected,
            } => {
                writeln!(
                    out,
                    "  steps[#steps + 1] = {{ kind = \"exec\", fn = function()"
                )
                .expect("write to String");
                emit_order(out, actor, order, *expect_rejected, options.comments);
                writeln!(out, "  end }}").expect("write to String");
            }
            StepIr::Cheat { op } => {
                writeln!(
                    out,
                    "  steps[#steps + 1] = {{ kind = \"exec\", fn = function()"
                )
                .expect("write to String");
                emit_cheat(out, op, options.comments);
                writeln!(out, "  end }}").expect("write to String");
            }
            StepIr::Checkpoint(cp) => {
                writeln!(
                    out,
                    "  steps[#steps + 1] = {{ kind = \"exec\", fn = function()"
                )
                .expect("write to String");
                emit_checkpoint(out, cp, options.comments);
                writeln!(out, "  end }}").expect("write to String");
            }
            StepIr::BindSummon {
                actor,
                owner,
                unit_key,
                ordinal,
                ..
            } => emit_summon_binding(out, actor, owner, unit_key, *ordinal),
            StepIr::BindIllusion {
                actor,
                owner,
                ordinal,
            } => emit_illusion_binding(out, actor, owner, *ordinal),
            StepIr::BindCourier { actor, owner } => emit_courier_binding(out, actor, owner),
        }
    }
    if options.settle_ticks > 0 {
        writeln!(
            out,
            "  steps[#steps + 1] = {{ kind = \"advance\", ticks = {} }}",
            options.settle_ticks
        )
        .expect("write to String");
    }

    out.push_str(
        r#"  local think_order_ok = true
  for _, u in pairs(actors) do
    if safe_valid(u) and u:entindex() < thinker:entindex() then think_order_ok = false end
  end
  local step_idx = 1
  local wait_rem = 0
  local wait_ctx = nil

  local function finish_case()
    if not fatal_error and assertions_total ~= expected_checks then
      fatal_error = string.format("incomplete checks: expected %d, ran %d", expected_checks, assertions_total)
    end
    cleanup()
    if safe_valid(thinker) then
      thinker:SetContextThink("oracle_step", nil, 0)
      if thinker_owned then UTIL_Remove(thinker) end
    end
    local res = {
      scenario = scenario_name,
      passed = (fatal_error == nil and assertions_failed == 0),
      assertions_total = assertions_total,
      assertions_passed = assertions_passed,
      assertions_failed = assertions_failed,
      assertions_xfail = assertions_xfail,
      assertions_xpass = assertions_xpass,
      ticks = current_tick,
      error = fatal_error,
      think_order_ok = think_order_ok,
      raw_read_count = raw_read_count,
    }
    if scenario_dota_bug ~= nil then
      res.expected_dota_bug = scenario_dota_bug
    end
    emit_json("ORACLE_CASE_RESULT", res)
    if on_done then on_done() end
  end

  thinker:SetContextThink("oracle_step", function()
    local ok_checks, err_checks = pcall(resolve_order_checks)
    if not ok_checks then
      fatal_error = string.format("tick %d order check: %s", current_tick, tostring(err_checks))
      finish_case()
      return nil
    end
    while step_idx <= #steps do
      local st = steps[step_idx]
      if st.kind == "exec" then
        local ok, err = pcall(st.fn)
        if not ok then
          fatal_error = string.format("tick %d step %d: %s", current_tick, step_idx, tostring(err))
          finish_case()
          return nil
        end
        step_idx = step_idx + 1
      elseif st.kind == "advance" then
        if wait_ctx == nil then
          wait_rem = st.ticks
          wait_ctx = true
        end
        if wait_rem <= 0 then
          wait_ctx = nil
          step_idx = step_idx + 1
        else
          wait_rem = wait_rem - 1
          current_tick = current_tick + 1
          return tick_duration
        end
      elseif st.kind == "wait" then
        if wait_ctx == nil then
          wait_ctx = {}
          wait_elapsed = 0
          if st.init then
            local ok, err = pcall(st.init, wait_ctx)
            if not ok then
              fatal_error = string.format("tick %d wait init: %s", current_tick, tostring(err))
              finish_case()
              return nil
            end
          end
        end
        local ok, satisfied = pcall(st.done, wait_ctx)
        if not ok then
          fatal_error = string.format("tick %d wait check: %s", current_tick, tostring(satisfied))
          finish_case()
          return nil
        end
        if not satisfied and wait_elapsed >= st.max_ticks then
          fatal_error = string.format("tick %d step %d wait timed out after %d ticks", current_tick, step_idx, wait_elapsed)
          finish_case()
          return nil
        end
        if satisfied then
          wait_ctx = nil
          step_idx = step_idx + 1
        else
          wait_elapsed = wait_elapsed + 1
          current_tick = current_tick + 1
          return tick_duration
        end
      else
        step_idx = step_idx + 1
      end
    end
    if #pending_order_checks > 0 then
      current_tick = current_tick + 1
      return tick_duration
    end
    finish_case()
    return nil
  end, tick_duration)
end
"#,
    );
}

/// Binds the `ordinal`-th (by entity index) live unit named `unit_key` that `owner` owns, waiting
/// up to 90 ticks for it; the case errors when it never appears, it never spawns a substitute.
fn emit_summon_binding(out: &mut String, actor: &str, owner: &str, unit_key: &str, ordinal: u8) {
    let (actor, owner, key) = (lua_str(actor), lua_str(owner), lua_str(unit_key));
    let index = u16::from(ordinal) + 1;
    writeln!(
        out,
        "  steps[#steps + 1] = {{ kind = \"wait\", max_ticks = 90,"
    )
    .expect("write to String");
    writeln!(out, "    done = function(ctx)").expect("write to String");
    writeln!(out, "      local owner = actors[{owner}]").expect("write to String");
    writeln!(out, "      local matches = {{}}").expect("write to String");
    writeln!(
        out,
        "      for _, u in ipairs(FindUnitsInRadius(owner:GetTeamNumber(), owner:GetAbsOrigin(), nil, FIND_UNITS_EVERYWHERE, DOTA_UNIT_TARGET_TEAM_FRIENDLY, DOTA_UNIT_TARGET_ALL, DOTA_UNIT_TARGET_FLAG_INVULNERABLE + DOTA_UNIT_TARGET_FLAG_OUT_OF_WORLD, FIND_ANY_ORDER, false)) do"
    ).expect("write to String");
    writeln!(
        out,
        "        if u ~= owner and u:GetUnitName() == {key} and (u:GetOwnerEntity() == owner or u:GetPlayerOwnerID() == owner:GetPlayerOwnerID()) then matches[#matches + 1] = u end"
    ).expect("write to String");
    writeln!(out, "      end").expect("write to String");
    writeln!(
        out,
        "      table.sort(matches, function(a, b) return a:entindex() < b:entindex() end)"
    )
    .expect("write to String");
    writeln!(
        out,
        "      local u = matches[{index}]; if not safe_alive(u) then return false end"
    )
    .expect("write to String");
    writeln!(
        out,
        "      actors[{actor}] = u; ent_to_actor[u:entindex()] = {actor}; damage_taken[{actor}] = 0; spawned[#spawned + 1] = u"
    ).expect("write to String");
    writeln!(out, "      return true").expect("write to String");
    writeln!(out, "    end }}").expect("write to String");
    writeln!(
        out,
        "  steps[#steps + 1] = {{ kind = \"exec\", fn = function() if not safe_alive(actors[{actor}]) then error(\"owned summon binding failed: \" .. {key}) end end }}"
    ).expect("write to String");
}

/// Binds the `ordinal`-th (by entity index) live illusion of `owner`'s hero, waiting up to 30
/// ticks for it; the case errors when it never appears.
fn emit_illusion_binding(out: &mut String, actor: &str, owner: &str, ordinal: u8) {
    let (actor, owner) = (lua_str(actor), lua_str(owner));
    let index = u16::from(ordinal) + 1;
    writeln!(
        out,
        "  steps[#steps + 1] = {{ kind = \"wait\", max_ticks = 30,"
    )
    .expect("write to String");
    writeln!(out, "    done = function(ctx)").expect("write to String");
    writeln!(out, "      local owner = actors[{owner}]").expect("write to String");
    writeln!(out, "      local matches = {{}}").expect("write to String");
    writeln!(
        out,
        "      for _, u in ipairs(FindUnitsInRadius(owner:GetTeamNumber(), owner:GetAbsOrigin(), nil, FIND_UNITS_EVERYWHERE, DOTA_UNIT_TARGET_TEAM_FRIENDLY, DOTA_UNIT_TARGET_ALL, DOTA_UNIT_TARGET_FLAG_INVULNERABLE + DOTA_UNIT_TARGET_FLAG_OUT_OF_WORLD, FIND_ANY_ORDER, false)) do"
    ).expect("write to String");
    writeln!(
        out,
        "        if u ~= owner and u:IsIllusion() and u:GetUnitName() == owner:GetUnitName() and u:GetPlayerOwnerID() == owner:GetPlayerOwnerID() then matches[#matches + 1] = u end"
    ).expect("write to String");
    writeln!(out, "      end").expect("write to String");
    writeln!(
        out,
        "      table.sort(matches, function(a, b) return a:entindex() < b:entindex() end)"
    )
    .expect("write to String");
    writeln!(
        out,
        "      local u = matches[{index}]; if not safe_alive(u) then return false end"
    )
    .expect("write to String");
    writeln!(
        out,
        "      actors[{actor}] = u; ent_to_actor[u:entindex()] = {actor}; damage_taken[{actor}] = 0; spawned[#spawned + 1] = u"
    ).expect("write to String");
    writeln!(out, "      return true").expect("write to String");
    writeln!(out, "    end }}").expect("write to String");
    writeln!(
        out,
        "  steps[#steps + 1] = {{ kind = \"exec\", fn = function() if not safe_alive(actors[{actor}]) then error(\"illusion binding failed\") end end }}"
    ).expect("write to String");
}

fn emit_courier_binding(out: &mut String, actor: &str, owner: &str) {
    let (actor, owner) = (lua_str(actor), lua_str(owner));
    writeln!(
        out,
        "  steps[#steps + 1] = {{ kind = \"exec\", fn = function()"
    )
    .expect("write to String");
    writeln!(out, "    local owner = actors[{owner}]").expect("write to String");
    writeln!(
        out,
        "    if not safe_valid(owner) then error(\"courier owner missing\") end"
    )
    .expect("write to String");
    writeln!(out, "    local pid = owner:GetPlayerOwnerID()").expect("write to String");
    writeln!(out, "    local ctrl = owner:GetPlayerOwner()").expect("write to String");
    writeln!(
        out,
        "    local c = ctrl and ctrl:SpawnCourierAtPosition(owner:GetAbsOrigin()) or nil"
    )
    .expect("write to String");
    writeln!(
        out,
        "    if not safe_valid(c) then error(\"courier spawn failed\") end"
    )
    .expect("write to String");
    writeln!(out, "    c:SetControllableByPlayer(pid, true)").expect("write to String");
    writeln!(
        out,
        "    actors[{actor}] = c; ent_to_actor[c:entindex()] = {actor}; damage_taken[{actor}] = 0; spawned[#spawned + 1] = c"
    ).expect("write to String");
    writeln!(out, "  end }}").expect("write to String");
}

fn lua_rune_const(kind: &str) -> &'static str {
    match kind {
        "amplify_damage" => "DOTA_RUNE_DOUBLEDAMAGE",
        "haste" => "DOTA_RUNE_HASTE",
        "illusion" => "DOTA_RUNE_ILLUSION",
        "invisibility" => "DOTA_RUNE_INVISIBILITY",
        "regeneration" => "DOTA_RUNE_REGENERATION",
        "bounty" => "DOTA_RUNE_BOUNTY",
        "arcane" => "DOTA_RUNE_ARCANE",
        "water" => "DOTA_RUNE_WATER",
        "shield" => "DOTA_RUNE_SHIELD",
        _ => "DOTA_RUNE_HASTE",
    }
}

fn emit_wait_step(out: &mut String, event: &WaitEventIr, max_ticks: u32, comments: bool) {
    if comments {
        writeln!(out, "  -- Causal wait (max {max_ticks}t): {event:?}").expect("write to String");
    }
    writeln!(
        out,
        "  steps[#steps + 1] = {{ kind = \"wait\", max_ticks = {max_ticks},"
    )
    .expect("write to String");
    match event {
        WaitEventIr::HealthDecreased {
            actor,
            from_checkpoint,
        } => {
            let (actor, checkpoint) = (lua_str(actor), lua_str(from_checkpoint));
            writeln!(
                out,
                "    done = function(ctx) local u = actors[{actor}]; local base = checkpoint_hp[{checkpoint}] and checkpoint_hp[{checkpoint}][{actor}]; if base == nil then error(\"missing HP snapshot\") end; return (safe_alive(u) and u:GetHealth() or 0) < base end,"
            ).expect("write to String");
        }
        WaitEventIr::RuneGone { rune } => {
            let r = lua_str(rune);
            writeln!(
                out,
                "    done = function(ctx) return not safe_valid(actors[{r}]) end,"
            )
            .expect("write to String");
        }
        WaitEventIr::Damage { victim, inflictor } => {
            let v = lua_str(victim);
            if let Some(ik) = inflictor {
                let ikl = lua_str(ik);
                writeln!(
                    out,
                    "    init = function(ctx) if pre_dmg_infl_snap ~= nil then ctx.base = (pre_dmg_infl_snap[{v}] and pre_dmg_infl_snap[{v}][{ikl}]) or 0; pre_dmg_infl_snap = nil; pre_dmg_snap = nil else ctx.base = (damage_taken_by_infl[{v}] and damage_taken_by_infl[{v}][{ikl}]) or 0 end end,"
                ).expect("write to String");
                writeln!(
                    out,
                    "    done = function(ctx) local cur = (damage_taken_by_infl[{v}] and damage_taken_by_infl[{v}][{ikl}]) or 0; return cur > ctx.base end,"
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "    init = function(ctx) if pre_dmg_snap ~= nil then ctx.base = pre_dmg_snap[{v}] or 0; pre_dmg_snap = nil; pre_dmg_infl_snap = nil else ctx.base = damage_taken[{v}] or 0 end end,"
                ).expect("write to String");
                writeln!(
                    out,
                    "    done = function(ctx) return (damage_taken[{v}] or 0) > ctx.base end,"
                )
                .expect("write to String");
            }
        }
        WaitEventIr::Status {
            actor,
            flag,
            expected,
        } => {
            let a = lua_str(actor);
            let expr = dota_status_expr(*flag);
            let exp = if *expected { "true" } else { "false" };
            writeln!(
                out,
                "    done = function() local u = actors[{a}]; local cur = (safe_alive(u) and ({expr})) and true or false; return cur == {exp} end,"
            ).expect("write to String");
        }
        WaitEventIr::Effect {
            actor,
            effect_key,
            expected,
        } => {
            let a = lua_str(actor);
            let ek = lua_str(effect_key);
            let exp = if *expected { "true" } else { "false" };
            writeln!(
                out,
                "    done = function() local u = actors[{a}]; local cur = (safe_alive(u) and u:HasModifier({ek})) and true or false; return cur == {exp} end,"
            ).expect("write to String");
        }
        WaitEventIr::Death { actor } => {
            let a = lua_str(actor);
            writeln!(
                out,
                "    done = function() return not safe_alive(actors[{a}]) end,"
            )
            .expect("write to String");
        }
        WaitEventIr::CastComplete { actor, ability_key } => {
            let a = lua_str(actor);
            let ak = lua_str(ability_key);
            writeln!(
                out,
                "    init = function(ctx) local u = actors[{a}]; local ab = safe_valid(u) and u:FindAbilityByName({ak}) or nil; local sk = {a} .. \":\" .. {ak}; local sn = pre_cast_snap[sk]; pre_cast_snap[sk] = nil; ctx.ent = sn and sn.ent or (ab and ab:entindex() or nil); ctx.base_cd = sn and sn.cd or (ab and ab:GetCooldownTimeRemaining() or 0); ctx.base_mana = sn and sn.mana or (safe_alive(u) and u:GetMana() or 0); ctx.saw_phase = false end,"
            ).expect("write to String");
            writeln!(
                out,
                "    done = function(ctx) local u = actors[{a}]; if not safe_valid(u) then return false end; local ab = nil; if ctx.ent ~= nil then ab = EntIndexToHScript(ctx.ent) else ab = u:FindAbilityByName({ak}) end; if not safe_valid(ab) then return false end; if ab:IsInAbilityPhase() then ctx.saw_phase = true end; if ab:GetCooldownTimeRemaining() > ctx.base_cd + 0.05 then return true end; if ctx.saw_phase and not ab:IsInAbilityPhase() and not u:IsChanneling() then return true end; if u:GetMana() < ctx.base_mana - 1 then return true end; return false end,"
            ).expect("write to String");
        }
        WaitEventIr::ItemUsed { actor, item_key } => {
            let a = lua_str(actor);
            let ik = lua_str(item_key);
            writeln!(
                out,
                "    init = function(ctx) local u = actors[{a}]; local it = find_item_by_name(u, {ik}); local sk = {a} .. \":\" .. {ik}; local sn = pre_item_snap[sk]; pre_item_snap[sk] = nil; if sn ~= nil then ctx.existed = sn.existed; ctx.ent = sn.ent; ctx.base_cd = sn.cd; ctx.base_ch = sn.ch else ctx.existed = (it ~= nil); ctx.ent = it and it:entindex() or nil; ctx.base_cd = it and it:GetCooldownTimeRemaining() or 0; ctx.base_ch = it and it:GetCurrentCharges() or 0 end end,"
            ).expect("write to String");
            writeln!(
                out,
                "    done = function(ctx) local u = actors[{a}]; if not safe_valid(u) then return false end; local it = nil; if ctx.ent ~= nil then it = EntIndexToHScript(ctx.ent) else it = find_item_by_name(u, {ik}) end; if ctx.existed and (it == nil or not safe_valid(it) or not item_in_inventory(u, it)) then return true end; if safe_valid(it) and (it:GetCooldownTimeRemaining() > ctx.base_cd + 0.05 or it:GetCurrentCharges() < ctx.base_ch) then return true end; return false end,"
            ).expect("write to String");
        }
        WaitEventIr::Arrived { actor, pos, radius } => {
            let a = lua_str(actor);
            let target = lua_vec(*pos);
            let r = *radius;
            writeln!(
                out,
                "    done = function() local u = actors[{a}]; if not safe_alive(u) then return false end; local d = u:GetAbsOrigin() - {target}; d.z = 0; return d:Length2D() <= {r:.3} end,"
            ).expect("write to String");
        }
        WaitEventIr::AbilityCooldownReady { actor, ability_key } => {
            let a = lua_str(actor);
            let ak = lua_str(ability_key);
            writeln!(
                out,
                "    done = function() local u = actors[{a}]; if not safe_valid(u) then return false end; local ab = u:FindAbilityByName({ak}); if not ab then error(\"missing ability: \" .. {ak}) end; if ab:IsCooldownReady() then last_ready_elapsed[{a}] = wait_elapsed * tick_duration; return true end; return false end,"
            ).expect("write to String");
        }
        WaitEventIr::ItemCooldownReady { actor, item_key } => {
            let a = lua_str(actor);
            let ik = lua_str(item_key);
            writeln!(
                out,
                "    done = function() local u = actors[{a}]; if not safe_valid(u) then return false end; local it = find_item_by_name(u, {ik}); if not it then error(\"missing item: \" .. {ik}) end; if it:IsCooldownReady() then last_ready_elapsed[{a}] = wait_elapsed * tick_duration; return true end; return false end,"
            ).expect("write to String");
        }
    }
    writeln!(out, "  }}").expect("write to String");
}

fn emit_hero_setup(out: &mut String, h: &HeroSetupIr, team_slot: usize, comments: bool) {
    let id = lua_str(&h.id);
    let key = lua_str(&h.hero_key);
    let team = dota_team_const(h.team);
    let pos = lua_vec(h.pos);
    if comments {
        writeln!(
            out,
            "    -- Hero {} ({}, lvl {}, {:?})",
            h.id, h.hero_key, h.level, h.team
        )
        .expect("write to String");
    }
    writeln!(out, "    do").expect("write to String");
    writeln!(out, "      local p = {pos}").expect("write to String");
    if h.teleport_requires_halt {
        writeln!(
            out,
            "      local owner = ensure_seat_owner({team}, {team_slot})"
        )
        .expect("write to String");
        writeln!(
            out,
            "      local u = CreateUnitByName({key}, p, true, nil, owner, {team})"
        )
        .expect("write to String");
    } else {
        // Probe P-01: `dota_player_teleport_requires_halt` is a client-only convar; an ownerless
        // hero cancels teleport channels on incoming orders on dedicated server.
        writeln!(
            out,
            "      local u = CreateUnitByName({key}, p, true, nil, nil, {team})"
        )
        .expect("write to String");
    }
    writeln!(out, "      spawned[#spawned + 1] = u").expect("write to String");
    writeln!(out, "      place_exact({id}, u, p)").expect("write to String");
    writeln!(out, "      u:SetIdleAcquire(false)").expect("write to String");
    writeln!(out, "      actors[{id}] = u").expect("write to String");
    writeln!(out, "      ent_to_actor[u:entindex()] = {id}").expect("write to String");
    writeln!(out, "      damage_taken[{id}] = 0").expect("write to String");
    if h.level > 1 {
        writeln!(
            out,
            "      while u:GetLevel() < {} do u:HeroLevelUp(false) end",
            h.level
        )
        .expect("write to String");
        writeln!(out, "      clear_auto_attributes(u)").expect("write to String");
    }
    if h.max_abilities {
        writeln!(
            out,
            "      do local spent = 0; for i = 0, u:GetAbilityCount() - 1 do local a = u:GetAbilityByIndex(i); if a and not string.find(a:GetAbilityName(), \"special_bonus_\") and a:GetMaxLevel() > 0 then local hid = a:IsHidden(); a:SetLevel(a:GetMaxLevel()); if not hid and a:GetMaxLevel() > 1 then spent = spent + a:GetMaxLevel() end end end; local attr = u:FindAbilityByName(\"special_bonus_attributes\"); if attr then local want = math.min(attr:GetMaxLevel(), math.max(0, u:GetLevel() - spent)); if want > 0 then attr:SetLevel(want) end end end"
        ).expect("write to String");
    }
    if h.attribute_bonus > 0 {
        writeln!(
            out,
            "      do local attr = u:FindAbilityByName(\"special_bonus_attributes\"); if attr then attr:SetLevel(math.min(attr:GetMaxLevel(), {})) end end",
            h.attribute_bonus
        ).expect("write to String");
    }
    for ab in &h.abilities {
        let ak = lua_str(&ab.ability_key);
        writeln!(
            out,
            "      do local a = u:FindAbilityByName({ak}); if a then if u.UpgradeAbility then local guard = 0; while a:GetLevel() < {} and guard < 16 do guard = guard + 1; local before = a:GetLevel(); u:UpgradeAbility(a); if a:GetLevel() == before then break end end end; if a:GetLevel() < {} then a:SetLevel({}) end end end",
            ab.level, ab.level, ab.level
        ).expect("write to String");
    }
    for tal in &h.talents {
        let tk = lua_str(tal);
        writeln!(
            out,
            "      do local t = u:FindAbilityByName({tk}); if t then t:SetLevel(1) end end"
        )
        .expect("write to String");
    }
    for it in &h.items {
        let ik = lua_str(it);
        writeln!(out, "      u:AddItemByName({ik})").expect("write to String");
    }
    if let Some(n) = &h.neutral_item {
        let ak = lua_str(&n.artifact_key);
        if n.curio_boost {
            // Live Dota 7.42a represents a Dormant Curio-boosted (+30%) artifact at item level 2;
            // set level before `AddItem` so intrinsic modifiers cache the boosted values.
            writeln!(
                out,
                "      do local art = CreateItem({ak}, u, u); if art then art:SetLevel(2); u:AddItem(art) end end"
            )
            .expect("write to String");
        } else {
            writeln!(out, "      u:AddItemByName({ak})").expect("write to String");
        }
        let enchantment = match &n.enchantment_key {
            Some(key) => resolve_item_key(key).and_then(|item| {
                dotaoss_core::neutral_enchantment_level(n.tier, item)
                    .map(|level| dotaoss_core::NeutralEnchantment::of(item, level))
            }),
            None => dotaoss_core::default_neutral_enchantment(n.tier),
        };
        if let Some(enchantment) = enchantment {
            let key = lua_str(
                dotaoss_core::item_def(enchantment.item)
                    .expect("catalogued enchantment")
                    .key,
            );
            let level = enchantment.level;
            // Intrinsic modifiers cache their values when attached; changing the level after
            // AddItemByName leaves the first-level bonuses active.
            writeln!(
                out,
                "      do local enchantment = CreateItem({key}, u, u); if enchantment then enchantment:SetLevel({level}); u:AddItem(enchantment) end end"
            ).expect("write to String");
        }
    }
    if h.shard {
        writeln!(out, "      u:AddItemByName(\"item_aghanims_shard\")").expect("write to String");
    }
    if h.scepter {
        writeln!(out, "      u:AddItemByName(\"item_ultimate_scepter_2\")")
            .expect("write to String");
    }
    writeln!(
        out,
        "      if u.CalculateStatBonus then u:CalculateStatBonus(true) end"
    )
    .expect("write to String");
    if h.held {
        writeln!(out, "      u:Hold()").expect("write to String");
    }
    if let Some(deg) = h.facing_deg {
        let (fx, fy) = deg_to_forward_xy(deg);
        writeln!(out, "      u:SetForwardVector(Vector({fx:.5}, {fy:.5}, 0))")
            .expect("write to String");
    }
    // Restore full vitals after leveling/items before applying explicit vitals overrides.
    writeln!(out, "      u:SetHealth(u:GetMaxHealth())").expect("write to String");
    writeln!(out, "      u:SetMana(u:GetMaxMana())").expect("write to String");
    if let Some(hp_pct) = h.hp_pct {
        writeln!(
            out,
            "      u:SetHealth(math.max(1, math.floor(u:GetMaxHealth() * {hp_pct} / 100)))"
        )
        .expect("write to String");
    }
    if let Some(mp_pct) = h.mana_pct {
        writeln!(
            out,
            "      u:SetMana(math.floor(u:GetMaxMana() * {mp_pct} / 100))"
        )
        .expect("write to String");
    }
    if let Some(hp) = h.hp {
        writeln!(
            out,
            "      u:SetHealth(math.max(1, math.min({hp}, u:GetMaxHealth())))"
        )
        .expect("write to String");
    }
    if let Some(mp) = h.mana {
        writeln!(
            out,
            "      u:SetMana(math.max(0, math.min({mp}, u:GetMaxMana())))"
        )
        .expect("write to String");
    }
    writeln!(out, "    end").expect("write to String");
}

fn emit_hero_post_modifiers(out: &mut String, h: &HeroSetupIr, all_heroes: &[HeroSetupIr]) {
    if !h.disarmed && h.modifiers.is_empty() {
        return;
    }
    let id = lua_str(&h.id);
    let enemy_id = all_heroes
        .iter()
        .find(|other| other.team != h.team)
        .map(|other| lua_str(&other.id));
    writeln!(out, "    do").expect("write to String");
    writeln!(out, "      local u = actors[{id}]").expect("write to String");
    if let Some(eid) = enemy_id {
        writeln!(out, "      local foe = actors[{eid}] or u").expect("write to String");
    } else {
        writeln!(out, "      local foe = u").expect("write to String");
    }
    if h.disarmed {
        writeln!(
            out,
            "      u:AddNewModifier(foe, nil, \"modifier_disarmed\", {{duration = 600.0}})"
        )
        .expect("write to String");
    }
    for m in &h.modifiers {
        match m {
            ModifierSetupIr::Control {
                control,
                duration_secs,
            } => {
                let mname = lua_str(dota_control_modifier(*control));
                writeln!(
                    out,
                    "      u:AddNewModifier(foe, nil, {mname}, {{duration = {duration_secs:.3}}})"
                )
                .expect("write to String");
            }
            ModifierSetupIr::SpellImmunity { duration_secs } => {
                writeln!(
                    out,
                    "      u:AddNewModifier(u, nil, \"modifier_black_king_bar_immune\", {{duration = {duration_secs:.3}}})"
                ).expect("write to String");
            }
            ModifierSetupIr::Invulnerable => {
                writeln!(
                    out,
                    "      u:AddNewModifier(u, nil, \"modifier_invulnerable\", {{duration = 600.0}})"
                ).expect("write to String");
            }
            ModifierSetupIr::RawModifier {
                modifier_key,
                duration_secs,
            } => {
                let mname = lua_str(modifier_key);
                writeln!(
                    out,
                    "      u:AddNewModifier(foe, nil, {mname}, {{duration = {duration_secs:.3}}})"
                )
                .expect("write to String");
            }
        }
    }
    writeln!(out, "    end").expect("write to String");
}

fn emit_unit_setup(out: &mut String, u: &UnitSetupIr, indent: &str) {
    let id = lua_str(&u.id);
    let unit_name = lua_str(&dota_spawn_unit_name(&u.unit, u.team));
    let team = dota_team_const(u.team);
    let pos = lua_vec(u.pos);
    writeln!(out, "{indent}do").expect("write to String");
    writeln!(out, "{indent}  local p = {pos}").expect("write to String");
    writeln!(
        out,
        "{indent}  local u = CreateUnitByName({unit_name}, p, true, nil, nil, {team})"
    )
    .expect("write to String");
    writeln!(out, "{indent}  spawned[#spawned + 1] = u").expect("write to String");
    writeln!(out, "{indent}  place_exact({id}, u, p)").expect("write to String");
    writeln!(out, "{indent}  u:SetIdleAcquire(false)").expect("write to String");
    if let Some(hp) = u.hp {
        writeln!(
            out,
            "{indent}  u:SetHealth(math.max(1, math.min({hp}, u:GetMaxHealth())))"
        )
        .expect("write to String");
    }
    if let Some(mp) = u.mana {
        writeln!(
            out,
            "{indent}  u:SetMana(math.max(0, math.min({mp}, u:GetMaxMana())))"
        )
        .expect("write to String");
    }
    writeln!(out, "{indent}  actors[{id}] = u").expect("write to String");
    writeln!(out, "{indent}  ent_to_actor[u:entindex()] = {id}").expect("write to String");
    writeln!(out, "{indent}  damage_taken[{id}] = 0").expect("write to String");
    writeln!(out, "{indent}end").expect("write to String");
}

fn emit_order(
    out: &mut String,
    actor: &str,
    order: &OrderIr,
    expect_rejected: Option<bool>,
    comments: bool,
) {
    let a = lua_str(actor);
    if comments {
        writeln!(out, "    -- Order({actor}): {order:?}").expect("write to String");
    }
    writeln!(out, "    do").expect("write to String");
    writeln!(out, "      local u = actors[{a}]").expect("write to String");
    writeln!(
        out,
        r#"      if not safe_valid(u) then error("order actor unavailable") end"#
    )
    .expect("write to String");
    writeln!(out, "      last_order_rejected[{a}] = nil").expect("write to String");
    writeln!(out, "        snap_pre_order_dmg()").expect("write to String");
    writeln!(out, "        local obs = nil").expect("write to String");
    match order {
        OrderIr::MoveTo { pos } => {
            let p = lua_vec(*pos);
            writeln!(out, "        obs = order_state(u, \"move\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_MOVE_TO_POSITION, Position = {p}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::AttackUnit { target } => {
            let t = lua_str(target);
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"attack\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_ATTACK_TARGET, TargetIndex = tgt:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::AttackMove { pos } => {
            let p = lua_vec(*pos);
            writeln!(out, "        obs = order_state(u, \"attack\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_ATTACK_MOVE, Position = {p}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::Stop => {
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_STOP, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::Hold => {
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_HOLD_POSITION, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::CastNoTarget { ability_key } => {
            let ak = lua_str(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_NO_TARGET, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::CastTarget {
            ability_key,
            target,
        } => {
            let ak = lua_str(ability_key);
            let t = lua_str(target);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TARGET, TargetIndex = tgt:entindex(), AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::CastPoint { ability_key, pos } => {
            let ak = lua_str(ability_key);
            let p = lua_vec(*pos);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            // An ability that targets trees is cast on the tree at the point, as a player clicks it.
            writeln!(
                out,
                "        local tree = nil; if math.floor(ab:GetAbilityTargetType() / DOTA_UNIT_TARGET_TREE) % 2 == 1 then for _, t in ipairs(GridNav:GetAllTreesAroundPoint({p}, 64, true)) do if tree == nil or (t:GetAbsOrigin() - {p}):Length2D() < (tree:GetAbsOrigin() - {p}):Length2D() then tree = t end end end"
            ).expect("write to String");
            writeln!(
                out,
                "        if tree then ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TARGET_TREE, TargetIndex = GetTreeIdForEntityIndex(tree:entindex()), AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
            writeln!(
                out,
                "        else ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_POSITION, Position = {p}, AbilityIndex = ab:entindex(), Queue = false}}) end"
            ).expect("write to String");
        }
        // Note (R-07): on Dota 7.42a dedicated server, VScript `ExecuteOrderFromTable` leaves
        // `DOTA_UNIT_ORDER_VECTOR_TARGET_POSITION` at map origin `(0, 0, 0)` regardless of
        // ownership or player controller; vector-cast scenarios must align along the ray toward
        // `(0, 0)` when verifying against live Dota.
        OrderIr::CastVector {
            ability_key,
            start,
            end,
        } => {
            let ak = lua_str(ability_key);
            let ps = lua_vec(*start);
            let pe = lua_vec(*end);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_VECTOR_TARGET_POSITION, Position = {pe}, AbilityIndex = ab:entindex(), Queue = false}}); ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_POSITION, Position = {ps}, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::CastVectorUnit {
            ability_key,
            target,
            end,
        } => {
            let ak = lua_str(ability_key);
            let t = lua_str(target);
            let pe = lua_vec(*end);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_VECTOR_TARGET_POSITION, Position = {pe}, AbilityIndex = ab:entindex(), Queue = false}}); ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TARGET, TargetIndex = tgt:entindex(), AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::UseItemNoTarget { item_key } => {
            let ik = lua_str(item_key);
            let order_type = if is_toggle_item(item_key) {
                "DOTA_UNIT_ORDER_CAST_TOGGLE"
            } else {
                "DOTA_UNIT_ORDER_CAST_NO_TARGET"
            };
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {order_type}, AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::UseItemTarget { item_key, target } => {
            let ik = lua_str(item_key);
            let t = lua_str(target);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TARGET, TargetIndex = tgt:entindex(), AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::UseItemPoint { item_key, pos } => {
            let ik = lua_str(item_key);
            let p = lua_vec(*pos);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_POSITION, Position = {p}, AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::ToggleAbility { ability_key } => {
            let ak = lua_str(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TOGGLE, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::ToggleAuto { ability_key } => {
            let ak = lua_str(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::ToggleItem { item_key } => {
            let ik = lua_str(item_key);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0 }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_TOGGLE, AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::LearnAbility { ability_key } => {
            let ak = lua_str(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"learn\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_TRAIN_ABILITY, AbilityIndex = ab:entindex(), PlayerID = u:GetPlayerOwnerID(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::LearnTalent { talent_key } => {
            let tk = lua_str(talent_key);
            writeln!(out, "        local t = u:FindAbilityByName({tk})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"learn\", t, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_TRAIN_ABILITY, AbilityIndex = t:entindex(), PlayerID = u:GetPlayerOwnerID(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::BuyItem { item_key } => {
            // Dota's purchase order takes a numeric item id VScript cannot look up by name: the
            // purchase is the order's rule instead, gold for the item's cost.
            let ik = lua_str(item_key);
            writeln!(out, "        obs = order_state(u, \"buy\", nil, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        local cost = GetItemCost({ik}); local pid = u:GetPlayerOwnerID(); if pid >= 0 and PlayerResource:GetGold(pid) >= cost then PlayerResource:SpendGold(pid, cost, DOTA_ModifyGold_PurchaseItem); u:AddItemByName({ik}) end"
            ).expect("write to String");
        }
        OrderIr::SellItem { item_key } => {
            let ik = lua_str(item_key);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"sell\", it, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_SELL_ITEM, AbilityIndex = it:entindex(), PlayerID = u:GetPlayerOwnerID(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::DropItem { item_key, pos } => {
            let ik = lua_str(item_key);
            let p = lua_vec(*pos);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"drop\", it, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_DROP_ITEM, AbilityIndex = it:entindex(), Position = {p}, PlayerID = u:GetPlayerOwnerID(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::GiveItem { item_key, target } => {
            let (ik, t) = (lua_str(item_key), lua_str(target));
            writeln!(
                out,
                "        local it, tgt = find_item_by_name(u, {ik}), actors[{t}]"
            )
            .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"drop\", it, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_GIVE_ITEM, TargetIndex = tgt:entindex(), AbilityIndex = it:entindex(), PlayerID = u:GetPlayerOwnerID(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::SwapItems { from_slot, to_slot } => {
            writeln!(out, "        local it = u:GetItemInSlot({from_slot})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"swap\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = DOTA_UNIT_ORDER_MOVE_ITEM, AbilityIndex = it:entindex(), TargetIndex = {to_slot}, PlayerID = u:GetPlayerOwnerID(), Queue = false}})"
            ).expect("write to String");
        }
    }
    // Dota answers an order on the unit's next think.
    let exp_lua = match expect_rejected {
        Some(true) => "true",
        Some(false) => "false",
        None => "nil",
    };
    writeln!(
        out,
        "        if obs ~= nil then pending_order_checks[#pending_order_checks + 1] = {{ actor = {a}, unit = u, obs = obs, due = current_tick + 1, expect_rejected = {exp_lua} }} end"
    ).expect("write to String");
    writeln!(out, "    end").expect("write to String");
}

fn emit_cheat(out: &mut String, op: &CheatOpIr, comments: bool) {
    if comments {
        writeln!(out, "    -- Cheat: {op:?}").expect("write to String");
    }
    match op {
        CheatOpIr::SetVitals { actor, hp, mana } => {
            let a = lua_str(actor);
            writeln!(out, "    do local u = actors[{a}]; if safe_alive(u) then")
                .expect("write to String");
            if let Some(h) = hp {
                writeln!(
                    out,
                    "      u:SetHealth(math.max(1, math.min({h}, u:GetMaxHealth())))"
                )
                .expect("write to String");
            }
            if let Some(m) = mana {
                writeln!(
                    out,
                    "      u:SetMana(math.max(0, math.min({m}, u:GetMaxMana())))"
                )
                .expect("write to String");
            }
            writeln!(out, "    end end").expect("write to String");
        }
        CheatOpIr::SetPools {
            actor,
            hp_pct,
            mana_pct,
        } => {
            let a = lua_str(actor);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_alive(u) then u:SetHealth(math.max(1, math.floor(u:GetMaxHealth() * {hp_pct} / 100))); u:SetMana(math.floor(u:GetMaxMana() * {mana_pct} / 100)) end end"
            ).expect("write to String");
        }
        CheatOpIr::SetFacing { actor, toward } => {
            let a = lua_str(actor);
            let p = lua_vec(*toward);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_alive(u) then local d = ({p} - u:GetAbsOrigin()); d.z = 0; if d:Length2D() > 0.01 then u:SetForwardVector(d:Normalized()) end end end"
            ).expect("write to String");
        }
        CheatOpIr::Teleport { actor, pos } => {
            let a = lua_str(actor);
            let p = lua_vec(*pos);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_alive(u) then place_exact({a}, u, {p}) end end"
            ).expect("write to String");
        }
        CheatOpIr::Dispel {
            actor,
            strong,
            buffs,
        } => {
            let a = lua_str(actor);
            let rb = if *buffs { "true" } else { "false" };
            let rd = if *buffs { "false" } else { "true" };
            let rs = if *strong { "true" } else { "false" };
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_alive(u) then u:Purge({rb}, {rd}, false, {rs}, {rs}) end end"
            ).expect("write to String");
        }
        CheatOpIr::Hit {
            attacker,
            target,
            amount,
            kind,
            attributed,
        } => {
            let t = lua_str(target);
            let atk_expr = attacker.as_deref().map_or_else(
                || format!("actors[{t}]"),
                |a| format!("actors[{}]", lua_str(a)),
            );
            let dt = dota_damage_type_const(*kind);
            // Probe P-05: unattributed hits (`damage_on` / `attacker == None`) must carry
            // `DOTA_DAMAGE_FLAG_NO_SPELL_AMPLIFICATION` so the victim's own Kaya/spell amp does
            // not inflate self-attributed `ApplyDamage`.
            let flags = if attacker.is_none() || !*attributed {
                "DOTA_DAMAGE_FLAG_NO_SPELL_AMPLIFICATION"
            } else {
                "DOTA_DAMAGE_FLAG_NONE"
            };
            writeln!(
                out,
                "    do local v = actors[{t}]; local atk = {atk_expr}; if safe_alive(v) and safe_valid(atk) then ApplyDamage({{victim = v, attacker = atk, damage = {amount}, damage_type = {dt}, damage_flags = {flags}}}) end end"
            ).expect("write to String");
        }
        CheatOpIr::ResetCooldowns {
            actor,
            restore_vitals,
        } => {
            let a = lua_str(actor);
            writeln!(out, "    do local u = actors[{a}]; if safe_valid(u) then")
                .expect("write to String");
            writeln!(
                out,
                "      for i = 0, u:GetAbilityCount() - 1 do local ab = u:GetAbilityByIndex(i); if ab then ab:EndCooldown() end end"
            ).expect("write to String");
            writeln!(
                out,
                "      for slot = 0, 16 do local it = u:GetItemInSlot(slot); if it then it:EndCooldown() end end"
            ).expect("write to String");
            if *restore_vitals {
                writeln!(
                    out,
                    "      if u:IsAlive() then u:SetHealth(u:GetMaxHealth()); u:SetMana(u:GetMaxMana()) end"
                ).expect("write to String");
            }
            writeln!(out, "    end end").expect("write to String");
        }
        CheatOpIr::ApplyControl {
            caster,
            target,
            control,
            duration_secs,
        } => {
            let t = lua_str(target);
            let c_expr = caster.as_deref().map_or_else(
                || format!("actors[{t}]"),
                |c| format!("actors[{}]", lua_str(c)),
            );
            let mname = lua_str(dota_control_modifier(*control));
            writeln!(
                out,
                "    do local v = actors[{t}]; local c = {c_expr}; if safe_alive(v) then v:AddNewModifier(c, nil, {mname}, {{duration = {duration_secs:.3}}}) end end"
            ).expect("write to String");
        }
        CheatOpIr::ApplySpellImmunity {
            caster,
            target,
            duration_secs,
        } => {
            let t = lua_str(target);
            let c_expr = caster.as_deref().map_or_else(
                || format!("actors[{t}]"),
                |c| format!("actors[{}]", lua_str(c)),
            );
            writeln!(
                out,
                "    do local v = actors[{t}]; local c = {c_expr}; if safe_alive(v) then v:AddNewModifier(c, nil, \"modifier_black_king_bar_immune\", {{duration = {duration_secs:.3}}}) end end"
            ).expect("write to String");
        }
        CheatOpIr::GrantItem { actor, item_key } => {
            let a = lua_str(actor);
            let ik = lua_str(item_key);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_valid(u) then u:AddItemByName({ik}) end end"
            )
            .expect("write to String");
        }
        CheatOpIr::GrantUpgrade { actor, scepter } => {
            let a = lua_str(actor);
            let item = if *scepter {
                "item_ultimate_scepter_2"
            } else {
                "item_aghanims_shard"
            };
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_valid(u) then u:AddItemByName(\"{item}\") end end"
            ).expect("write to String");
        }
        CheatOpIr::LevelUp { actor, levels } => {
            let a = lua_str(actor);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_valid(u) then for _ = 1, {levels} do u:HeroLevelUp(false) end; clear_auto_attributes(u) end end"
            ).expect("write to String");
        }
        CheatOpIr::LearnAbilityCheat { actor, ability_key } => {
            let a = lua_str(actor);
            let ak = lua_str(ability_key);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_valid(u) then local ab = u:FindAbilityByName({ak}); if ab and ab:GetLevel() < ab:GetMaxLevel() then ab:SetLevel(ab:GetLevel() + 1) end end end"
            ).expect("write to String");
        }
        CheatOpIr::MaxAbilities { actor } => {
            let a = lua_str(actor);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_valid(u) then local spent = 0; for i = 0, u:GetAbilityCount() - 1 do local ab = u:GetAbilityByIndex(i); if ab and not string.find(ab:GetAbilityName(), \"special_bonus_\") and ab:GetMaxLevel() > 0 then local hid = ab:IsHidden(); ab:SetLevel(ab:GetMaxLevel()); if not hid and ab:GetMaxLevel() > 1 then spent = spent + ab:GetMaxLevel() end end end; local attr = u:FindAbilityByName(\"special_bonus_attributes\"); if attr then local want = math.min(attr:GetMaxLevel(), math.max(0, u:GetLevel() - spent)); if want > 0 then attr:SetLevel(want) end end; if u.CalculateStatBonus then u:CalculateStatBonus(true) end end end"
            ).expect("write to String");
        }
        CheatOpIr::Suicide { actor } => {
            let a = lua_str(actor);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_alive(u) then u:Kill(nil, u) end end"
            )
            .expect("write to String");
        }
        CheatOpIr::Respawn { actor } => {
            let a = lua_str(actor);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_valid(u) and not u:IsAlive() then u:RespawnHero(false, false) end end"
            ).expect("write to String");
        }
        CheatOpIr::Invulnerable { actor, on } => {
            let a = lua_str(actor);
            if *on {
                writeln!(
                    out,
                    "    do local u = actors[{a}]; if safe_alive(u) then u:AddNewModifier(u, nil, \"modifier_invulnerable\", {{duration = 600.0}}) end end"
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "    do local u = actors[{a}]; if safe_valid(u) then u:RemoveModifierByName(\"modifier_invulnerable\") end end"
                ).expect("write to String");
            }
        }
        CheatOpIr::SpawnUnit { unit } => emit_unit_setup(out, unit, "    "),
        CheatOpIr::PlantTree { pos, duration_secs } => {
            writeln!(
                out,
                "    do local t = CreateTempTree({}, {:.2}); if t then temp_trees[#temp_trees + 1] = t end end",
                lua_vec(*pos),
                duration_secs.max(1.0)
            ).expect("write to String");
        }
        CheatOpIr::SpawnRune { id, kind, pos } => {
            let rid = lua_str(id);
            let rconst = lua_rune_const(kind);
            let p = lua_vec(*pos);
            writeln!(
                out,
                "    do local r = CreateRune({p}, {rconst}); if not safe_valid(r) then error(\"CreateRune failed\") end; actors[{rid}] = r; ent_to_actor[r:entindex()] = {rid}; spawned[#spawned + 1] = r end"
            ).expect("write to String");
        }
        CheatOpIr::DestroyUnit { actor } => {
            let a = lua_str(actor);
            writeln!(
                out,
                "    do local u = actors[{a}]; if safe_alive(u) then u:ForceKill(false) end end"
            )
            .expect("write to String");
        }
        CheatOpIr::TimeOfDay { night } => {
            let tod = if *night { "0.75" } else { "0.25" };
            writeln!(out, "    GameRules:SetTimeOfDay({tod})").expect("write to String");
        }
        CheatOpIr::MarkDamageWindow { label } => {
            let lbl = lua_str(label);
            writeln!(
                out,
                "    do local snap = {{}}; for k, v in pairs(damage_taken) do snap[k] = v end; damage_windows[{lbl}] = snap; local is = {{}}; for ak, mp in pairs(damage_taken_by_infl) do local cp = {{}}; for ik, iv in pairs(mp) do cp[ik] = iv end; is[ak] = cp end; damage_windows_by_infl[{lbl}] = is; local hs = {{}}; for k, v in pairs(damage_hits) do hs[k] = v end; damage_windows_hits[{lbl}] = hs; local his = {{}}; for ak, mp in pairs(damage_hits_by_infl) do local cp = {{}}; for ik, iv in pairs(mp) do cp[ik] = iv end; his[ak] = cp end; damage_windows_hits_by_infl[{lbl}] = his end"
            ).expect("write to String");
        }
    }
}

fn emit_checkpoint(out: &mut String, cp: &CheckpointIr, comments: bool) {
    let lbl = lua_str(&cp.label);
    if comments {
        writeln!(out, "    -- Checkpoint {}", cp.label).expect("write to String");
    }
    writeln!(out, "    do").expect("write to String");
    writeln!(out, "      local hp_snap = {{}}").expect("write to String");
    writeln!(
        out,
        "      for k, u in pairs(actors) do hp_snap[k] = safe_alive(u) and u:GetHealth() or 0 end"
    )
    .expect("write to String");
    writeln!(out, "      checkpoint_hp[{lbl}] = hp_snap").expect("write to String");
    writeln!(out, "      local xp_snap = {{}}").expect("write to String");
    writeln!(
        out,
        "      for k, u in pairs(actors) do xp_snap[k] = (safe_valid(u) and u.GetCurrentXP ~= nil) and u:GetCurrentXP() or 0 end"
    ).expect("write to String");
    writeln!(out, "      checkpoint_xp[{lbl}] = xp_snap").expect("write to String");

    if !cp.capture_actors.is_empty() {
        writeln!(out, "      local caps = {{}}").expect("write to String");
        for actor in &cp.capture_actors {
            let a = lua_str(actor);
            writeln!(
                out,
                "      caps[#caps + 1] = capture_actor({a}, actors[{a}], damage_taken[{a}])"
            )
            .expect("write to String");
        }
        writeln!(
            out,
            "      emit_json(\"ORACLE_JSON\", {{type = \"capture\", scenario = scenario_name, checkpoint = {lbl}, tick = current_tick, actors = caps}})"
        ).expect("write to String");
    }

    for assertion in &cp.assertions {
        emit_assertion(out, &cp.label, assertion);
    }
    writeln!(out, "    end").expect("write to String");
}

fn lua_bug_args(bug: Option<&DotaBugRef>) -> String {
    match bug {
        Some(b) => format!(", {}, {}", lua_str(&b.id), lua_str(&b.reason)),
        None => String::new(),
    }
}

fn emit_assertion(out: &mut String, cp_label: &str, a: &AssertionIr) {
    let cp = lua_str(cp_label);
    let aid = lua_str(&a.id);
    let actor = lua_str(&a.actor);
    let mut bug = lua_bug_args(a.expected_dota_bug.as_ref());
    if let Some(source) = &a.derivation {
        if bug.is_empty() {
            bug.push_str(", nil, nil");
        }
        write!(bug, ", {}", lua_str(source)).expect("write to String");
    }
    writeln!(out, "      do local u = actors[{actor}]").expect("write to String");
    match &a.kind {
        AssertionKind::HealthFractionEq { expected } => {
            let expected = fixed_to_f64(*expected);
            writeln!(
                out,
                "        local fraction = safe_valid(u) and u:GetMaxHealth() > 0 and u:GetHealth() / u:GetMaxHealth() or 0"
            ).expect("write to String");
            writeln!(
                out,
                "        assert_stat({cp}, {aid}, {actor}, \"health_fraction\", fraction, {expected}{bug})"
            ).expect("write to String");
        }
        AssertionKind::HealthFractionRange { min, max } => {
            let (min, max) = (fixed_to_f64(*min), fixed_to_f64(*max));
            writeln!(
                out,
                "        local fraction = safe_valid(u) and u:GetMaxHealth() > 0 and u:GetHealth() / u:GetMaxHealth() or 0"
            ).expect("write to String");
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"health_fraction\", fraction, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::HpEq { expected } => {
            writeln!(
                out,
                "        assert_whole({cp}, {aid}, {actor}, \"hp\", safe_alive(u) and u:GetHealth() or 0, {expected}{bug})"
            ).expect("write to String");
        }
        AssertionKind::HpRange { min, max } | AssertionKind::HpBeatRange { min, max, .. } => {
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"hp\", safe_alive(u) and u:GetHealth() or 0, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::MaxHpRange { min, max } => {
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"max_hp\", safe_valid(u) and u:GetMaxHealth() or 0, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::MaxManaRange { min, max } => {
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"max_mana\", safe_valid(u) and math.floor(u:GetMaxMana()) or 0, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::HpDeltaEq {
            from_checkpoint,
            expected,
        } => {
            let fc = lua_str(from_checkpoint);
            writeln!(
                out,
                "        local base_hp = (checkpoint_hp[{fc}] and checkpoint_hp[{fc}][{actor}]) or 0"
            ).expect("write to String");
            writeln!(
                out,
                "        local cur_hp = safe_alive(u) and u:GetHealth() or 0"
            )
            .expect("write to String");
            writeln!(
                out,
                "        assert_whole({cp}, {aid}, {actor}, \"hp_delta\", cur_hp - base_hp, {expected}{bug})"
            ).expect("write to String");
        }
        AssertionKind::HpDeltaRange {
            from_checkpoint,
            min,
            max,
        }
        | AssertionKind::HpDeltaBeatRange {
            from_checkpoint,
            min,
            max,
            ..
        } => {
            let fc = lua_str(from_checkpoint);
            writeln!(
                out,
                "        local base_hp = (checkpoint_hp[{fc}] and checkpoint_hp[{fc}][{actor}]) or 0"
            ).expect("write to String");
            writeln!(
                out,
                "        local cur_hp = safe_alive(u) and u:GetHealth() or 0"
            )
            .expect("write to String");
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"hp_delta\", cur_hp - base_hp, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::ManaEq { expected } => {
            writeln!(
                out,
                "        assert_whole({cp}, {aid}, {actor}, \"mana\", safe_alive(u) and u:GetMana() or 0, {expected}{bug})"
            ).expect("write to String");
        }
        AssertionKind::ManaRange { min, max } => {
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"mana\", safe_alive(u) and u:GetMana() or 0, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::Alive { expected } => {
            let exp = if *expected { "true" } else { "false" };
            writeln!(
                out,
                "        assert_bool({cp}, {aid}, {actor}, \"alive\", safe_alive(u), {exp}{bug})"
            )
            .expect("write to String");
        }
        AssertionKind::PositionOutside { center, radius } => {
            let target = lua_vec(Pos2::from_vec2(*center));
            let radius = fixed_to_f64(*radius);
            writeln!(
                out,
                "        assert_bool({cp}, {aid}, {actor}, \"outside\", safe_valid(u) and (u:GetAbsOrigin() - {target}):Length2D() > {radius}, true{bug})"
            ).expect("write to String");
        }
        AssertionKind::PosEq { expected: center } | AssertionKind::PosWithin { center, .. } => {
            let tol = match a.kind {
                AssertionKind::PosWithin { radius, .. } => fixed_to_f64(radius),
                _ => crate::observe::POSITION_ROUNDING,
            };
            let target = lua_vec(Pos2::from_vec2(*center));
            writeln!(
                out,
                "        local d = 999999; if safe_valid(u) then local v = u:GetAbsOrigin() - {target}; v.z = 0; d = v:Length2D() end"
            ).expect("write to String");
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"pos_dist\", d, 0, {tol}{bug})"
            )
            .expect("write to String");
        }
        AssertionKind::StatusFlag { flag, expected } => {
            let exp = if *expected { "true" } else { "false" };
            let fname = status_prop_name(*flag);
            let expr = dota_status_expr(*flag);
            writeln!(
                out,
                "        assert_bool({cp}, {aid}, {actor}, \"status.{fname}\", safe_alive(u) and ({expr}) or false, {exp}{bug})"
            ).expect("write to String");
        }
        AssertionKind::HasEffect {
            effect_key,
            expected,
        } => {
            let ek = lua_str(effect_key);
            let prop = lua_str(&format!("effect.{effect_key}"));
            let exp = if *expected { "true" } else { "false" };
            writeln!(
                out,
                "        assert_bool({cp}, {aid}, {actor}, {prop}, safe_alive(u) and u:HasModifier({ek}) or false, {exp}{bug})"
            ).expect("write to String");
        }
        AssertionKind::AbilityCooldownEq {
            ability_key,
            expected,
        } => {
            let expected_s = expected.as_secs_f64();
            let ak = lua_str(ability_key);
            let prop = lua_str(&format!("ability_cd.{ability_key}"));
            let bug_only = lua_bug_args(a.expected_dota_bug.as_ref());
            writeln!(
                out,
                "        local ab = safe_valid(u) and u:FindAbilityByName({ak}) or nil"
            )
            .expect("write to String");
            writeln!(
                out,
                "        if ab == nil then assert_missing_ability({cp}, {aid}, {actor}, {prop}, {expected_s}, {ak}{bug_only}) else assert_cooldown({cp}, {aid}, {actor}, {prop}, ab:GetCooldownTimeRemaining(), {expected_s}{bug}) end"
            ).expect("write to String");
        }
        AssertionKind::AbilityCooldownEq10Hz {
            ability_key,
            expected,
        } => {
            let expected_s = expected.as_secs_f64();
            let ak = lua_str(ability_key);
            let prop = lua_str(&format!("ability_cd.{ability_key}"));
            let bug_only = lua_bug_args(a.expected_dota_bug.as_ref());
            writeln!(
                out,
                "        local ab = safe_valid(u) and u:FindAbilityByName({ak}) or nil"
            )
            .expect("write to String");
            writeln!(
                out,
                "        if ab == nil then assert_missing_ability({cp}, {aid}, {actor}, {prop}, {expected_s}, {ak}{bug_only}) else assert_cooldown_10hz({cp}, {aid}, {actor}, {prop}, ab:GetCooldownTimeRemaining(), {expected_s}, {expected_s}{bug}) end"
            ).expect("write to String");
        }
        AssertionKind::AbilityCooldownRange {
            ability_key,
            min,
            max,
        } => {
            let (min_s, max_s) = (min.as_secs_f64(), max.as_secs_f64());
            let ak = lua_str(ability_key);
            let prop = lua_str(&format!("ability_cd.{ability_key}"));
            let bug_only = lua_bug_args(a.expected_dota_bug.as_ref());
            let exp_range = lua_str(&format!("[{min_s}, {max_s}]"));
            writeln!(
                out,
                "        local ab = safe_valid(u) and u:FindAbilityByName({ak}) or nil"
            )
            .expect("write to String");
            writeln!(
                out,
                "        if ab == nil then assert_missing_ability({cp}, {aid}, {actor}, {prop}, {exp_range}, {ak}{bug_only}) else assert_range({cp}, {aid}, {actor}, {prop}, ab:GetCooldownTimeRemaining(), {min_s}, {max_s}{bug}) end"
            ).expect("write to String");
        }
        AssertionKind::AbilityCooldownRange10Hz {
            ability_key,
            min,
            max,
        } => {
            let (min_s, max_s) = (min.as_secs_f64(), max.as_secs_f64());
            let ak = lua_str(ability_key);
            let prop = lua_str(&format!("ability_cd.{ability_key}"));
            let bug_only = lua_bug_args(a.expected_dota_bug.as_ref());
            let exp_range = lua_str(&format!("[{min_s}, {max_s}]"));
            writeln!(
                out,
                "        local ab = safe_valid(u) and u:FindAbilityByName({ak}) or nil"
            )
            .expect("write to String");
            writeln!(
                out,
                "        if ab == nil then assert_missing_ability({cp}, {aid}, {actor}, {prop}, {exp_range}, {ak}{bug_only}) else assert_cooldown_10hz({cp}, {aid}, {actor}, {prop}, ab:GetCooldownTimeRemaining(), {min_s}, {max_s}{bug}) end"
            ).expect("write to String");
        }
        AssertionKind::AbilityChargesEq {
            ability_key,
            expected,
        } => {
            let ak = lua_str(ability_key);
            let prop = lua_str(&format!("ability_charges.{ability_key}"));
            let bug_only = lua_bug_args(a.expected_dota_bug.as_ref());
            writeln!(
                out,
                "        local ab = safe_valid(u) and u:FindAbilityByName({ak}) or nil"
            )
            .expect("write to String");
            writeln!(
                out,
                "        if ab == nil then assert_missing_ability({cp}, {aid}, {actor}, {prop}, {expected}, {ak}{bug_only}) else assert_eq({cp}, {aid}, {actor}, {prop}, ab:GetCurrentAbilityCharges(), {expected}{bug}) end"
            ).expect("write to String");
        }
        AssertionKind::AbilityLevelEq {
            ability_key,
            expected,
        } => {
            let ak = lua_str(ability_key);
            let prop = lua_str(&format!("ability_level.{ability_key}"));
            let bug_only = lua_bug_args(a.expected_dota_bug.as_ref());
            writeln!(
                out,
                "        local ab = safe_valid(u) and u:FindAbilityByName({ak}) or nil"
            )
            .expect("write to String");
            if *expected > 0 {
                writeln!(
                    out,
                    "        if ab == nil then assert_missing_ability({cp}, {aid}, {actor}, {prop}, {expected}, {ak}{bug_only}) else assert_eq({cp}, {aid}, {actor}, {prop}, ab:GetLevel(), {expected}{bug}) end"
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "        assert_eq({cp}, {aid}, {actor}, {prop}, ab and ab:GetLevel() or 0, {expected}{bug})"
                ).expect("write to String");
            }
        }
        AssertionKind::ItemCooldownEq { item_key, expected } => {
            let expected_s = expected.as_secs_f64();
            let ik = lua_str(item_key);
            let prop = lua_str(&format!("item_cd.{item_key}"));
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        assert_cooldown({cp}, {aid}, {actor}, {prop}, it and it:GetCooldownTimeRemaining() or -1, {expected_s}{bug})"
            ).expect("write to String");
        }
        AssertionKind::ItemCooldownEq10Hz { item_key, expected } => {
            let expected_s = expected.as_secs_f64();
            let ik = lua_str(item_key);
            let prop = lua_str(&format!("item_cd.{item_key}"));
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        assert_cooldown_10hz({cp}, {aid}, {actor}, {prop}, it and it:GetCooldownTimeRemaining() or -1, {expected_s}, {expected_s}{bug})"
            ).expect("write to String");
        }
        AssertionKind::ItemCooldownRange { item_key, min, max } => {
            let (min_s, max_s) = (min.as_secs_f64(), max.as_secs_f64());
            let ik = lua_str(item_key);
            let prop = lua_str(&format!("item_cd.{item_key}"));
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, {prop}, it and it:GetCooldownTimeRemaining() or -1, {min_s}, {max_s}{bug})"
            ).expect("write to String");
        }
        AssertionKind::ItemCooldownRange10Hz { item_key, min, max } => {
            let (min_s, max_s) = (min.as_secs_f64(), max.as_secs_f64());
            let ik = lua_str(item_key);
            let prop = lua_str(&format!("item_cd.{item_key}"));
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        assert_cooldown_10hz({cp}, {aid}, {actor}, {prop}, it and it:GetCooldownTimeRemaining() or -1, {min_s}, {max_s}{bug})"
            ).expect("write to String");
        }
        AssertionKind::CooldownReadyElapsedEq {
            expected,
            clock_10hz,
        } => {
            let expected_s = expected.as_secs_f64();
            writeln!(
                out,
                "        local elapsed = last_ready_elapsed[{actor}]; if elapsed == nil then error(\"missing cooldown_ready_at wait\") end"
            ).expect("write to String");
            if *clock_10hz {
                writeln!(
                    out,
                    "        assert_cooldown_ready_10hz({cp}, {aid}, {actor}, \"cooldown_ready_at\", elapsed, {expected_s}, {expected_s}{bug})"
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "        assert_cooldown({cp}, {aid}, {actor}, \"cooldown_ready_at\", elapsed, {expected_s}{bug})"
                ).expect("write to String");
            }
        }
        AssertionKind::CooldownReadyElapsedRange {
            min,
            max,
            clock_10hz,
        } => {
            let (min_s, max_s) = (min.as_secs_f64(), max.as_secs_f64());
            writeln!(
                out,
                "        local elapsed = last_ready_elapsed[{actor}]; if elapsed == nil then error(\"missing cooldown_ready_at wait\") end"
            ).expect("write to String");
            if *clock_10hz {
                writeln!(
                    out,
                    "        assert_cooldown_ready_10hz({cp}, {aid}, {actor}, \"cooldown_ready_at\", elapsed, {min_s}, {max_s}{bug})"
                ).expect("write to String");
            } else {
                writeln!(
                    out,
                    "        assert_range({cp}, {aid}, {actor}, \"cooldown_ready_at\", elapsed, {min_s}, {max_s}{bug})"
                ).expect("write to String");
            }
        }
        AssertionKind::ItemChargesEq { item_key, expected } => {
            let ik = lua_str(item_key);
            let prop = lua_str(&format!("item_charges.{item_key}"));
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        assert_eq({cp}, {aid}, {actor}, {prop}, it and it:GetCurrentCharges() or -1, {expected}{bug})"
            ).expect("write to String");
        }
        AssertionKind::HasItem { item_key, expected } => {
            let ik = lua_str(item_key);
            let prop = lua_str(&format!("has_item.{item_key}"));
            let exp = if *expected { "true" } else { "false" };
            writeln!(
                out,
                "        assert_bool({cp}, {aid}, {actor}, {prop}, find_item_by_name(u, {ik}) ~= nil, {exp}{bug})"
            ).expect("write to String");
        }
        AssertionKind::ArmorEq { expected } => {
            let expected = fixed_to_f64(*expected);
            writeln!(
                out,
                "        assert_stat({cp}, {aid}, {actor}, \"armor\", safe_valid(u) and u:GetPhysicalArmorValue(false) or -999, {expected}{bug})"
            ).expect("write to String");
        }
        AssertionKind::ArmorRange { min, max } => {
            let (min, max) = (fixed_to_f64(*min), fixed_to_f64(*max));
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"armor\", safe_valid(u) and u:GetPhysicalArmorValue(false) or -999, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::MoveSpeedEq { expected } => {
            let expected = fixed_to_f64(*expected);
            writeln!(
                out,
                "        assert_stat({cp}, {aid}, {actor}, \"move_speed\", safe_valid(u) and u:GetIdealSpeed() or -1, {expected}{bug})"
            ).expect("write to String");
        }
        AssertionKind::MoveSpeedRange { min, max } => {
            let (min, max) = (fixed_to_f64(*min), fixed_to_f64(*max));
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"move_speed\", safe_valid(u) and u:GetIdealSpeed() or -1, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::AttackDamageEq { expected } => {
            writeln!(
                out,
                "        local avg = safe_valid(u) and u:GetAverageTrueAttackDamage(nil) or -1"
            )
            .expect("write to String");
            writeln!(
                out,
                "        assert_whole({cp}, {aid}, {actor}, \"attack_damage\", avg, {expected}{bug})"
            ).expect("write to String");
        }
        AssertionKind::AttackDamageRange { min, max } => {
            writeln!(
                out,
                "        local avg = safe_valid(u) and u:GetAverageTrueAttackDamage(nil) or -1"
            )
            .expect("write to String");
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"attack_damage\", avg, {min}, {max}{bug})"
            ).expect("write to String");
        }
        AssertionKind::DamageTakenEq {
            window,
            damage_kind,
            inflictor,
            expected,
        } => {
            let prop = damage_prop_lua(damage_kind.as_ref(), inflictor.as_deref());
            emit_damage_dealt_lua(out, &actor, window.as_deref(), inflictor.as_deref());
            writeln!(
                out,
                "        local step = ({expected} == 0 or dealt == 0) and 0 or damage_rounding(hits)\n        assert_range({cp}, {aid}, {actor}, {prop}, dealt, {expected} - step, {expected} + step{bug})"
            ).expect("write to String");
        }
        AssertionKind::DamageTakenRange {
            window,
            damage_kind,
            inflictor,
            min,
            max,
        }
        | AssertionKind::DamageTakenBeatRange {
            window,
            damage_kind,
            inflictor,
            min,
            max,
            ..
        } => {
            let prop = damage_prop_lua(damage_kind.as_ref(), inflictor.as_deref());
            emit_damage_dealt_lua(out, &actor, window.as_deref(), inflictor.as_deref());
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, {prop}, dealt, {min}, {max}{bug})"
            )
            .expect("write to String");
        }
        AssertionKind::OrderRejected { expected } => {
            let exp = if *expected { "true" } else { "false" };
            writeln!(
                out,
                "        if last_order_rejected[{actor}] == nil then error(\"order outcome unavailable\") end; assert_bool({cp}, {aid}, {actor}, \"order_rejected\", last_order_rejected[{actor}] == true, {exp}{bug})"
            ).expect("write to String");
        }
        AssertionKind::XpEq { expected } => {
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"xp\", (safe_valid(u) and u.GetCurrentXP) and u:GetCurrentXP() or 0, {}, {}{bug})",
                expected - 2,
                expected + 2
            ).expect("write to String");
        }
        AssertionKind::XpRange { min, max } => {
            writeln!(
                out,
                "        assert_range({cp}, {aid}, {actor}, \"xp\", (safe_valid(u) and u.GetCurrentXP) and u:GetCurrentXP() or 0, {}, {}{bug})",
                min - 2,
                max + 2
            ).expect("write to String");
        }
        AssertionKind::XpDeltaEq {
            from_checkpoint,
            expected,
        } => {
            let fc = lua_str(from_checkpoint);
            writeln!(
                out,
                "        local base = (checkpoint_xp[{fc}] and checkpoint_xp[{fc}][{actor}]) or 0; local cur = (safe_valid(u) and u.GetCurrentXP) and u:GetCurrentXP() or 0; assert_range({cp}, {aid}, {actor}, \"xp_delta\", cur - base, {}, {}{bug})",
                expected - 2,
                expected + 2
            ).expect("write to String");
        }
        AssertionKind::XpDeltaRange {
            from_checkpoint,
            min,
            max,
        } => {
            let fc = lua_str(from_checkpoint);
            writeln!(
                out,
                "        local base = (checkpoint_xp[{fc}] and checkpoint_xp[{fc}][{actor}]) or 0; local cur = (safe_valid(u) and u.GetCurrentXP) and u:GetCurrentXP() or 0; assert_range({cp}, {aid}, {actor}, \"xp_delta\", cur - base, {}, {}{bug})",
                min - 2,
                max + 2
            ).expect("write to String");
        }
        AssertionKind::AbilityOn {
            ability_key,
            expected,
        } => {
            let ak = lua_str(ability_key);
            let prop = lua_str(&format!("ability_on.{ability_key}"));
            let exp = if *expected { "true" } else { "false" };
            let bug_only = lua_bug_args(a.expected_dota_bug.as_ref());
            writeln!(
                out,
                "        local ab = safe_valid(u) and u:FindAbilityByName({ak}) or nil; if ab == nil then assert_missing_ability({cp}, {aid}, {actor}, {prop}, {exp}, {ak}{bug_only}) else local on = ((ab.GetToggleState and ab:GetToggleState()) or (ab.GetAutoCastState and ab:GetAutoCastState()) or false); assert_bool({cp}, {aid}, {actor}, {prop}, on, {exp}{bug}) end"
            ).expect("write to String");
        }
        AssertionKind::RuneExists { expected } => {
            let exp = if *expected { "true" } else { "false" };
            writeln!(
                out,
                "        assert_bool({cp}, {aid}, {actor}, \"rune_exists\", safe_valid(u), {exp}{bug})"
            ).expect("write to String");
        }
        AssertionKind::VisibleTo { viewer, expected } => {
            let v = lua_str(viewer);
            let prop = lua_str(&format!("visible_to.{viewer}"));
            let exp = if *expected { "true" } else { "false" };
            writeln!(
                out,
                "        local viewer_u = actors[{v}]; local vis = safe_valid(viewer_u) and safe_alive(u) and IsLocationVisible(viewer_u:GetTeamNumber(), u:GetAbsOrigin()) and viewer_u:CanEntityBeSeenByMyTeam(u) or false"
            ).expect("write to String");
            writeln!(
                out,
                "        assert_bool({cp}, {aid}, {actor}, {prop}, vis, {exp}{bug})"
            )
            .expect("write to String");
        }
    }
    writeln!(out, "      end").expect("write to String");
}

fn damage_prop_lua(damage_kind: Option<&DamageKindIr>, inflictor: Option<&str>) -> String {
    let suffix = match damage_kind {
        Some(DamageKindIr::Physical) => ".physical",
        Some(DamageKindIr::Magical) => ".magical",
        Some(DamageKindIr::Pure) => ".pure",
        None => "",
    };
    let infl_suffix = inflictor.map_or_else(String::new, |k| format!(".{k}"));
    lua_str(&format!("damage_taken{suffix}{infl_suffix}"))
}

fn emit_damage_dealt_lua(
    out: &mut String,
    actor_lua: &str,
    window: Option<&str>,
    inflictor: Option<&str>,
) {
    if let Some(ik) = inflictor {
        let ikl = lua_str(ik);
        let base = window.map_or_else(
            || "0".to_string(),
            |w| {
                let wl = lua_str(w);
                format!("((damage_windows_by_infl[{wl}] and damage_windows_by_infl[{wl}][{actor_lua}] and damage_windows_by_infl[{wl}][{actor_lua}][{ikl}]) or 0)")
            },
        );
        writeln!(
            out,
            "        local cur = (damage_taken_by_infl[{actor_lua}] and damage_taken_by_infl[{actor_lua}][{ikl}]) or 0"
        ).expect("write to String");
        let hits_base = window.map_or_else(
            || "0".to_string(),
            |w| {
                let wl = lua_str(w);
                format!("((damage_windows_hits_by_infl[{wl}] and damage_windows_hits_by_infl[{wl}][{actor_lua}] and damage_windows_hits_by_infl[{wl}][{actor_lua}][{ikl}]) or 0)")
            },
        );
        writeln!(
            out,
            "        local dealt = math.floor((cur - {base}) + 0.5)"
        )
        .expect("write to String");
        writeln!(
            out,
            "        local hits = ((damage_hits_by_infl[{actor_lua}] and damage_hits_by_infl[{actor_lua}][{ikl}]) or 0) - {hits_base}"
        ).expect("write to String");
    } else {
        let base = window.map_or_else(
            || "0".to_string(),
            |w| {
                let wl = lua_str(w);
                format!("((damage_windows[{wl}] and damage_windows[{wl}][{actor_lua}]) or 0)")
            },
        );
        let hits_base = window.map_or_else(
            || "0".to_string(),
            |w| {
                let wl = lua_str(w);
                format!(
                    "((damage_windows_hits[{wl}] and damage_windows_hits[{wl}][{actor_lua}]) or 0)"
                )
            },
        );
        writeln!(
            out,
            "        local dealt = math.floor(((damage_taken[{actor_lua}] or 0) - {base}) + 0.5)"
        )
        .expect("write to String");
        writeln!(
            out,
            "        local hits = (damage_hits[{actor_lua}] or 0) - {hits_base}"
        )
        .expect("write to String");
    }
}

const fn status_prop_name(flag: StatusFlagKind) -> &'static str {
    match flag {
        StatusFlagKind::Stunned => "stunned",
        StatusFlagKind::Silenced => "silenced",
        StatusFlagKind::Rooted => "rooted",
        StatusFlagKind::Muted => "muted",
        StatusFlagKind::Hexed => "hexed",
        StatusFlagKind::Disarmed => "disarmed",
        StatusFlagKind::Ethereal => "ethereal",
        StatusFlagKind::DebuffImmune => "debuff_immune",
        StatusFlagKind::Invulnerable => "invulnerable",
        StatusFlagKind::Invisible => "invisible",
        StatusFlagKind::Broken => "broken",
        StatusFlagKind::Taunted => "taunted",
        StatusFlagKind::Phased => "phased",
    }
}

fn emit_footer(out: &mut String, scenario: &ScenarioIr) {
    let sc_name = lua_str(&scenario.name);
    writeln!(out).expect("write to String");
    writeln!(out, "if _G.ORACLE_BATCH_MODE then").expect("write to String");
    writeln!(out, "  return {{ name = {sc_name}, run = run_scenario }}").expect("write to String");
    writeln!(out, "else").expect("write to String");
    writeln!(out, "  run_scenario(function() end)").expect("write to String");
    writeln!(out, "end").expect("write to String");
    writeln!(out, "-- ORACLE_EOF").expect("write to String");
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;

    use dotaoss_core::DOTA_ID;
    use dotaoss_proto::{AbilityId, DamageKind, HeroId, RulePreset};

    use super::{VscriptOptions, compile_to_vscript};
    use crate::vscript::ir::{AssertionKind, CheatOpIr, OrderIr, StepIr};
    use crate::vscript::recorder::ScenarioRecorder;
    use crate::vscript::run_in_dotaoss;
    use crate::{ARENA_WEST, DurationExt, Interval, ScenarioBuilder, Seat, arena_east};

    fn attach_recorder(
        s: &mut crate::TestServer,
        seats: &[crate::SeatSpec],
        all_vision: Option<bool>,
    ) {
        let mut rec = ScenarioRecorder::new(
            PathBuf::new(),
            s.tick_rate(),
            1,
            DOTA_ID,
            RulePreset::default(),
            false,
            false,
            false,
            all_vision,
            true,
            None,
            None,
            false,
            false,
            false,
            seats,
        );
        let views: Vec<_> = (0..seats.len()).map(|i| s.own_hero_view(i)).collect();
        let flags = vec![false; seats.len()];
        let attr = vec![0u8; seats.len()];
        rec.finalize_setup(
            s.current_tick(),
            seats,
            &views,
            &flags,
            &flags,
            &attr,
            true,
            true,
        );
        s.attach_vscript_recorder(rec);
    }

    fn take_ir(mut s: crate::TestServer) -> crate::vscript::ScenarioIr {
        s.recorder
            .take()
            .expect("attached recorder")
            .borrow()
            .scenario_clone()
    }

    #[test]
    fn unattributed_damage_on_emits_no_spell_amplification_flag() {
        let seats = [
            Seat::rad(HeroId::ABADDON)
                .at(ARENA_WEST)
                .item("item_kaya")
                .passive(),
            Seat::dire(HeroId::PUDGE).east(300).passive(),
        ];
        let (mut s, [a, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats(seats.clone())
            .build();
        attach_recorder(&mut s, &seats, Some(true));
        s.hero(foe).damage_on(a, 100, DamageKind::Pure);
        s.hero(foe).hit(a, 50, DamageKind::Pure);
        let ir = take_ir(s);
        let lua = compile_to_vscript(&ir, &VscriptOptions::default()).expect("compile lua");
        assert!(
            lua.contains("damage = 100, damage_type = DAMAGE_TYPE_PURE, damage_flags = DOTA_DAMAGE_FLAG_NO_SPELL_AMPLIFICATION"),
            "{lua}"
        );
        assert!(
            lua.contains(
                "damage = 50, damage_type = DAMAGE_TYPE_PURE, damage_flags = DOTA_DAMAGE_FLAG_NONE"
            ),
            "{lua}"
        );
        assert!(lua.trim_end().ends_with("-- ORACLE_EOF"));
    }

    #[test]
    fn fog_curio_tp_hold_and_power_treads_lower_cleanly() {
        let seats = [
            Seat::rad(HeroId::LION)
                .at(ARENA_WEST)
                .item("item_power_treads")
                .neutral_curio(2, "item_mana_draught", None)
                .teleport_requires_halt(false)
                .passive(),
            Seat::dire(HeroId::SVEN).east(1950).passive(),
        ];
        let (mut s, [lion, foe]) = ScenarioBuilder::new()
            .arena_defaults()
            .all_vision(false)
            .seats(seats.clone())
            .build();
        attach_recorder(&mut s, &seats, Some(false));
        s.hero(lion).use_item("item_power_treads");
        s.observe_visible(lion, foe).assert_false();
        let ir = take_ir(s);
        assert!(ir.unsupported.is_none(), "{:?}", ir.unsupported);
        assert!(!ir.setup.all_vision);
        assert!(!ir.setup.heroes[0].teleport_requires_halt);
        assert!(
            ir.setup.heroes[0]
                .neutral_item
                .as_ref()
                .unwrap()
                .curio_boost
        );
        assert!(ir.steps.iter().any(|st| matches!(
            st,
            StepIr::Order {
                order: OrderIr::UseItemNoTarget { item_key },
                ..
            } if item_key == "item_power_treads"
        )));

        let lua = compile_to_vscript(&ir, &VscriptOptions::default()).expect("compile lua");
        assert!(lua.contains("Convars:SetInt(\"dota_all_vision\", 0)"));
        assert!(lua.contains("Convars:SetInt(\"dota_all_vision\", 1)"));
        assert!(lua.contains("IsLocationVisible(viewer_u:GetTeamNumber(), u:GetAbsOrigin())"));
        assert!(lua.contains("art:SetLevel(2); u:AddItem(art)"));
        assert!(lua.contains(
            "CreateUnitByName(\"npc_dota_hero_lion\", p, true, nil, nil, DOTA_TEAM_GOODGUYS)"
        ));
        assert!(lua.contains("DOTA_UNIT_ORDER_CAST_NO_TARGET"));
        assert!(!lua.contains("DOTA_UNIT_ORDER_CAST_TOGGLE"));
        assert!(lua.contains("MAX_SEATS_PER_TEAM = 24"));
    }

    #[test]
    fn cooldown_10hz_ready_at_beat_count_entity_tracking_and_missing_ability_lower_cleanly() {
        let seats = [
            Seat::rad(HeroId::LINA)
                .at(ARENA_WEST)
                .learn(AbilityId::LIGHT_STRIKE_ARRAY, 1)
                .item("item_faerie_fire")
                .item("item_faerie_fire")
                .passive(),
            Seat::dire(HeroId::PUDGE).at(arena_east(500)).passive(),
        ];
        let (mut s, [lina, pudge]) = ScenarioBuilder::new()
            .arena_defaults()
            .seats(seats.clone())
            .build();
        attach_recorder(&mut s, &seats, Some(true));
        s.hero(lina).set_vitals(Some(200), None);
        s.hero(lina).use_item("item_faerie_fire").until_cast();
        s.hero(lina)
            .cast_on(AbilityId::LIGHT_STRIKE_ARRAY, arena_east(300))
            .until_cast();
        s.observe(lina)
            .item("item_faerie_fire")
            .cooldown
            .assert_in_10hz(Interval::data("shared CD", 4.0.s()..=5.0.s()));
        let ready = s.cooldown_ready_at(lina, "item_faerie_fire", 6.s());
        ready.assert_in_10hz(Interval::data("ready at 5s", 4.0.s()..=5.1.s()));
        s.observe(pudge).hp.assert_beat_count(
            s.observe(pudge).hp.value(),
            Interval::data("beat", 1..=10_000),
        );
        s.observe(lina)
            .ability(AbilityId::DRAGON_SLAVE)
            .cooldown
            .assert_eq_10hz(Duration::ZERO);
        let ir = take_ir(s);
        assert!(ir.unsupported.is_none(), "{:?}", ir.unsupported);
        // Mid-scenario cheats execute synchronously in Dota Lua without emitting an extra
        // live advance tick (preserving base timeline parity across existing scenarios).
        let cheat_idx = ir
            .steps
            .iter()
            .position(|st| {
                matches!(
                    st,
                    StepIr::Cheat {
                        op: CheatOpIr::SetVitals { .. }
                    }
                )
            })
            .expect("SetVitals recorded");
        assert!(
            !matches!(
                ir.steps.get(cheat_idx + 1),
                Some(StepIr::AdvanceTicks { ticks: 1 })
            ),
            "mid-scenario cheat must not emit a synthetic 1-tick live advance: {:?}",
            ir.steps
        );
        // Beat-count check enforces exact in runner.rs and range in Lua.
        let lua = compile_to_vscript(&ir, &VscriptOptions::default()).expect("compile lua");
        assert!(lua.contains("assert_cooldown_10hz("));
        assert!(lua.contains("assert_cooldown_ready_10hz("));
        assert!(lua.contains("it:IsCooldownReady()"));
        assert!(lua.contains("assert_missing_ability("));
        // Exact-entity tracking without by-name fallback when `ctx.ent` is set (P1-2), and
        // lag-only 10 Hz windows (P0-1: zero early slack).
        assert!(lua.contains(
            "local it = nil; if ctx.ent ~= nil then it = EntIndexToHScript(ctx.ent) else it = find_item_by_name("
        ));
        assert!(lua.contains(
            "if ctx.existed and (it == nil or not safe_valid(it) or not item_in_inventory(u, it)) then return true end"
        ));
        assert!(lua.contains(
            "local ab = nil; if ctx.ent ~= nil then ab = EntIndexToHScript(ctx.ent) else ab = u:FindAbilityByName("
        ));
        assert!(
            !lua.contains("or find_item_by_name("),
            "ItemUsed must never fall back to by-name lookup when ctx.ent is set"
        );
        assert!(
            !lua.contains("or u:FindAbilityByName("),
            "CastComplete must never fall back to by-name lookup when ctx.ent is set"
        );
        assert!(lua.contains("local adj_lo = math.max(0, lo - 0.002)"));
        assert!(lua.contains("local adj_hi = hi + (4.0 / 30.0) + 0.002"));
        assert!(!lua.contains("lo - 0.22"));
        assert!(!lua.contains("lo - 0.14"));
        // Verify no synthetic 1-tick advance sits between UseItemNoTarget and ItemUsed wait.
        let order_pos = lua
            .find("DOTA_UNIT_ORDER_CAST_NO_TARGET")
            .expect("UseItemNoTarget emitted");
        let wait_pos = lua[order_pos..]
            .find("kind = \"wait\"")
            .expect("ItemUsed wait emitted after order");
        assert!(
            !lua[order_pos..order_pos + wait_pos].contains("kind = \"advance\", ticks = 1"),
            "instant item wait must not insert a synthetic 1-tick advance before ItemUsed"
        );
        let mut wrong_exact = ir.clone();
        for step in &mut wrong_exact.steps {
            if let StepIr::Checkpoint(cp) = step {
                for a in &mut cp.assertions {
                    if let AssertionKind::HpBeatRange { exact, .. } = &mut a.kind {
                        *exact += 1;
                    }
                }
            }
        }
        let run_res = run_in_dotaoss(&wrong_exact).expect("run in dotaoss");
        assert!(!run_res.passed, "HpBeatRange must enforce exact in DotaOSS");
    }
}
