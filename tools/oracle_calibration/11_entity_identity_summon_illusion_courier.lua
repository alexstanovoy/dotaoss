-- Oracle calibration case 11: entity-identity matching for summons & illusions and fountain courier spawning.
-- Scenario: cal_11_entity_identity_summon_illusion_courier

local SCENARIO = "cal_11_entity_identity_summon_illusion_courier"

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

local function find_fountain(team)
  for _, f in ipairs(Entities:FindAllByClassname("ent_dota_fountain")) do
    if safe_valid(f) and f:GetTeamNumber() == team then return f:GetAbsOrigin() end
  end
  return Vector(-7000, -6500, 384)
end

local function owns_summon(u, owner)
  local o1 = u.GetOwner and u:GetOwner() or nil
  local o2 = u.GetOwnerEntity and u:GetOwnerEntity() or nil
  if o1 == owner or o2 == owner then return true end
  local km = u:FindModifierByName("modifier_kill")
  if km ~= nil and km.GetCaster and km:GetCaster() == owner then return true end
  return false
end

local function owns_illusion(u, owner)
  if not u:IsIllusion() then return false end
  local im = u:FindModifierByName("modifier_illusion")
  if im ~= nil and im.GetCaster and im:GetCaster() == owner then return true end
  local o1 = u.GetOwner and u:GetOwner() or nil
  local o2 = u.GetOwnerEntity and u:GetOwnerEntity() or nil
  return o1 == owner or o2 == owner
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

  -- Two ownerless same-team Lycans + two ownerless same-team Terrorblades prove entity identity
  -- separates summons and illusions even when both owners share GetPlayerOwnerID() == -1.
  local lycan_a = CreateUnitByName("npc_dota_hero_lycan", Vector(0, 0, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  lycan_a:SetIdleAcquire(false)
  local wolves_a = lycan_a:FindAbilityByName("lycan_summon_wolves")
  wolves_a:SetLevel(1)

  local lycan_b = CreateUnitByName("npc_dota_hero_lycan", Vector(400, 0, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  lycan_b:SetIdleAcquire(false)
  local wolves_b = lycan_b:FindAbilityByName("lycan_summon_wolves")
  wolves_b:SetLevel(1)

  local tb_a = CreateUnitByName("npc_dota_hero_terrorblade", Vector(0, 400, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  tb_a:SetIdleAcquire(false)
  local conj_a = tb_a:FindAbilityByName("terrorblade_conjure_image")
  conj_a:SetLevel(1)

  local tb_b = CreateUnitByName("npc_dota_hero_terrorblade", Vector(400, 400, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  tb_b:SetIdleAcquire(false)
  local conj_b = tb_b:FindAbilityByName("terrorblade_conjure_image")
  conj_b:SetLevel(1)

  local ctrl, rpid = ensure_seat(DOTA_TEAM_GOODGUYS, 0)
  local fpos = find_fountain(DOTA_TEAM_GOODGUYS)
  local courier = ctrl and ctrl:SpawnCourierAtPosition(fpos) or nil
  if safe_valid(courier) and rpid >= 0 then courier:SetControllableByPlayer(rpid, true) end

  local step = 0
  thinker:SetContextThink("cal_11", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        if tick >= 2 then
          ExecuteOrderFromTable({ UnitIndex = lycan_a:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_NO_TARGET, AbilityIndex = wolves_a:entindex(), Queue = false })
          ExecuteOrderFromTable({ UnitIndex = lycan_b:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_NO_TARGET, AbilityIndex = wolves_b:entindex(), Queue = false })
          ExecuteOrderFromTable({ UnitIndex = tb_a:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_NO_TARGET, AbilityIndex = conj_a:entindex(), Queue = false })
          ExecuteOrderFromTable({ UnitIndex = tb_b:entindex(), OrderType = DOTA_UNIT_ORDER_CAST_NO_TARGET, AbilityIndex = conj_b:entindex(), Queue = false })
          step = 1
        end
      elseif step == 1 then
        if tick >= 25 then
          local wa, wb = {}, {}
          local ia, ib = {}, {}
          for _, u in ipairs(FindUnitsInRadius(DOTA_TEAM_GOODGUYS, Vector(200, 200, 128), nil, 2000,
              DOTA_UNIT_TARGET_TEAM_FRIENDLY, DOTA_UNIT_TARGET_ALL,
              DOTA_UNIT_TARGET_FLAG_INVULNERABLE + DOTA_UNIT_TARGET_FLAG_OUT_OF_WORLD, FIND_ANY_ORDER, false)) do
            if safe_valid(u) then
              if string.find(u:GetUnitName(), "npc_dota_lycan_wolf", 1, true) then
                if owns_summon(u, lycan_a) then wa[#wa + 1] = u:entindex() end
                if owns_summon(u, lycan_b) then wb[#wb + 1] = u:entindex() end
              elseif u:IsIllusion() and u:GetUnitName() == "npc_dota_hero_terrorblade" then
                if owns_illusion(u, tb_a) then ia[#ia + 1] = u:entindex() end
                if owns_illusion(u, tb_b) then ib[#ib + 1] = u:entindex() end
              end
            end
          end
          local wolves_disjoint = (#wa == 2 and #wb == 2 and wa[1] ~= wb[1] and wa[1] ~= wb[2] and wa[2] ~= wb[1] and wa[2] ~= wb[2])
          local illus_disjoint = (#ia == 1 and #ib == 1 and ia[1] ~= ib[1])
          check("summon_entity_identity_disjoint", "lycan", "wolves_per_owner", wolves_disjoint,
            "2 disjoint wolves each", string.format("a=%d b=%d", #wa, #wb))
          check("illusion_entity_identity_disjoint", "tb", "illusions_per_owner", illus_disjoint,
            "1 disjoint illusion each", string.format("a=%d b=%d", #ia, #ib))
          local courier_dist = safe_valid(courier) and (courier:GetAbsOrigin() - fpos):Length2D() or 99999
          check("courier_spawns_at_team_fountain", "courier", "fountain_dist",
            safe_valid(courier) and courier_dist < 400, "< 400", string.format("%.1f", courier_dist))
          step = 2
        end
      end
    end)
    if not ok_step then fatal = tostring(err); step = 2 end
    if step < 2 then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_11", nil, 0)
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
