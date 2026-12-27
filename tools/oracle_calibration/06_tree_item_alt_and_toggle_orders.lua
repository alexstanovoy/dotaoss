-- Oracle calibration case 06: tree-targeted Quelling Blade, ALT toggle on Devour, and item toggle vs no-target.
-- Scenario: cal_06_tree_item_alt_and_toggle_orders

local SCENARIO = "cal_06_tree_item_alt_and_toggle_orders"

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

local function tree_target_index(t)
  if not safe_valid(t) then return -1 end
  if GetTreeIdForEntityIndex then
    local tid = GetTreeIdForEntityIndex(t:entindex())
    if tid ~= nil and tid >= 0 then return tid end
  end
  local world_trees = Entities and Entities.FindAllByClassname and Entities:FindAllByClassname("ent_dota_tree") or {}
  return #world_trees + t:entindex()
end

local function find_target_tree(pos)
  local best, best_d2 = nil, 256 * 256
  if GridNav and GridNav.GetAllTreesAroundPoint then
    for _, t in ipairs(GridNav:GetAllTreesAroundPoint(pos, 256, true) or {}) do
      if safe_valid(t) and (not t.IsStanding or t:IsStanding()) then
        local d = t:GetAbsOrigin() - pos
        local d2 = d.x * d.x + d.y * d.y
        if d2 < best_d2 then best = t; best_d2 = d2 end
      end
    end
  end
  if best == nil and Entities and Entities.FindAllByClassnameWithin then
    for _, t in ipairs(Entities:FindAllByClassnameWithin("dota_temp_tree", pos, 256) or {}) do
      if safe_valid(t) then
        local d = t:GetAbsOrigin() - pos
        local d2 = d.x * d.x + d.y * d.y
        if d2 < best_d2 then best = t; best_d2 = d2 end
      end
    end
  end
  return best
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
    if GridNav and GridNav.RegrowAllTrees then GridNav:RegrowAllTrees() end
  end

  local doom = CreateUnitByName("npc_dota_hero_doom_bringer", Vector(5056, -3192, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  doom:SetIdleAcquire(false)
  doom:SetForwardVector(Vector(1, 0, 0))
  local devour = doom:FindAbilityByName("doom_bringer_devour")
  devour:SetLevel(1)
  local qb = doom:AddItemByName("item_quelling_blade")
  local treads = doom:AddItemByName("item_power_treads")
  local rapier = doom:AddItemByName("item_rapier")
  doom:CalculateStatBonus(true)
  local tree_pos = Vector(5216, -3192, 128)
  local tree = CreateTempTree(tree_pos, 30.0)

  local alt0 = false
  local str0 = 0
  local rapier0 = false
  local step = 0

  thinker:SetContextThink("cal_06", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        if tick < 2 then return end
        alt0 = devour:GetAltCastState()
        str0 = doom:GetStrength()
        rapier0 = rapier:GetToggleState()
        local target_tree = find_target_tree(tree_pos)
        check("temp_tree_found", "doom", "tree_found", target_tree ~= nil, true, target_tree ~= nil)
        if target_tree ~= nil then
          ExecuteOrderFromTable({
            UnitIndex = doom:entindex(),
            OrderType = DOTA_UNIT_ORDER_CAST_TARGET_TREE,
            AbilityIndex = qb:entindex(),
            TargetIndex = tree_target_index(target_tree),
            Queue = false,
          })
        end
        step = 1
      elseif step == 1 then
        if tick >= 10 then
          local felled = (not safe_valid(tree)) or (tree.IsStanding ~= nil and not tree:IsStanding())
          local qb_cd = qb:GetCooldownTimeRemaining() > 0
          check("quelling_blade_fells_tree", "doom", "tree_felled", felled and qb_cd,
            "felled & cd>0", string.format("felled=%s cd=%.2f", tostring(felled), qb:GetCooldownTimeRemaining()))
          -- Issue ALT toggle on Doom Devour, NO_TARGET on Power Treads, TOGGLE on Divine Rapier.
          ExecuteOrderFromTable({
            UnitIndex = doom:entindex(),
            OrderType = DOTA_UNIT_ORDER_CAST_TOGGLE_ALT,
            AbilityIndex = devour:entindex(),
            Queue = false,
          })
          ExecuteOrderFromTable({
            UnitIndex = doom:entindex(),
            OrderType = DOTA_UNIT_ORDER_CAST_NO_TARGET,
            AbilityIndex = treads:entindex(),
            Queue = false,
          })
          ExecuteOrderFromTable({
            UnitIndex = doom:entindex(),
            OrderType = DOTA_UNIT_ORDER_CAST_TOGGLE,
            AbilityIndex = rapier:entindex(),
            Queue = false,
          })
          step = 2
        end
      elseif step == 2 then
        if tick >= 13 then
          local alt1 = devour:GetAltCastState()
          local str1 = doom:GetStrength()
          local rapier1 = rapier:GetToggleState()
          check("devour_alt_toggle_flips", "doom", "alt_cast_state", alt1 ~= alt0,
            tostring(not alt0), tostring(alt1))
          check("treads_no_target_switches_stat", "doom", "strength_changed", math.abs(str1 - str0) > 1,
            "!= " .. tostring(str0), tostring(str1))
          check("rapier_toggle_flips", "doom", "rapier_toggle", rapier1 ~= rapier0,
            tostring(not rapier0), tostring(rapier1))
          step = 3
        end
      end
    end)
    if not ok_step then fatal = tostring(err); step = 3 end
    if step < 3 then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_06", nil, 0)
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
