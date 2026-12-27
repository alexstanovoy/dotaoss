-- Oracle calibration case 05: per-hero SetIdleAcquire and team facing restoration after Hold().
-- Scenario: cal_05_auto_acquire_and_hold_facing

local SCENARIO = "cal_05_auto_acquire_and_hold_facing"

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

  Convars:SetInt("dota_player_units_auto_attack_mode", 0)
  Convars:SetInt("dota_player_units_auto_attack_after_spell", 0)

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
    Convars:SetInt("dota_player_units_auto_attack_mode", 0)
    Convars:SetInt("dota_player_units_auto_attack_after_spell", 0)
  end

  local rad = CreateUnitByName("npc_dota_hero_axe", Vector(5056, -3192, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  rad:SetIdleAcquire(false)
  rad:CalculateStatBonus(true)
  rad:SetHealth(rad:GetMaxHealth())
  rad:Hold()
  rad:SetForwardVector(Vector(0.707107, 0.707107, 0))

  local dire = CreateUnitByName("npc_dota_hero_axe", Vector(5196, -3192, 128), true, nil, nil, DOTA_TEAM_BADGUYS)
  dire:SetIdleAcquire(false)
  dire:CalculateStatBonus(true)
  dire:SetHealth(dire:GetMaxHealth())
  dire:Hold()
  dire:SetForwardVector(Vector(-0.707107, -0.707107, 0))

  local dire_hp0 = 0
  local creep_passive = nil
  local creep_auto = nil
  local target_passive = nil
  local target_auto = nil
  local target_passive_hp0 = 0
  local target_auto_hp0 = 0
  local step = 0
  local auto_ticks = 0

  thinker:SetContextThink("cal_05", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        if tick >= 2 then
          dire:SetHealth(dire:GetMaxHealth())
          dire_hp0 = dire:GetHealth()
          local rf = rad:GetForwardVector()
          local df = dire:GetForwardVector()
          check("radiant_facing_restored_after_hold", "rad", "forward_ne",
            rf.x > 0.5 and rf.y > 0.5, "NE (>0.5, >0.5)", string.format("(%.3f, %.3f)", rf.x, rf.y))
          check("dire_facing_restored_after_hold", "dire", "forward_sw",
            df.x < -0.5 and df.y < -0.5, "SW (<-0.5, <-0.5)", string.format("(%.3f, %.3f)", df.x, df.y))
          -- Spawn two identical melee units next to enemies: one with SetIdleAcquire(false),
          -- one with SetIdleAcquire(true), proving per-unit auto-acquire control works both ways.
          Convars:SetInt("dota_player_units_auto_attack_mode", 2)
          Convars:SetInt("dota_player_units_auto_attack_after_spell", 2)
          creep_passive = CreateUnitByName("npc_dota_creep_goodguys_melee", Vector(5056, -3340, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
          creep_passive:SetIdleAcquire(false)
          target_passive = CreateUnitByName("npc_dota_creep_badguys_melee", Vector(5160, -3340, 128), true, nil, nil, DOTA_TEAM_BADGUYS)
          target_passive:SetIdleAcquire(false)
          target_passive_hp0 = target_passive:GetHealth()

          creep_auto = CreateUnitByName("npc_dota_creep_goodguys_melee", Vector(5400, -3340, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
          creep_auto:SetIdleAcquire(true)
          target_auto = CreateUnitByName("npc_dota_creep_badguys_melee", Vector(5504, -3340, 128), true, nil, nil, DOTA_TEAM_BADGUYS)
          target_auto:SetIdleAcquire(false)
          target_auto_hp0 = target_auto:GetHealth()
          step = 1
          auto_ticks = 0
        end
      elseif step == 1 then
        auto_ticks = auto_ticks + 1
        if auto_ticks >= 45 then
          check("hero_no_auto_attack_when_disabled", "dire", "hp_unchanged",
            dire:GetHealth() == dire_hp0, dire_hp0, dire:GetHealth())
          check("unit_no_auto_attack_when_disabled", "target_passive", "hp_unchanged",
            target_passive:GetHealth() == target_passive_hp0, target_passive_hp0, target_passive:GetHealth())
          check("auto_attack_fires_when_enabled", "target_auto", "hp_decreased",
            target_auto:GetHealth() < target_auto_hp0,
            string.format("< %d", target_auto_hp0), target_auto:GetHealth())
          step = 2
        end
      end
    end)
    if not ok_step then fatal = tostring(err); step = 2 end
    if step < 2 then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_05", nil, 0)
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
