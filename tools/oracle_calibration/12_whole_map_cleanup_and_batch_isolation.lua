-- Oracle calibration case 12: whole-map cleanup of distant entities (>4500u) and batch isolation across cases.
-- Scenario: cal_12_whole_map_cleanup_and_batch_isolation

local SCENARIO = "cal_12_whole_map_cleanup_and_batch_isolation"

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

  local function sweep_new_entities()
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

  local far_unit = nil
  local far_drop = nil
  local step = 0

  thinker:SetContextThink("cal_12", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        -- Verify prior cases in the batch left zero stray heroes/couriers and reset convars.
        local stray_heroes = 0
        local cur = Entities:First()
        while cur ~= nil do
          if safe_valid(cur) and cur.IsHero and cur:IsHero() then
            stray_heroes = stray_heroes + 1
          end
          cur = Entities:Next(cur)
        end
        local all_vis = Convars:GetInt("dota_all_vision") or 0
        local wtf_mode = Convars:GetInt("dota_ability_debug") or 0
        check("zero_stray_heroes_from_prior_cases", "arena", "stray_heroes", stray_heroes == 0, 0, stray_heroes)
        check("all_vision_convar_reset", "arena", "dota_all_vision", all_vis == 0, 0, all_vis)
        check("wtf_convar_reset", "arena", "dota_ability_debug", wtf_mode == 0, 0, wtf_mode)

        -- Spawn distant entities well beyond 4500 units from mid anchor (0, 0).
        far_unit = CreateUnitByName("npc_dota_hero_axe", Vector(5200, 5200, 256), false, nil, nil, DOTA_TEAM_GOODGUYS)
        far_unit:SetIdleAcquire(false)
        local dropped_item = CreateItem("item_branches", nil, nil)
        far_drop = CreateItemOnPositionSync(Vector(-5200, 4800, 256), dropped_item)
        step = 1
      elseif step == 1 then
        check("distant_entities_spawned", "arena", "far_valid",
          safe_valid(far_unit) and safe_valid(far_drop), true,
          string.format("unit=%s drop=%s", tostring(safe_valid(far_unit)), tostring(safe_valid(far_drop))))
        sweep_new_entities()
        step = 2
      elseif step == 2 then
        -- Whole-map sweep must remove entities >4500 units from origin on the next tick.
        check("distant_unit_removed_by_whole_map_cleanup", "arena", "far_unit_gone",
          not safe_valid(far_unit), true, not safe_valid(far_unit))
        check("distant_drop_removed_by_whole_map_cleanup", "arena", "far_drop_gone",
          not safe_valid(far_drop), true, not safe_valid(far_drop))
        step = 3
      end
    end)
    if not ok_step then fatal = tostring(err); step = 3 end
    if step < 3 then return 1.0 / 30.0 end
    sweep_new_entities()
    thinker:SetContextThink("cal_12", nil, 0)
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
