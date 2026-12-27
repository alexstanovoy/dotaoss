-- Oracle calibration case 01: real-item-backed modifiers from an off-map helper.
-- Scenario: cal_01_item_backed_modifiers

local SCENARIO = "cal_01_item_backed_modifiers"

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

local function find_fountain(team)
  if Entities and Entities.FindAllByClassname then
    for _, f in ipairs(Entities:FindAllByClassname("ent_dota_fountain")) do
      if safe_valid(f) and f:GetTeamNumber() == team then return f:GetAbsOrigin() end
    end
  end
  return team == DOTA_TEAM_BADGUYS and Vector(6800, 6500, 384) or Vector(-7000, -6500, 384)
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

  local helper = CreateUnitByName("npc_dota_hero_wisp", find_fountain(DOTA_TEAM_GOODGUYS), false, nil, nil, DOTA_TEAM_GOODGUYS)
  helper:AddNoDraw()
  helper:SetIdleAcquire(false)
  helper:AddNewModifier(helper, nil, "modifier_invulnerable", {})
  local items = {}
  for _, k in ipairs({"item_black_king_bar", "item_ghost", "item_sheepstick", "item_silver_edge"}) do
    items[k] = helper:AddItemByName(k)
  end

  local lina = CreateUnitByName("npc_dota_hero_lina", Vector(5056, -3192, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  lina:SetIdleAcquire(false)
  lina:CalculateStatBonus(true)
  local dire = CreateUnitByName("npc_dota_hero_axe", Vector(5456, -3192, 128), true, nil, nil, DOTA_TEAM_BADGUYS)
  dire:SetIdleAcquire(false)
  dire:CalculateStatBonus(true)

  local base_mr = 0
  local base_ms = 0
  local step = 0

  thinker:SetContextThink("cal_01", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        base_mr = lina:Script_GetMagicalArmorValue(nil)
        base_ms = lina:GetIdealSpeed()
        -- Apply BKB backed by the real item handle from helper.
        lina:AddNewModifier(lina, items["item_black_king_bar"], "modifier_black_king_bar_immune", {duration = 6})
        step = 1
      elseif step == 1 then
        local bkb_mr = lina:Script_GetMagicalArmorValue(nil)
        local expected_bkb = 1.0 - (1.0 - base_mr) * 0.40
        local carried = 0
        -- Exclude slot 15 (default starting TP scroll) to confirm helper items never enter hero inventory.
        for _, s in ipairs({0, 1, 2, 3, 4, 5, 6, 7, 8, 16, 17}) do
          if lina:GetItemInSlot(s) ~= nil then carried = carried + 1 end
        end
        check("bkb_debuff_immune", "lina", "debuff_immune", lina:IsDebuffImmune(), true, lina:IsDebuffImmune())
        check("bkb_magic_resist", "lina", "magic_resist", math.abs(bkb_mr - expected_bkb) < 0.01 and bkb_mr > 0.65,
          string.format("~%.4f (base=%.4f)", expected_bkb, base_mr), string.format("%.4f", bkb_mr))
        check("bkb_no_inv_pollution", "lina", "carried_items", carried == 0, 0, carried)
        lina:RemoveModifierByName("modifier_black_king_bar_immune")
        lina:AddNewModifier(lina, items["item_ghost"], "modifier_ghost_state", {duration = 4})
        step = 2
      elseif step == 2 then
        local ghost_mr = lina:Script_GetMagicalArmorValue(nil)
        check("ghost_magic_amp", "lina", "magic_resist", ghost_mr < base_mr - 0.20,
          string.format("< %.4f", base_mr - 0.20), string.format("%.4f", ghost_mr))
        lina:RemoveModifierByName("modifier_ghost_state")
        lina:AddNewModifier(dire, items["item_sheepstick"], "modifier_sheepstick_debuff", {duration = 3.5})
        step = 3
      elseif step == 3 then
        local hex_ms = lina:GetIdealSpeed()
        check("hex_status", "lina", "hexed", lina:IsHexed(), true, lina:IsHexed())
        check("hex_move_speed", "lina", "move_speed", math.abs(hex_ms - 140.0) < 0.5 and base_ms > 250,
          "140", string.format("%.2f (base=%.1f)", hex_ms, base_ms))
        lina:RemoveModifierByName("modifier_sheepstick_debuff")
        dire:AddNewModifier(lina, items["item_silver_edge"], "modifier_silver_edge_debuff", {duration = 4})
        step = 4
      elseif step == 4 then
        check("silver_edge_break", "dire", "passives_disabled", dire:PassivesDisabled(), true, dire:PassivesDisabled())
        step = 5
      end
    end)
    if not ok_step then fatal = tostring(err); step = 5 end
    if step < 5 then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_01", nil, 0)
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
