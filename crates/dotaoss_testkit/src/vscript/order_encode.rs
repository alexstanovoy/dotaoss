//! Dota 7.42a order encoding helpers and numeric shop item ID registry backed by `dotaoss_bridge`.
//!
//! Routes all `DOTA_UNIT_ORDER_*` opcode names, toggle/alt-cast behavior classification, and
//! numeric Valve item ID lookups (`sold_as` / `sold`) through `dotaoss_bridge` — zero duplicated
//! item ID tables or hardcoded order opcode strings.

use core::fmt::Write as _;

use dotaoss_bridge::{
    Code, Press, is_alt_cast_behavior, item_by_key, press_for_behavior, valve_id_from_item_key,
    valve_items::item_key_from_valve_id,
};
use dotaoss_core::{Behavior, ability_def, item_def};

use super::catalog::{dotaoss_to_dota_xy, resolve_ability_key};
use super::ir::{OrderIr, Pos2};

/// Dota 7.42a numeric item ID -> canonical item key (`item_*`), re-exported from `dotaoss_bridge`.
pub use dotaoss_bridge::valve_items::VALVE_ITEM_KEYS;

/// Shop metadata for an item key used when lowering purchase orders.
///
/// [`item_shop_info`] returns `None` for retired or unbuyable items, so every `Some(ItemShopInfo)`
/// represents a shop-purchasable item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemShopInfo {
    /// Numeric Valve item definition ID (`AbilityIndex` for purchase orders).
    pub valve_id: u32,
    /// True when purchasing requires physical proximity to a Secret Shop.
    pub secret_shop: bool,
    /// Initial team stock count when the item is stock-limited.
    pub initial_stock: Option<u8>,
}

/// Maps a canonical item key (`"item_..."`) to its Dota 7.42a numeric item ID.
#[must_use]
pub fn sold_as(item_key: &str) -> Option<u32> {
    valve_id_from_item_key(item_key)
}

/// Maps a Dota 7.42a numeric item ID back to its canonical item key (`"item_..."`).
#[must_use]
pub fn sold(valve_id: u32) -> Option<&'static str> {
    item_key_from_valve_id(valve_id)
}

/// Returns shop metadata for `item_key` when it is catalogued, purchasable, and has a Valve ID.
#[must_use]
pub fn item_shop_info(item_key: &str) -> Option<ItemShopInfo> {
    let valve_id = sold_as(item_key)?;
    let def = item_by_key(item_key).and_then(item_def)?;
    if def.retired || def.unbuyable {
        return None;
    }
    Some(ItemShopInfo {
        valve_id,
        secret_shop: def.secret_shop,
        initial_stock: def.stock.map(|s| s.initial),
    })
}

/// Returns `true` when `item_key` requires `DOTA_UNIT_ORDER_CAST_TOGGLE` in Dota 7.42a.
///
/// Only items whose Dota ability behavior includes `Behavior::TOGGLE` (`item_armlet`,
/// `item_berserkers_sabatons`, `item_radiance`, `item_rapier`) use `CAST_TOGGLE`.
/// Mode-switching `NO_TARGET` items (`item_power_treads`, `item_stonefeather_satchel`)
/// require `DOTA_UNIT_ORDER_CAST_NO_TARGET` instead.
#[must_use]
pub fn is_toggle_item(item_key: &str) -> bool {
    item_by_key(item_key)
        .and_then(item_def)
        .is_some_and(|def| press_for_behavior(def.behavior) == Press::Toggle)
}

/// Returns `true` when `ability_key` is a classic autocast ability (`Behavior::AUTOCAST`),
/// requiring `DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO`.
#[must_use]
pub fn is_autocast(ability_key: &str) -> bool {
    resolve_ability_key(ability_key)
        .and_then(ability_def)
        .is_some_and(|def| def.behavior.has(Behavior::AUTOCAST))
}

/// Returns `true` when `ability_key` uses alt-cast (`Behavior::ALT_CASTABLE` without
/// `Behavior::AUTOCAST`), requiring `DOTA_UNIT_ORDER_CAST_TOGGLE_ALT`.
#[must_use]
pub fn is_alt_castable(ability_key: &str) -> bool {
    resolve_ability_key(ability_key)
        .and_then(ability_def)
        .is_some_and(|def| is_alt_cast_behavior(def.behavior))
}

/// Returns the Dota VScript order constant for toggling `ability_key`'s auto/alt-cast state.
///
/// Checks `Behavior::AUTOCAST` first (via [`dotaoss_bridge::is_alt_cast_behavior`]) so autocast
/// orbs that also carry `Behavior::ALT_CASTABLE` in `dotaoss_core` (e.g., `viper_poison_attack`,
/// `slark_saltwater_shiv`) emit `DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO` rather than
/// `DOTA_UNIT_ORDER_CAST_TOGGLE_ALT`.
#[must_use]
pub fn toggle_auto_order_const(ability_key: &str) -> &'static str {
    if is_alt_castable(ability_key) {
        Code::CastToggleAlt.vscript_const()
    } else {
        Code::CastToggleAuto.vscript_const()
    }
}

fn item_no_target_order_const(item_key: &str) -> &'static str {
    if is_toggle_item(item_key) {
        Code::CastToggle.vscript_const()
    } else {
        Code::CastNoTarget.vscript_const()
    }
}

pub(super) fn lua_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(super) fn lua_vec(pos: Pos2) -> String {
    let (dx, dy) = dotaoss_to_dota_xy(pos);
    format!("ground_vec({dx}, {dy})")
}

/// Emits VScript Lua order execution for one [`OrderIr`] inside a step function.
pub(crate) fn emit_order_lua(
    out: &mut String,
    actor: &str,
    order: &OrderIr,
    expect_rejected: Option<bool>,
    comments: bool,
) {
    let a = lua_str(actor);
    if comments {
        writeln!(out, "    -- Order({actor}): {order:?}").expect("write to String");
    }
    writeln!(out, "    do").expect("write to String");
    writeln!(out, "      local u = actors[{a}]").expect("write to String");
    writeln!(
        out,
        r#"      if not safe_valid(u) then error("order actor unavailable") end"#
    )
    .expect("write to String");
    writeln!(out, "      last_order_rejected[{a}] = nil").expect("write to String");
    writeln!(out, "        snap_pre_order_dmg()").expect("write to String");
    writeln!(out, "        local obs = nil").expect("write to String");
    match order {
        OrderIr::MoveTo { pos } => {
            let p = lua_vec(*pos);
            let ord = Code::MoveToPosition.vscript_const();
            writeln!(out, "        obs = order_state(u, \"move\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, Position = {p}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::AttackUnit { target } => {
            let t = lua_str(target);
            let ord = Code::AttackTarget.vscript_const();
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"attack\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, TargetIndex = tgt:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::AttackMove { pos } => {
            let p = lua_vec(*pos);
            let ord = Code::AttackMove.vscript_const();
            writeln!(out, "        obs = order_state(u, \"attack\", nil, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, Position = {p}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::Stop => {
            let ord = Code::Stop.vscript_const();
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::Hold => {
            let ord = Code::HoldPosition.vscript_const();
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::CastNoTarget { ability_key } => {
            let ak = lua_str(ability_key);
            let ord = Code::CastNoTarget.vscript_const();
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0, hploss = hp_loss_taken[{a}] or 0, ev_seq = get_ability_ev_seq(u, {ak}), fin_seq = get_channel_fin_seq(u, {ak}), atk_seq = get_attack_ev_seq(u) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::CastTarget {
            ability_key,
            target,
        } => {
            let ak = lua_str(ability_key);
            let t = lua_str(target);
            let pos_ord = Code::CastPosition.vscript_const();
            let tgt_ord = Code::CastTarget.vscript_const();
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0, hploss = hp_loss_taken[{a}] or 0, ev_seq = get_ability_ev_seq(u, {ak}), fin_seq = get_channel_fin_seq(u, {ak}), atk_seq = get_attack_ev_seq(u) }}"
            ).expect("write to String");
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end"
            )
            .expect("write to String");
            // When alt-cast switches a dual-target ability (e.g. Acorn Shot) to point-only
            // behavior, clicking a unit in Dota 7.42a dispatches CAST_POSITION at that unit.
            writeln!(
                out,
                "        if ab and ab.GetAltCastState and ab:GetAltCastState() and ability_requires_point_only(ab) then ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {pos_ord}, Position = tgt:GetAbsOrigin(), AbilityIndex = ab:entindex(), Queue = false}})"
            )
            .expect("write to String");
            writeln!(
                out,
                "        else ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {tgt_ord}, TargetIndex = tgt:entindex(), AbilityIndex = ab:entindex(), Queue = false}}) end"
            )
            .expect("write to String");
        }
        OrderIr::CastPoint { ability_key, pos } => {
            let ak = lua_str(ability_key);
            let p = lua_vec(*pos);
            let tree_ord = Code::CastTargetTree.vscript_const();
            let pos_ord = Code::CastPosition.vscript_const();
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(
                out,
                "        pre_cast_snap[{a} .. \":\" .. {ak}] = {{ ent = ab and ab:entindex() or nil, cd = ab and ab:GetCooldownTimeRemaining() or 0, mana = safe_alive(u) and u:GetMana() or 0, hploss = hp_loss_taken[{a}] or 0, ev_seq = get_ability_ev_seq(u, {ak}), fin_seq = get_channel_fin_seq(u, {ak}), atk_seq = get_attack_ev_seq(u) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            // An ability that targets trees is cast on the tree at the point, as a player clicks it.
            writeln!(out, "        local tree = find_target_tree(ab, {p})")
                .expect("write to String");
            writeln!(
                out,
                "        if tree then ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {tree_ord}, TargetIndex = tree_target_index(tree), AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
            writeln!(
                out,
                "        else ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {pos_ord}, Position = {p}, AbilityIndex = ab:entindex(), Queue = false}}) end"
            ).expect("write to String");
        }
        OrderIr::CastVector { .. } | OrderIr::CastVectorUnit { .. } => {
            unreachable!("vector-targeted orders are rejected during scenario validation")
        }
        OrderIr::UseItemNoTarget { item_key } => {
            let ik = lua_str(item_key);
            let order_type = item_no_target_order_const(item_key);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0, ev_seq = get_ability_ev_seq(u, {ik}) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {order_type}, AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::UseItemTarget { item_key, target } => {
            let ik = lua_str(item_key);
            let t = lua_str(target);
            let ord = Code::CastTarget.vscript_const();
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0, ev_seq = get_ability_ev_seq(u, {ik}) }}"
            ).expect("write to String");
            writeln!(out, "        local tgt = actors[{t}]").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, TargetIndex = tgt:entindex(), AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::UseItemPoint { item_key, pos } => {
            let ik = lua_str(item_key);
            let p = lua_vec(*pos);
            let tree_ord = Code::CastTargetTree.vscript_const();
            let pos_ord = Code::CastPosition.vscript_const();
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0, ev_seq = get_ability_ev_seq(u, {ik}) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            // Tree-targeted items (Quelling Blade, Battle Fury, Tango, Iron Branch) target trees
            // via CAST_TARGET_TREE when a tree stands at the clicked point.
            writeln!(out, "        local tree = find_target_tree(it, {p})")
                .expect("write to String");
            writeln!(
                out,
                "        if tree then ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {tree_ord}, TargetIndex = tree_target_index(tree), AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
            writeln!(
                out,
                "        else ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {pos_ord}, Position = {p}, AbilityIndex = it:entindex(), Queue = false}}) end"
            ).expect("write to String");
        }
        OrderIr::ToggleAbility { ability_key } => {
            let ak = lua_str(ability_key);
            let ord = Code::CastToggle.vscript_const();
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::ToggleAuto { ability_key } => {
            let ak = lua_str(ability_key);
            let order_const = toggle_auto_order_const(ability_key);
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"cast\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {order_const}, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::ToggleItem { item_key } => {
            let ik = lua_str(item_key);
            let order_type = item_no_target_order_const(item_key);
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        pre_item_snap[{a} .. \":\" .. {ik}] = {{ existed = (it ~= nil), ent = it and it:entindex() or nil, cd = it and it:GetCooldownTimeRemaining() or 0, ch = it and it:GetCurrentCharges() or 0, ev_seq = get_ability_ev_seq(u, {ik}) }}"
            ).expect("write to String");
            writeln!(out, "        obs = order_state(u, \"item\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {order_type}, AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::LearnAbility { ability_key } => {
            let ak = lua_str(ability_key);
            let ord = Code::TrainAbility.vscript_const();
            writeln!(out, "        local ab = u:FindAbilityByName({ak})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"learn\", ab, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, AbilityIndex = ab:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::LearnTalent { talent_key } => {
            let tk = lua_str(talent_key);
            let ord = Code::TrainAbility.vscript_const();
            writeln!(out, "        local t = u:FindAbilityByName({tk})").expect("write to String");
            writeln!(out, "        obs = order_state(u, \"learn\", t, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, AbilityIndex = t:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::BuyItem { item_key } => {
            let ik = lua_str(item_key);
            let info = item_shop_info(item_key);
            let valve_id = info.map_or_else(|| "nil".to_string(), |i| i.valve_id.to_string());
            let purchasable = info.is_some();
            let secret_shop = info.is_some_and(|i| i.secret_shop);
            let init_stock = info
                .and_then(|i| i.initial_stock)
                .map_or_else(|| "nil".to_string(), |s| s.to_string());
            writeln!(out, "        obs = order_state(u, \"buy\", nil, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        obs.buy_ok = order_buy_item(u, {ik}, {valve_id}, {secret_shop}, {init_stock}, {purchasable})"
            )
            .expect("write to String");
        }
        OrderIr::SellItem { item_key } => {
            let ik = lua_str(item_key);
            writeln!(out, "        local it = find_item_any_slot(u, {ik})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"sell\", it, {ik})")
                .expect("write to String");
            writeln!(out, "        obs.sell_ok = order_sell_item(u, it)").expect("write to String");
        }
        OrderIr::DropItem { item_key, pos } => {
            let ik = lua_str(item_key);
            let p = lua_vec(*pos);
            let ord = Code::DropItem.vscript_const();
            writeln!(out, "        local it = find_item_by_name(u, {ik})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"drop\", it, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, AbilityIndex = it:entindex(), Position = {p}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::GiveItem { item_key, target } => {
            let (ik, t) = (lua_str(item_key), lua_str(target));
            let ord = Code::GiveItem.vscript_const();
            writeln!(
                out,
                "        local it, tgt = find_item_by_name(u, {ik}), actors[{t}]"
            )
            .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"drop\", it, {ik})")
                .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(tgt) then error(\"missing order target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, TargetIndex = tgt:entindex(), AbilityIndex = it:entindex(), Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::SwapItems { from_slot, to_slot } => {
            let ord = Code::MoveItem.vscript_const();
            writeln!(out, "        local it = u:GetItemInSlot({from_slot})")
                .expect("write to String");
            writeln!(out, "        obs = order_state(u, \"swap\", it, nil)")
                .expect("write to String");
            writeln!(
                out,
                "        ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, AbilityIndex = it:entindex(), TargetIndex = {to_slot}, Queue = false}})"
            ).expect("write to String");
        }
        OrderIr::PickupRune { rune } => {
            let r = lua_str(rune);
            let ord = Code::PickupRune.vscript_const();
            writeln!(out, "        local rt = actors[{r}]").expect("write to String");
            writeln!(
                out,
                "        obs = order_state(u, \"pickup_rune\", rt, {r})"
            )
            .expect("write to String");
            writeln!(
                out,
                "        if not safe_valid(rt) then error(\"missing rune target\") end; ExecuteOrderFromTable({{UnitIndex = u:entindex(), OrderType = {ord}, TargetIndex = rt:entindex(), Queue = false}})"
            ).expect("write to String");
        }
    }
    // Dota answers an order on the unit's next think.
    let exp_lua = match expect_rejected {
        Some(true) => "true",
        Some(false) => "false",
        None => "nil",
    };
    writeln!(
        out,
        "        if obs ~= nil then pending_order_checks[#pending_order_checks + 1] = {{ actor = {a}, unit = u, obs = obs, due = current_tick + 1, expect_rejected = {exp_lua} }} end"
    ).expect("write to String");
    writeln!(out, "    end").expect("write to String");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valve_item_table_is_sorted_unique_and_bidirectional() {
        for pair in VALVE_ITEM_KEYS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "VALVE_ITEM_KEYS must be strictly sorted by id: {:?} vs {:?}",
                pair[0],
                pair[1]
            );
        }
        assert_eq!(VALVE_ITEM_KEYS.len(), 366);
        assert_eq!(sold_as("item_branches"), Some(16));
        assert_eq!(sold(16), Some("item_branches"));
        assert_eq!(sold_as("item_quelling_blade"), Some(11));
        assert_eq!(sold_as("item_hyperstone"), Some(55));
        assert_eq!(sold_as("item_not_a_real_item"), None);
    }

    #[test]
    fn item_shop_info_rejects_unpurchasable_neutral_items_and_reports_flags() {
        // Neutral / unpurchasable items must never be treated as purchasable.
        for key in [
            "item_ceremonial_robe",
            "item_pogo_stick",
            "item_mind_breaker",
            "item_aegis",
        ] {
            assert!(
                sold_as(key).is_some(),
                "{key} should exist in VALVE_ITEM_KEYS"
            );
            assert!(
                item_shop_info(key).is_none(),
                "{key} has purchasable == false and must not return ItemShopInfo"
            );
        }

        let branches = item_shop_info("item_branches").expect("branches purchasable");
        assert!(!branches.secret_shop);
        assert_eq!(branches.valve_id, 16);

        let roh = item_shop_info("item_ring_of_health").expect("ring of health purchasable");
        assert!(roh.secret_shop);

        let ward = item_shop_info("item_ward_observer").expect("observer ward purchasable");
        assert!(ward.initial_stock.is_some());
    }

    #[test]
    fn toggle_and_alt_cast_classification_matches_dota() {
        assert!(is_toggle_item("item_armlet"));
        assert!(is_toggle_item("item_berserkers_sabatons"));
        assert!(is_toggle_item("item_radiance"));
        assert!(is_toggle_item("item_rapier"));
        assert!(!is_toggle_item("item_power_treads"));
        assert!(!is_toggle_item("item_stonefeather_satchel"));

        assert!(is_alt_castable("doom_bringer_devour"));
        assert_eq!(
            toggle_auto_order_const("doom_bringer_devour"),
            "DOTA_UNIT_ORDER_CAST_TOGGLE_ALT"
        );
        assert!(is_alt_castable("hoodwink_acorn_shot"));
        assert_eq!(
            toggle_auto_order_const("hoodwink_acorn_shot"),
            "DOTA_UNIT_ORDER_CAST_TOGGLE_ALT"
        );
        // Classic autocast orbs (including those with both AUTOCAST and ALT_CASTABLE in core)
        // must always use TOGGLE_AUTO in Dota 7.42a.
        for orb in [
            "drow_ranger_frost_arrows",
            "viper_poison_attack",
            "slark_saltwater_shiv",
        ] {
            assert!(is_autocast(orb), "{orb} must be classified as autocast");
            assert!(
                !is_alt_castable(orb),
                "{orb} must not be routed to TOGGLE_ALT"
            );
            assert_eq!(
                toggle_auto_order_const(orb),
                "DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO",
                "{orb} must emit DOTA_UNIT_ORDER_CAST_TOGGLE_AUTO"
            );
        }
    }
}
