-- Oracle calibration case 10: real shop range, secret shop rejection, stash placement, stock limits, and 10s full sellback.
-- Scenario: cal_10_real_shop_stock_and_sellback

local SCENARIO = "cal_10_real_shop_stock_and_sellback"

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

local STASH_SLOTS = {9, 10, 11, 12, 13, 14}
local function find_item_slot(u, it)
  for s = 0, 17 do if u:GetItemInSlot(s) == it then return s end end
  return -1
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
  local case_stock = {}
  local modified_stock = {}

  local function check(id, actor, prop, ok, expected, actual)
    total = total + 1
    if ok then passed = passed + 1 else failed = failed + 1 end
    print("ORACLE_JSON " .. json_encode({
      type = "assert", scenario = SCENARIO, checkpoint = "calib", id = id,
      actor = actor, property = prop, passed = ok, outcome = ok and "pass" or "fail",
      expected = tostring(expected), actual = tostring(actual), tick = tick,
    }))
  end

  local function order_buy(u, item_key, secret_shop, init_stock)
    local pid = u:GetPlayerOwnerID()
    if pid == nil or pid < 0 then return false end
    local team = u:GetTeamNumber()
    local at_home = u:IsInRangeOfShop(0, true)
    local at_secret = u:IsInRangeOfShop(2, true)
    if secret_shop and not at_secret then return false end
    local cost = GetItemCost(item_key)
    if cost < 0 or PlayerResource:GetGold(pid) < cost then return false end
    local stock_key, cur_stock = nil, nil
    if init_stock ~= nil then
      stock_key = tostring(team) .. ":" .. item_key
      cur_stock = case_stock[stock_key]
      if cur_stock == nil then
        local eng = GameRules:GetItemStockCount(team, item_key, -1)
        cur_stock = (eng > 0) and eng or init_stock
        modified_stock[stock_key] = { team = team, item = item_key, initial = cur_stock }
      end
      if cur_stock <= 0 then return false end
    end
    local to_stash = (not secret_shop) and (not at_home)
    local free_stash = nil
    if to_stash then
      for i = 1, #STASH_SLOTS do
        if u:GetItemInSlot(STASH_SLOTS[i]) == nil then free_stash = STASH_SLOTS[i]; break end
      end
      if free_stash == nil then return false end
    end
    PlayerResource:SpendGold(pid, cost, DOTA_ModifyGold_PurchaseItem)
    local it = u:AddItemByName(item_key)
    if not safe_valid(it) then
      PlayerResource:ModifyGold(pid, cost, false, 0)
      return false
    end
    it:SetPurchaser(u)
    it:SetPurchaseTime(GameRules:GetGameTime())
    it:SetSellable(true)
    if to_stash and free_stash ~= nil then
      local cur_slot = find_item_slot(u, it)
      if cur_slot >= 0 and cur_slot <= 8 then u:SwapItems(cur_slot, free_stash) end
    end
    if stock_key ~= nil then
      case_stock[stock_key] = cur_stock - 1
      GameRules:SetItemStockCount(cur_stock - 1, team, item_key, -1)
    end
    return true, it
  end

  local _, rpid = ensure_seat(DOTA_TEAM_GOODGUYS, 0)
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
    if rpid >= 0 then
      PlayerResource:SetGold(rpid, 0, true)
      PlayerResource:SetGold(rpid, 0, false)
    end
    for _, st in pairs(modified_stock) do
      GameRules:SetItemStockCount(st.initial, st.team, st.item, -1)
    end
  end

  local home_pos = Vector(-7543, -6172, 384)
  local hero = CreateUnitByName("npc_dota_hero_axe", home_pos, true, PlayerResource:GetPlayer(rpid), PlayerResource:GetPlayer(rpid), DOTA_TEAM_GOODGUYS)
  hero:SetControllableByPlayer(rpid, true)
  hero:SetIdleAcquire(false)
  PlayerResource:SetGold(rpid, 0, true)
  PlayerResource:SetGold(rpid, 5000, false)

  local step = 0
  local bought_branch = nil
  local branch_cost = 0
  local gold_before = 0

  thinker:SetContextThink("cal_10", function()
    tick = tick + 1
    local ok_step, err = pcall(function()
      if step == 0 then
        if tick >= 2 then
          branch_cost = GetItemCost("item_branches")
          gold_before = PlayerResource:GetGold(rpid)
          check("in_home_shop_range", "hero", "at_home_shop", hero:IsInRangeOfShop(0, true), true, hero:IsInRangeOfShop(0, true))
          local ok_buy, it = order_buy(hero, "item_branches", false, nil)
          bought_branch = it
          local g_after_buy = PlayerResource:GetGold(rpid)
          check("home_buy_succeeds", "hero", "buy_ok", ok_buy and g_after_buy == gold_before - branch_cost,
            gold_before - branch_cost, g_after_buy)
          -- Secret shop item must be rejected at Home Shop.
          local ok_sec = order_buy(hero, "item_hyperstone", true, nil)
          check("secret_item_rejected_at_home", "hero", "secret_buy_ok", not ok_sec, false, ok_sec)
          -- Sell within 10s must yield exact 100% refund.
          hero:SellItem(bought_branch)
          step = 1
        end
      elseif step == 1 then
        local g_after_sell = PlayerResource:GetGold(rpid)
        check("sellback_within_10s_full_refund", "hero", "gold_refunded",
          math.abs(g_after_sell - gold_before) <= 2, gold_before, g_after_sell)
        -- Stock-limited purchase respects real Dota engine stock count (set to 1, restore in cleanup).
        local orig_smoke = GameRules:GetItemStockCount(DOTA_TEAM_GOODGUYS, "item_smoke_of_deceit", -1)
        modified_stock["orig_smoke"] = { team = DOTA_TEAM_GOODGUYS, item = "item_smoke_of_deceit", initial = orig_smoke }
        GameRules:SetItemStockCount(1, DOTA_TEAM_GOODGUYS, "item_smoke_of_deceit", -1)
        local ok_s1 = order_buy(hero, "item_smoke_of_deceit", false, 1)
        local ok_s2 = order_buy(hero, "item_smoke_of_deceit", false, 1)
        check("stock_first_buy_succeeds", "hero", "stock_buy_1", ok_s1, true, ok_s1)
        check("stock_exhausted_rejects_second", "hero", "stock_buy_2", not ok_s2, false, ok_s2)
        -- Move hero to flat open arena (away from Home Shop) and buy a home item -> must go to stash (9..14).
        FindClearSpaceForUnit(hero, Vector(5056, -3192, 128), true)
        step = 2
      elseif step == 2 then
        local at_home_mid = hero:IsInRangeOfShop(0, true)
        check("mid_not_in_home_shop", "hero", "at_home_shop_mid", not at_home_mid, false, at_home_mid)
        local ok_mid, it_mid = order_buy(hero, "item_branches", false, nil)
        local mid_slot = safe_valid(it_mid) and find_item_slot(hero, it_mid) or -1
        check("away_from_home_buy_goes_to_stash", "hero", "stash_slot",
          ok_mid and mid_slot >= 9 and mid_slot <= 14, "[9, 14]", mid_slot)
        step = 3
      end
    end)
    if not ok_step then fatal = tostring(err); step = 3 end
    if step < 3 then return 1.0 / 30.0 end
    cleanup()
    thinker:SetContextThink("cal_10", nil, 0)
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
