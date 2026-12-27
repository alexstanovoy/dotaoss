-- Oracle calibration case 02: team player seat control for hero-bots (Scorched Earth & Doom Ogre Smash 1.4s).
-- Scenario: cal_02_seat_control_doom_neutral

local SCENARIO = "cal_02_seat_control_doom_neutral"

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

local function ensure_seat(team, slot)
  _G.__oracle_team_seats = _G.__oracle_team_seats or {}
  local pool = _G.__oracle_team_seats[team]
  if not pool then pool = {}; _G.__oracle_team_seats[team] = pool end
  local idx = (slot % 24) + 1
  local pid = pool[idx]
  if pid ~= nil then
    local p = PlayerResource and PlayerResource:GetPlayer(pid) or nil
    if p ~= nil then return p, pid end
  end
  local bot = GameRules:AddBotPlayerWithEntityScript("npc_dota_hero_wisp", "cal_seat_" .. team .. "_" .. idx, team, "", false)
  if safe_valid(bot) then
    local bpid = bot:GetPlayerOwnerID()
    UTIL_Remove(bot)
    if bpid ~= nil and bpid >= 0 then
      pool[idx] = bpid
      return PlayerResource:GetPlayer(bpid), bpid
    end
  end
  return nil, -1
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
    Convars:SetInt("dota_all_vision", 0)
    Convars:SetInt("dota_creeps_no_spawning", 1)
    Convars:SetInt("dota_ability_debug", 0)
  end

  local _, rpid = ensure_seat(DOTA_TEAM_GOODGUYS, 0)
  local _, dpid = ensure_seat(DOTA_TEAM_BADGUYS, 0)

  local doom = CreateUnitByName("npc_dota_hero_doom_bringer", Vector(5056, -3192, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  if rpid >= 0 then doom:SetControllableByPlayer(rpid, true) end
  doom:SetIdleAcquire(false)
  doom:SetForwardVector(Vector(1, 0, 0))
  doom:CalculateStatBonus(true)
  local devour = doom:FindAbilityByName("doom_bringer_devour")
  if devour then devour:SetLevel(1) end
  local scorched = doom:FindAbilityByName("doom_bringer_scorched_earth")
  if scorched then scorched:SetLevel(1) end

  local dire = CreateUnitByName("npc_dota_hero_axe", Vector(5236, -3192, 128), true, nil, nil, DOTA_TEAM_BADGUYS)
  if dpid >= 0 then dire:SetControllableByPlayer(dpid, true) end
  dire:SetIdleAcquire(false)
  dire:CalculateStatBonus(true)
  dire:SetHealth(dire:GetMaxHealth())

  local ogre = CreateUnitByName("npc_dota_neutral_ogre_mauler", Vector(5356, -3192, 128), true, nil, nil, DOTA_TEAM_NEUTRALS)
  ogre:SetIdleAcquire(false)

  local dire_hp0 = 0
  local phase = "start"
  local wait_ticks = 0
  local smash = nil
  local smash_start_tick = 0

  thinker:SetContextThink("cal_02", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if phase == "start" then
        if tick < 2 then return end
        dire:SetHealth(dire:GetMaxHealth())
        dire_hp0 = dire:GetHealth()
        check("seat_assigned", "doom", "player_owner_valid", rpid >= 0, ">= 0", rpid)
        -- Cast Scorched Earth and Devour the Ogre Bruiser.
        ExecuteOrderFromTable({
          UnitIndex = doom:entindex(),
          OrderType = DOTA_UNIT_ORDER_CAST_NO_TARGET,
          AbilityIndex = scorched:entindex(),
          Queue = false,
        })
        phase = "wait_scorched"
        wait_ticks = 0
      elseif phase == "wait_scorched" then
        wait_ticks = wait_ticks + 1
        if wait_ticks >= 45 then
          local damaged = dire:GetHealth() < dire_hp0
          check("scorched_earth_deals_damage", "dire", "hp_below_start", damaged,
            string.format("< %d", dire_hp0), dire:GetHealth())
          -- Ensure Devour acquires creep abilities (default alt-cast false steals abilities).
          ExecuteOrderFromTable({
            UnitIndex = doom:entindex(),
            OrderType = DOTA_UNIT_ORDER_CAST_TARGET,
            AbilityIndex = devour:entindex(),
            TargetIndex = ogre:entindex(),
            Queue = false,
          })
          phase = "wait_devour"
          wait_ticks = 0
        end
      elseif phase == "wait_devour" then
        wait_ticks = wait_ticks + 1
        smash = doom:FindAbilityByName("ogre_bruiser_ogre_smash")
        if safe_valid(smash) and smash:GetLevel() >= 1 and not devour:IsInAbilityPhase() then
          check("devour_gained_ogre_smash", "doom", "has_ogre_smash", true, true, true)
          doom:SetMana(doom:GetMaxMana())
          doom:SetForwardVector(Vector(1, 0, 0))
          smash_start_tick = tick
          ExecuteOrderFromTable({
            UnitIndex = doom:entindex(),
            OrderType = DOTA_UNIT_ORDER_CAST_POSITION,
            AbilityIndex = smash:entindex(),
            Position = Vector(5236, -3192, 128),
            Queue = false,
          })
          phase = "wait_smash"
          wait_ticks = 0
        elseif wait_ticks >= 60 then
          check("devour_gained_ogre_smash", "doom", "has_ogre_smash", false, true, false)
          phase = "done"
        end
      elseif phase == "wait_smash" then
        wait_ticks = wait_ticks + 1
        if smash:GetCooldownTimeRemaining() > 0.1 then
          local elapsed_secs = (tick - smash_start_tick) / 30.0
          -- Player-controlled hero casts Ogre Smash with 1.4s windup (neutral/unowned takes 2.8s).
          check("ogre_smash_hero_cast_point", "doom", "cast_windup_secs",
            elapsed_secs >= 1.25 and elapsed_secs <= 1.75, "[1.25, 1.75]", string.format("%.3f", elapsed_secs))
          phase = "done"
        elseif wait_ticks >= 120 then
          check("ogre_smash_hero_cast_point", "doom", "cast_windup_secs", false, "[1.25, 1.75]", "timeout")
          phase = "done"
        end
      end
    end)
    if not ok_step then fatal = tostring(err); phase = "done" end
    if phase ~= "done" then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_02", nil, 0)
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
