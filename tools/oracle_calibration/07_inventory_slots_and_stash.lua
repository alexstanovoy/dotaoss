-- Oracle calibration case 07: inventory slots 0..5, 15, 16, 17 include neutral enchantment without leaking stash 9..14.
-- Scenario: cal_07_inventory_slots_and_stash

local SCENARIO = "cal_07_inventory_slots_and_stash"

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

local CARRIED_SLOTS = {0, 1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17}
local STASH_SLOTS = {9, 10, 11, 12, 13, 14}
local ALL_SLOTS = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17}

local function count_in_slots(u, name, slots)
  local n = 0
  for i = 1, #slots do
    local it = u:GetItemInSlot(slots[i])
    if safe_valid(it) and it:GetAbilityName() == name then n = n + 1 end
  end
  return n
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

  local hero = CreateUnitByName("npc_dota_hero_axe", Vector(0, 0, 128), true, nil, nil, DOTA_TEAM_GOODGUYS)
  hero:SetIdleAcquire(false)
  -- Active carried Iron Branch in slot 0, second Iron Branch moved to stash slot 9.
  hero:AddItemByName("item_branches")
  local b2 = hero:AddItemByName("item_branches")
  for s = 0, 8 do
    if hero:GetItemInSlot(s) == b2 then
      hero:SwapItems(s, 9)
      break
    end
  end
  -- Neutral artifact (slot 16) + neutral enchantment (slot 17).
  hero:AddItemByName("item_chipped_vest")
  local ench = CreateItem("item_enhancement_brawny", hero, hero)
  if safe_valid(ench) then
    ench:SetLevel(1)
    hero:AddItem(ench)
  end

  thinker:SetContextThink("cal_07", function()
    tick = tick + 1
    if tick < 2 then return 1.0 / 30.0 end
    local ok_step, err = pcall(function()
      local slot16 = hero:GetItemInSlot(16)
      local slot17 = hero:GetItemInSlot(17)
      local carried_branches = count_in_slots(hero, "item_branches", CARRIED_SLOTS)
      local stashed_branches = count_in_slots(hero, "item_branches", STASH_SLOTS)
      local total_branches = count_in_slots(hero, "item_branches", ALL_SLOTS)
      local carried_ench = count_in_slots(hero, "item_enhancement_brawny", CARRIED_SLOTS)
      check("slot_16_neutral_artifact", "hero", "slot_16",
        safe_valid(slot16) and slot16:GetAbilityName() == "item_chipped_vest",
        "item_chipped_vest", safe_valid(slot16) and slot16:GetAbilityName() or "nil")
      check("slot_17_neutral_enchantment", "hero", "slot_17",
        safe_valid(slot17) and slot17:GetAbilityName() == "item_enhancement_brawny",
        "item_enhancement_brawny", safe_valid(slot17) and slot17:GetAbilityName() or "nil")
      check("carried_slots_sees_slot_17", "hero", "enchantment_carried", carried_ench == 1, 1, carried_ench)
      check("carried_slots_excludes_stash", "hero", "carried_branches", carried_branches == 1, 1, carried_branches)
      check("stash_slot_holds_second_branch", "hero", "stashed_branches", stashed_branches == 1, 1, stashed_branches)
      check("all_slots_sees_both_branches", "hero", "total_branches", total_branches == 2, 2, total_branches)
    end)
    if not ok_step then fatal = tostring(err) end
    cleanup()
    thinker:SetContextThink("cal_07", nil, 0)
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
