-- Oracle calibration case 04: explicit enemy attacker triggers Blink mute cooldown and breaks Healing Salve.
-- Scenario: cal_04_attacker_blink_and_salve

local SCENARIO = "cal_04_attacker_blink_and_salve"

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

  local rad = CreateUnitByName("npc_dota_hero_axe", Vector(0, 0, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  rad:SetIdleAcquire(false)
  rad:SetHealth(math.floor(rad:GetMaxHealth() * 0.5))
  local blink = rad:AddItemByName("item_blink")
  local flask = rad:AddItemByName("item_flask")

  local dire = CreateUnitByName("npc_dota_hero_axe", Vector(300, 0, 128), true, nil, nil, DOTA_TEAM_BADGUYS)
  dire:SetIdleAcquire(false)

  local step = 0
  thinker:SetContextThink("cal_04", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        -- Use Healing Salve on self.
        ExecuteOrderFromTable({
          UnitIndex = rad:entindex(),
          OrderType = DOTA_UNIT_ORDER_CAST_TARGET,
          AbilityIndex = flask:entindex(),
          TargetIndex = rad:entindex(),
          Queue = false,
        })
        step = 1
      elseif step == 1 then
        if tick >= 4 then
          local salve_on = rad:HasModifier("modifier_flask_healing")
          local blink_ready = blink:GetCooldownTimeRemaining() == 0
          check("salve_applied", "rad", "has_salve", salve_on, true, salve_on)
          check("blink_ready_before_hit", "rad", "blink_cd", blink_ready, 0, blink:GetCooldownTimeRemaining())
          -- Apply hero damage from explicit enemy attacker.
          ApplyDamage({
            victim = rad,
            attacker = dire,
            damage = 50,
            damage_type = DAMAGE_TYPE_PURE,
            damage_flags = DOTA_DAMAGE_FLAG_NONE,
          })
          step = 2
        end
      elseif step == 2 then
        if tick >= 6 then
          local blink_cd = blink:GetCooldownTimeRemaining()
          local salve_broken = not rad:HasModifier("modifier_flask_healing")
          check("enemy_hit_triggers_blink_cd", "rad", "blink_cd", blink_cd > 2.5 and blink_cd <= 3.05,
            "(2.5, 3.05]", string.format("%.3f", blink_cd))
          check("enemy_hit_breaks_salve", "rad", "salve_dispelled", salve_broken, true, salve_broken)
          step = 3
        end
      end
    end)
    if not ok_step then fatal = tostring(err); step = 3 end
    if step < 3 then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_04", nil, 0)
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
