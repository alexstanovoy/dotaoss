//! An explicit baseline equipment policy; purchase rules remain in the shared binding.

use super::hero_context;
use super::{Seat, Budget};
use bota_proto::{EntityId, ItemId, ItemSlot, ItemView, Order, UnitKind};
use crate::memory::Snapshot;

const GOALS: &[(&str, u16)] = &[
    ("item_branches", 2),
    ("item_wraith_band", 1),
    ("item_bottle", 1),
    ("item_boots", 1),
    ("item_magic_wand", 1),
    ("item_power_treads", 1),
    ("item_dragon_lance", 1),
];
const WORKSHOP_GOALS: &[(&str, u16)] = &[
    ("item_branches", 2),
    ("item_boots", 1),
    ("item_power_treads", 1),
    ("item_lesser_crit", 1),
    ("item_desolator", 1),
    ("item_yasha", 1),
    ("item_blade_mail", 1),
];
const RECIPE_WORK: usize = 1024;

pub fn purchase<B: Budget>(meter: &mut B, state: &Seat<'_>) -> Result<Option<(EntityId, ItemId)>, B::Error> {
        let workshop = super::workshop_full_map(state);
        let Some((snapshot, own)) = hero_context(state, workshop) else {
            return Ok(None);
        };
        if state
            .orders
            .iter()
            .any(|order| matches!(order.order, Order::Buy { .. }))
            || state
                .player(own.id)
                .and_then(|player| player.gold)
                .is_none_or(|gold| gold <= 0)
        {
            return Ok(None);
        }
        meter.charge(if workshop {
            64 + snapshot.units.len() as u64 * 2
        } else {
            64 + snapshot.units.len() as u64 * 18
        })?;
        let goals = if workshop { WORKSHOP_GOALS } else { GOALS };
        let Some(item) = goal(meter, state, snapshot, own.id, goals)? else {
            return Ok(None);
        };
    Ok(Some((own.id,item)))
}

fn goal<B: Budget>(
    meter: &mut B,
    state: &Seat<'_>,
    snapshot: &Snapshot,
    unit: bota_proto::EntityId,
    goals: &[(&str, u16)],
) -> Result<Option<ItemId>, B::Error> {
    let Some(current) = state.current_slot else {
        return Ok(None);
    };
    let mut held = Vec::with_capacity(24);
    for slot in 0..16 {
        if let Some(item) = state.item(unit, ItemSlot(slot))
            && item.owner == current
        {
            held.push(item);
        }
    }
    if let Some(courier) = snapshot.units.iter().find(|known| {
        known.unit.kind == UnitKind::Courier
            && known.unit.team == state.team
            && known.unit.owner == Some(current)
    }) {
        held.extend(
            courier
                .unit
                .items
                .iter()
                .take(bota_proto::limits::COURIER_ITEM_SLOTS)
                .flatten()
                .filter(|item| item.owner == current)
                .copied(),
        );
    }
    let mut work = RECIPE_WORK;
    for &(key, needed) in goals {
        let Some(id) = bota_core::item_by_key(key) else {
            continue;
        };
        if snapshot.catalogue.sold(id).is_none() {
            continue;
        }
        let mut count = 0;
        for item in &held {
            let Some(projected) = components(meter, *item, id, &mut work)? else {
                return Ok(None);
            };
            count += projected;
        }
        if count < needed {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

pub fn components<B: Budget>(
    meter: &mut B,
    held: ItemView,
    wanted: ItemId,
    work: &mut usize,
) -> Result<Option<u16>, B::Error> {
    let mut pending = vec![(held.id, held.mode, 0u8)];
    let mut count = 0u16;
    while let Some((id, mode, depth)) = pending.pop() {
        if *work == 0 || depth > 16 {
            return Ok(None);
        }
        *work -= 1;
        meter.charge(1)?;
        if id == wanted {
            count = count.saturating_add(1);
            continue;
        }
        let Some(definition) = bota_core::item_def(id) else {
            continue;
        };
        let recipe = definition
            .recipes()
            .find(|recipe| !recipe.by_charges && recipe.mode == mode)
            .or_else(|| definition.recipes().find(|recipe| !recipe.by_charges));
        if let Some(recipe) = recipe {
            if pending.len() + recipe.parts.len() > RECIPE_WORK {
                return Ok(None);
            }
            pending.extend(recipe.parts.iter().map(|part| (*part, None, depth + 1)));
        }
    }
    Ok(Some(count))
}
