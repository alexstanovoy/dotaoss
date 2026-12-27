-- Oracle calibration case 08: ethereal detection uses explicit ethereal modifier list, never IsAttackImmune().
-- Scenario: cal_08_ethereal_modifier_list

local SCENARIO = "cal_08_ethereal_modifier_list"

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

local ETHEREAL_MODIFIERS = {
  "modifier_ghost_state",
  "modifier_item_ethereal_blade_ethereal",
  "modifier_pugna_decrepify",
  "modifier_necrolyte_ghost_shroud_active",
  "modifier_necrophos_death_seeker_ethereal",
  "modifier_leshrac_decrepify",
  "modifier_muerta_pierce_the_veil_buff",
  "modifier_muerta_spectral_slug_ethereal",
  "modifier_muerta_spectral_blast_ethereal",
}

local function is_ethereal(u)
  if not safe_valid(u) then return false end
  for i = 1, #ETHEREAL_MODIFIERS do
    if u:HasModifier(ETHEREAL_MODIFIERS[i]) then return true end
  end
  return false
end

local function run(on_done)
  local pre = {}
  local e = Entities:First()
  while e ~= nil do
    if safe_valid(e) then pre[e:entindex()] = true end
    e = Entities:Next(e)
  end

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

  local function cleanup()
    local rm = {}
    local cur = Entities:First()
    while cur ~= nil do
      if safe_valid(cur) and not pre[cur:entindex()] and cur ~= thinker and not is_protected(cur) then
        rm[#rm + 1] = cur
      end
      cur = Entities:Next(cur)
    end
    for i = 1, #rm do if safe_valid(rm[i]) then UTIL_Remove(rm[i]) end end
  end

  local hero = CreateUnitByName("npc_dota_hero_axe", Vector(5056, -3192, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  hero:SetIdleAcquire(false)
  local od = CreateUnitByName("npc_dota_hero_obsidian_destroyer", Vector(5256, -3192, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  od:SetIdleAcquire(false)
  local astral = od:FindAbilityByName("obsidian_destroyer_astral_imprisonment")
  if astral then astral:SetLevel(1) end
  local target = CreateUnitByName("npc_dota_hero_axe", Vector(5356, -3192, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  target:SetIdleAcquire(false)
  local helper = CreateUnitByName("npc_dota_hero_wisp", Vector(-7000, -6500, 384), false, nil, nil, DOTA_TEAM_GOODGUYS)
  helper:AddNoDraw()
  helper:SetIdleAcquire(false)
  local ghost_item = helper:AddItemByName("item_ghost")

  local step = 0
  thinker:SetContextThink("cal_08", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        -- Fountain invulnerability and Astral Imprisonment are NOT ethereal even when attack-immune/invulnerable.
        hero:AddNewModifier(hero, nil, "modifier_fountain_invulnerability", {duration = 5})
        if astral then
          ExecuteOrderFromTable({
            UnitIndex = od:entindex(),
            OrderType = DOTA_UNIT_ORDER_CAST_TARGET,
            AbilityIndex = astral:entindex(),
            TargetIndex = target:entindex(),
            Queue = false,
          })
        end
        step = 1
      elseif step == 1 then
        if tick < 15 then return end
        local fountain = Entities:FindByClassname(nil, "ent_dota_fountain")
        check("fountain_entity_is_not_ethereal", "fountain", "ethereal",
          safe_valid(fountain) and fountain:IsInvulnerable() and not is_ethereal(fountain),
          "invuln=true ethereal=false",
          string.format("valid=%s invuln=%s ethereal=%s",
            tostring(safe_valid(fountain)),
            tostring(safe_valid(fountain) and fountain:IsInvulnerable() or false),
            tostring(is_ethereal(fountain))))
        check("fountain_invuln_is_not_ethereal", "hero", "ethereal",
          hero:IsInvulnerable() and not is_ethereal(hero),
          "invuln=true ethereal=false",
          string.format("invuln=%s ethereal=%s", tostring(hero:IsInvulnerable()), tostring(is_ethereal(hero))))
        check("astral_imprisonment_is_not_ethereal", "target", "banish_non_ethereal",
          target:IsOutOfGame() and target:IsInvulnerable() and not is_ethereal(target),
          "out_of_game=true invuln=true ethereal=false",
          string.format("out_of_game=%s invuln=%s ethereal=%s",
            tostring(target:IsOutOfGame()), tostring(target:IsInvulnerable()), tostring(is_ethereal(target))))
        hero:RemoveModifierByName("modifier_fountain_invulnerability")
        hero:AddNewModifier(hero, ghost_item, "modifier_ghost_state", {duration = 4})
        step = 2
      elseif step == 2 then
        check("ghost_state_is_attack_immune", "hero", "attack_immune", hero:IsAttackImmune(), true, hero:IsAttackImmune())
        check("ghost_state_is_ethereal", "hero", "ethereal", is_ethereal(hero), true, is_ethereal(hero))
        step = 3
      end
    end)
    if not ok_step then fatal = tostring(err); step = 3 end
    if step < 3 then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_08", nil, 0)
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
