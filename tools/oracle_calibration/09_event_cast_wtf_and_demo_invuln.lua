-- Oracle calibration case 09: event-driven 0-CD/0-cost cast in WTF mode, Demo lm_take_no_damage, and damage filtering.
-- Scenario: cal_09_event_cast_wtf_and_demo_invuln

local SCENARIO = "cal_09_event_cast_wtf_and_demo_invuln"

local function safe_valid(u) return u ~= nil and not u:IsNull() end

local function json_escape(s)
  return tostring(s):gsub("\\", "\\\\"):gsub('"', '\\"'):gsub("\n", "\\n"):gsub("\r", "")
end

local function json_encode(v)
  local t = type(v)
  if t == "nil" then return "null"
  elseif t == "boolean" then return v and "true" or "false"
  elseif t == "number" then
    if v ~= v or v == math.huge or v == -math.huge then return "null" end
    return string.format("%.6g", v)
  elseif t == "string" then return '"' .. json_escape(v) .. '"'
  elseif t == "table" then
    local n = #v
    if n > 0 then
      local parts = {}
      for i = 1, n do parts[i] = json_encode(v[i]) end
      return "[" .. table.concat(parts, ",") .. "]"
    end
    local keys = {}
    for k in pairs(v) do keys[#keys + 1] = k end
    table.sort(keys, function(a, b) return tostring(a) < tostring(b) end)
    local parts = {}
    for i = 1, #keys do
      parts[i] = '"' .. json_escape(keys[i]) .. '":' .. json_encode(v[keys[i]])
    end
    return "{" .. table.concat(parts, ",") .. "}"
  end
  return "null"
end

local function is_protected(e)
  if not safe_valid(e) then return true end
  local cn = e:GetClassname() or ""
  return cn == "worldent" or cn == "dota_gamerules" or cn == "dota_player_manager"
    or cn == "dota_player_controller" or cn == "player"
    or cn == "dota_data_radiant" or cn == "dota_data_dire"
    or cn == "dota_data_neutral" or cn == "dota_data_spectator"
    or cn == "dota_data_custom1" or cn == "dota_data_nonspectator"
    or cn == "ent_dota_fountain" or cn == "ent_dota_shop"
    or cn == "ent_dota_tree" or cn == "dota_fow_blocker_node"
    or string.sub(cn, 1, 17) == "info_player_start"
    or string.sub(cn, 1, 4) == "env_" or string.sub(cn, 1, 5) == "func_"
    or string.sub(cn, 1, 8) == "trigger_" or string.sub(cn, 1, 6) == "point_"
    or string.sub(cn, 1, 6) == "logic_"
end

local function run(on_done)
  local pre = {}
  local e = Entities:First()
  while e ~= nil do
    if safe_valid(e) then pre[e:entindex()] = true end
    e = Entities:Next(e)
  end

  if LinkLuaModifier then
    pcall(LinkLuaModifier, "lm_take_no_damage", "lm_take_no_damage", LUA_MODIFIER_MOTION_NONE)
    pcall(LinkLuaModifier, "oracle_damage_listener", "oracle_damage_listener", LUA_MODIFIER_MOTION_NONE)
  end
  Convars:SetInt("dota_ability_debug", 1)
  if SendToServerConsole then SendToServerConsole("dota_ability_debug 1") end

  local thinker = Entities:FindByClassname(nil, "dota_gamerules")
  local total, passed, failed = 0, 0, 0
  local tick = 0
  local fatal = nil

  local function check(id, actor, prop, ok, expected, actual)
    total = total + 1
    if ok then passed = passed + 1 else failed = failed + 1 end
    print("ORACLE_JSON " .. json_encode({
      type = "assert", scenario = SCENARIO, checkpoint = "calib", id = id,
      actor = actor, property = prop, passed = ok, outcome = ok and "pass" or "fail",
      expected = tostring(expected), actual = tostring(actual), tick = tick,
    }))
  end

  local cast_events = 0
  local combat_hits = 0
  local combat_dmg = 0
  local hp_loss_dmg = 0
  local target_eid = -1

  local ab_l1 = ListenToGameEvent("dota_player_used_ability", function(ev)
    if ev and ev.abilityname == "lion_impale" then cast_events = cast_events + 1 end
  end, nil)
  local ab_l2 = ListenToGameEvent("dota_non_player_used_ability", function(ev)
    if ev and ev.abilityname == "lion_impale" then cast_events = cast_events + 1 end
  end, nil)
  _G.__oracle_on_ability_fully_cast = function(params)
    if params and safe_valid(params.ability) and params.ability:GetAbilityName() == "lion_impale" then
      cast_events = cast_events + 1
    end
  end
  _G.__oracle_on_take_damage = function(params)
    if not params or not safe_valid(params.unit) or params.unit:entindex() ~= target_eid then return end
    local dmg = params.damage or 0
    if dmg <= 0 then return end
    local flags = params.damage_flags or 0
    local hploss_flag = DOTA_DAMAGE_FLAG_HPLOSS or 32
    local is_hploss = (hploss_flag > 0) and (
      (bit and bit.band and (bit.band(flags, hploss_flag) ~= 0))
      or (math.floor(flags / hploss_flag) % 2 == 1)
    )
    if is_hploss then
      hp_loss_dmg = hp_loss_dmg + dmg
    else
      combat_hits = combat_hits + 1
      combat_dmg = combat_dmg + dmg
    end
  end

  local function cleanup()
    _G.__oracle_on_take_damage = nil
    _G.__oracle_on_ability_fully_cast = nil
    if ab_l1 then StopListeningToGameEvent(ab_l1); ab_l1 = nil end
    if ab_l2 then StopListeningToGameEvent(ab_l2); ab_l2 = nil end
    local rm = {}
    local cur = Entities:First()
    while cur ~= nil do
      if safe_valid(cur) and not pre[cur:entindex()] and cur ~= thinker and not is_protected(cur) then
        rm[#rm + 1] = cur
      end
      cur = Entities:Next(cur)
    end
    for i = 1, #rm do if safe_valid(rm[i]) then UTIL_Remove(rm[i]) end end
    Convars:SetInt("dota_ability_debug", 0)
    if SendToServerConsole then SendToServerConsole("dota_ability_debug 0") end
  end

  local helper = CreateUnitByName("npc_dota_hero_wisp", Vector(-7000, -6500, 384), false, nil, nil, DOTA_TEAM_GOODGUYS)
  helper:AddNoDraw()
  helper:SetIdleAcquire(false)
  helper:AddNewModifier(helper, nil, "oracle_damage_listener", {})

  local lion = CreateUnitByName("npc_dota_hero_lion", Vector(5056, -3192, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  lion:SetIdleAcquire(false)
  lion:SetForwardVector(Vector(1, 0, 0))
  lion:CalculateStatBonus(true)
  local impale = lion:FindAbilityByName("lion_impale")
  impale:SetLevel(1)

  local dire = CreateUnitByName("npc_dota_hero_axe", Vector(5306, -3192, 128), true, nil, nil, DOTA_TEAM_BADGUYS)
  dire:SetIdleAcquire(false)
  dire:CalculateStatBonus(true)
  dire:SetHealth(dire:GetMaxHealth())
  dire:AddNewModifier(dire, nil, "lm_take_no_damage", {})
  target_eid = dire:entindex()
  local dire_hp0 = 0

  local phase = "cast"
  local waited = 0
  thinker:SetContextThink("cal_09", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if phase == "cast" then
        if tick >= 2 then
          dire:SetHealth(dire:GetMaxHealth())
          dire_hp0 = dire:GetHealth()
          ExecuteOrderFromTable({
            UnitIndex = lion:entindex(),
            OrderType = DOTA_UNIT_ORDER_CAST_TARGET,
            AbilityIndex = impale:entindex(),
            TargetIndex = dire:entindex(),
            Queue = false,
          })
          phase = "wait_cast"
          waited = 0
        end
      elseif phase == "wait_cast" then
        waited = waited + 1
        if cast_events > 0 and dire:IsStunned() then
          check("wtf_cast_event_fired", "lion", "cast_events", cast_events > 0, "> 0", cast_events)
          check("wtf_zero_cd_and_mana", "lion", "impale_cd", impale:GetCooldownTimeRemaining() == 0,
            0, impale:GetCooldownTimeRemaining())
          check("demo_invuln_not_untargetable", "dire", "is_invulnerable", not dire:IsInvulnerable(),
            false, dire:IsInvulnerable())
          check("demo_invuln_allows_stun", "dire", "is_stunned", dire:IsStunned(), true, dire:IsStunned())
          check("demo_invuln_blocks_damage", "dire", "hp_unchanged", dire:GetHealth() == dire_hp0,
            dire_hp0, dire:GetHealth())
          check("zero_damage_hit_ignored", "dire", "combat_hits", combat_hits == 0, 0, combat_hits)
          -- Remove Demo invulnerability, apply HP-loss damage then real combat damage.
          dire:RemoveModifierByName("lm_take_no_damage")
          dire_hp0 = dire:GetHealth()
          ApplyDamage({
            victim = dire,
            attacker = lion,
            damage = 100,
            damage_type = DAMAGE_TYPE_PURE,
            damage_flags = DOTA_DAMAGE_FLAG_HPLOSS,
          })
          phase = "check_hploss"
          waited = 0
        elseif waited >= 60 then
          check("wtf_cast_event_fired", "lion", "cast_events", false, "> 0 & stunned",
            string.format("ev=%d stunned=%s", cast_events, tostring(dire:IsStunned())))
          phase = "done"
        end
      elseif phase == "check_hploss" then
        waited = waited + 1
        if waited >= 2 then
          local hp_drop = dire_hp0 - dire:GetHealth()
          check("hploss_reduces_hp_without_combat_hit", "dire", "hp_drop",
            hp_drop >= 95 and hp_drop <= 102, "[95, 102]", hp_drop)
          check("hploss_not_counted_as_combat_hit", "dire", "combat_hits", combat_hits == 0, 0, combat_hits)
          ApplyDamage({
            victim = dire,
            attacker = lion,
            damage = 50,
            damage_type = DAMAGE_TYPE_PURE,
            damage_flags = DOTA_DAMAGE_FLAG_NONE,
          })
          phase = "check_combat"
          waited = 0
        end
      elseif phase == "check_combat" then
        waited = waited + 1
        if waited >= 2 then
          check("combat_damage_hit_counted", "dire", "combat_hits", combat_hits == 1, 1, combat_hits)
          check("combat_damage_amount", "dire", "combat_dmg", math.abs(combat_dmg - 50) < 1.0, 50, combat_dmg)
          phase = "done"
        end
      end
    end)
    if not ok_step then fatal = tostring(err); phase = "done" end
    if phase ~= "done" then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_09", nil, 0)
    print("ORACLE_CASE_RESULT " .. json_encode({
      scenario = SCENARIO, passed = (fatal == nil and failed == 0),
      assertions_total = total, assertions_passed = passed, assertions_failed = failed,
      ticks = tick, error = fatal, think_order_ok = true,
    }))
    if on_done then on_done() end
    return nil
  end, 1.0 / 30.0)
end

if _G.ORACLE_BATCH_MODE then
  return { name = SCENARIO, run = run }
else
  run(nil)
end
-- ORACLE_EOF
