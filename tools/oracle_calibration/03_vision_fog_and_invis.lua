-- Oracle calibration case 03: no blanket dota_all_vision; AddFOWViewer grants ground vision without revealing invis.
-- Scenario: cal_03_vision_fog_and_invis

local SCENARIO = "cal_03_vision_fog_and_invis"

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

  Convars:SetInt("dota_all_vision", 0)
  if SendToServerConsole then SendToServerConsole("dota_all_vision 0") end
  GameRules:SetTimeOfDay(0.25)

  local thinker = Entities:FindByClassname(nil, "dota_gamerules")
  local total, passed, failed = 0, 0, 0
  local tick = 0
  local fatal = nil
  local fow_ids = {}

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
    for _, fv in ipairs(fow_ids) do
      if RemoveFOWViewer and fv[2] ~= nil then RemoveFOWViewer(fv[1], fv[2]) end
    end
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
  end

  local far_pos = Vector(2600, 0, 128)
  local near_pos = Vector(300, 0, 128)

  local rad = CreateUnitByName("npc_dota_hero_axe", Vector(0, 0, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  rad:SetIdleAcquire(false)
  local far_enemy = CreateUnitByName("npc_dota_hero_axe", far_pos, true, nil, nil, DOTA_TEAM_BADGUYS)
  far_enemy:SetIdleAcquire(false)
  local invis_enemy = CreateUnitByName("npc_dota_hero_bounty_hunter", near_pos, true, nil, nil, DOTA_TEAM_BADGUYS)
  invis_enemy:SetIdleAcquire(false)
  invis_enemy:AddNewModifier(invis_enemy, nil, "modifier_invisible", {duration = 15})

  local step = 0
  thinker:SetContextThink("cal_03", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        -- Let fog grid settle 3 ticks.
        if tick >= 3 then
          local fogged = not IsLocationVisible(DOTA_TEAM_GOODGUYS, far_pos)
          local far_hidden = not rad:CanEntityBeSeenByMyTeam(far_enemy)
          check("far_pos_in_fog", "rad", "location_fogged", fogged, true, fogged)
          check("far_enemy_not_visible", "rad", "far_hidden", far_hidden, true, far_hidden)
          fow_ids[#fow_ids + 1] = { DOTA_TEAM_GOODGUYS, AddFOWViewer(DOTA_TEAM_GOODGUYS, far_pos, 800, 10, false) }
          fow_ids[#fow_ids + 1] = { DOTA_TEAM_GOODGUYS, AddFOWViewer(DOTA_TEAM_GOODGUYS, near_pos, 800, 10, false) }
          step = 1
        end
      elseif step == 1 then
        if tick >= 6 then
          local lit = IsLocationVisible(DOTA_TEAM_GOODGUYS, far_pos)
          local far_seen = rad:CanEntityBeSeenByMyTeam(far_enemy)
          local is_invis = invis_enemy:IsInvisible()
          local invis_hidden = not rad:CanEntityBeSeenByMyTeam(invis_enemy)
          check("fow_viewer_reveals_ground", "rad", "location_visible", lit, true, lit)
          check("fow_viewer_reveals_visible_enemy", "rad", "far_visible", far_seen, true, far_seen)
          check("invis_enemy_is_invisible", "invis_enemy", "invisible", is_invis, true, is_invis)
          check("fow_viewer_does_not_reveal_invis", "rad", "invis_hidden", invis_hidden, true, invis_hidden)
          step = 2
        end
      end
    end)
    if not ok_step then fatal = tostring(err); step = 2 end
    if step < 2 then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_03", nil, 0)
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
