//! Item stack projections for orders and views.

use dotaoss_core::{UseSpec, item_def};
use dotaoss_proto::{CooldownView, DispenserView, ItemId, ItemView, OwnItemView, Ticks};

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

pub fn refill_items(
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

/// Toggle state of an item stack on the wire: `Some(bool)` for toggleable items, `None` otherwise.
#[inline]
pub fn item_toggle_state(stack: &ItemStack) -> Option<bool> {
    match item_def(stack.id).map(|def| def.effect) {
        Some(UseSpec::Toggle | UseSpec::UnholyToggle) => Some(stack.active),
        Some(UseSpec::RapierToggle) => Some(stack.level >= 2),
        _ => None,
    }
}

/// What one stack looks like on the wire, on the terms of [`item_views`].
pub fn item_view(
    stack: &ItemStack,
    mana_rate_bp: i32,
    clocks: &[(ItemId, u32)],
    now: u32,
) -> ItemView {
    item_view_with_range(stack, mana_rate_bp, clocks, now, None)
}

/// Like [`item_view`], reporting `range` when the holder's effective reach is known (own side).
pub fn item_view_with_range(
    stack: &ItemStack,
    mana_rate_bp: i32,
    clocks: &[(ItemId, u32)],
    now: u32,
    range: Option<i32>,
) -> ItemView {
    let def = item_def(stack.id);
    let waits_as = def.and_then(|def| def.wait_key).unwrap_or(stack.id);
    let owed = clocks
        .iter()
        .filter(|(item, _)| *item == waits_as)
        .map(|(_, left)| *left)
        .max()
        .unwrap_or(0);
    let cd_left = stack.cooldown.max(owed);
    let cooldown = (cd_left > 0).then(|| CooldownView {
        left: Ticks::new(cd_left),
        total: Ticks::new(def.map_or(cd_left, |def| def.cooldown.max(cd_left))),
    });
    ItemView {
        expires_in: (stack.life > 0).then_some(Ticks::new(stack.life)),
        level: stack.level,
        id: stack.id,
        charges: def
            .filter(|def| def.tracks_charges())
            .map(|_| stack.active_charges()),
        mode: stack.mode,
        aim: def.and_then(|def| def.aim),
        owner: stack.owner,
        dispenser: (stack.id == ItemId::WARD_DISPENSER).then_some(DispenserView {
            observers: stack.charges,
            sentries: stack.sentries,
            sentry_active: stack.sentry_active,
        }),
        rune: stack.rune.map(|rune| rune.kind),
        on: item_toggle_state(stack),
        own: Some(OwnItemView {
            cooldown,
            mute_left: Ticks::new(stack.mute),
            mana_cost: def.map_or(0, |def| {
                crate::game::cost_after(def.mana_cost, mana_rate_bp)
            }),
            range: Some(range.unwrap_or_else(|| def.map_or(0, |def| def.cast_range))),
            recharge_left: Ticks::new(u32::from(stack.recharge_left)),
            selling: stack.for_sale,
            locked: stack.locked,
            disassembly: dotaoss_core::disassembly(
                stack.id,
                stack.disassemble_until.saturating_sub(now),
            ),
            // A world prices a sale: the stack alone does not know whether it is still fresh.
            sell_price: None,
            rune_left: stack.rune.map(|rune| Ticks::new(rune.ticks_left)),
        }),
    }
}
