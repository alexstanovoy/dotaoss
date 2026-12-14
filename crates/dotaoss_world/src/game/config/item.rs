//! Item stack projections for orders and views.

use dotaoss_core::item_def;
use dotaoss_proto::{DispenserView, ItemId, ItemView, StoredRune};

use crate::game::{Inventory, ItemStack};

/// What a bag looks like on the wire, an empty slot keeping its place; the
/// town portal slot is [`item_view`]'s alone.
///
/// Mana costs carry the holder's mana cost rate; `mana_rate_bp` is
/// [`dotaoss_core::rules::NOMINAL_BP`] for a bag with no body behind it. `clocks` are the
/// waits its seat owes on kinds of item, which a stack shows as its own; `now`
/// is the tick a window to take a build apart is counted from.
pub fn item_views(
    bag: &Inventory,
    mana_rate_bp: i32,
    clocks: &[(ItemId, u32)],
    now: u32,
) -> Vec<Option<ItemView>> {
    let mut views = Vec::new();
    refill_items(&mut views, bag, mana_rate_bp, clocks, now);
    views
}

pub(crate) fn refill_items(
    views: &mut Vec<Option<ItemView>>,
    bag: &Inventory,
    mana_rate_bp: i32,
    clocks: &[(ItemId, u32)],
    now: u32,
) {
    views.clear();
    views.extend(
        bag.slots
            .iter()
            .map(|slot| slot.map(|stack| item_view(&stack, mana_rate_bp, clocks, now))),
    );
}

/// What one stack looks like on the wire, on the terms of [`item_views`].
pub fn item_view(
    stack: &ItemStack,
    mana_rate_bp: i32,
    clocks: &[(ItemId, u32)],
    now: u32,
) -> ItemView {
    let def = item_def(stack.id);
    let waits_as = def.and_then(|def| def.wait_key).unwrap_or(stack.id);
    let owed = clocks
        .iter()
        .filter(|(item, _)| *item == waits_as)
        .map(|(_, left)| *left)
        .max()
        .unwrap_or(0);
    ItemView {
        expires_in: (stack.life > 0).then_some(stack.life),
        level: stack.level,
        id: stack.id,
        charges: def
            .filter(|def| def.tracks_charges())
            .map(|_| stack.active_charges()),
        cooldown_left: stack.cooldown.max(owed),
        mute_left: stack.mute_left(),
        mode: stack.mode,
        mana_cost: def.map_or(0, |def| {
            crate::game::cost_after(def.mana_cost, mana_rate_bp)
        }),
        range: def.map_or(0, |def| def.cast_range),
        aim: def.and_then(|def| def.aim),
        owner: stack.owner,
        selling: Some(stack.for_sale),
        dispenser: (stack.id == ItemId::WARD_DISPENSER).then_some(DispenserView {
            observers: stack.charges,
            sentries: stack.sentries,
            sentry_active: stack.sentry_active,
        }),
        locked: Some(stack.locked),
        disassembly: dotaoss_core::disassembly(
            stack.id,
            stack.disassemble_until.saturating_sub(now),
        ),
        rune: stack.rune.map(|rune| StoredRune {
            kind: rune.kind,
            ticks_left: Some(rune.ticks_left),
        }),
        alternate_action: def.and_then(|def| dotaoss_core::item_alternate_action(def, def.aim)),
        // A world prices a sale: the stack alone does not know whether it is still fresh.
        sell_price: None,
    }
}
