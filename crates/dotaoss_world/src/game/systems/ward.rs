//! Wards: standing them, and taking them away when their time is up.

use dotaoss_core::{ModifierKind, UnitDef, UseSpec, item_def, rules};
use dotaoss_proto::{Inflictor, ItemId, Target, Team, UnitKind, Vec2};

use crate::game::{Drift, Entity, ItemStack, World};

/// Patch 7.40: allied ward double-click protection radius (units) and window (1.0s).
const WARD_DOUBLE_CLICK_RADIUS: i32 = 300;
const WARD_DOUBLE_CLICK_TICKS: u32 = rules::TICKS_PER_SECOND;

impl World {
    /// Runs down what stands for a time, and takes away whatever has run out.
    pub fn tick_expiries(&mut self) {
        let lapsed = std::mem::take(&mut self.lapsed_lives);
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            if lapsed.contains(&entity) {
                if self.is_tempest_double(entity) {
                    let fallen =
                        self.fallen_body(entity, entity, None, crate::game::DeathCause::Expired);
                    self.bury_expired(fallen);
                    continue;
                }
                self.on_warlock_imp_lapsed(entity);
                self.on_radigull_egg_lapsed(entity);
                self.despawn(entity);
                continue;
            }
            let Some(left) = self.expiry.get_mut(entity) else {
                continue;
            };
            left.ticks_left = left.ticks_left.saturating_sub(1);
            if left.ticks_left > 0 {
                continue;
            }
            self.expiry.remove(entity);
            self.despawn(entity);
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Stands a ward at the spot an item was aimed at.
    ///
    /// The spot has to be clear walkable ground within `range` of the user.
    /// The ward has no hull: it takes no room.
    pub fn stand_ward(
        &mut self,
        user: Entity,
        target: Target,
        (item, def): (ItemId, &'static UnitDef),
        ticks: u32,
        range: i32,
    ) -> bool {
        let Target::Pos(pos) = target else {
            return false;
        };
        let (Some(side), Some(from)) = (self.team.get(user).copied(), self.pos(user)) else {
            return false;
        };
        if !from.within(pos, rules::units(range))
            || !self.clearance.stands_clear(pos)
            || !dotaoss_core::ward_placement_allowed(self.map, pos)
            || (matches!(item, ItemId::OBSERVER_WARD | ItemId::SENTRY_WARD)
                && self.has_recent_allied_ward(side, pos, def.kind, item))
        {
            return false;
        }
        let by = (Some(user), Some(Inflictor::Item(item)));
        self.spawn_ward(def, (side, pos), ticks, by);
        if item == ItemId::SENTRY_WARD {
            self.add_ground_fow_viewer(
                side,
                pos,
                rules::SENTRY_PLACEMENT_VISION_RADIUS,
                rules::SENTRY_PLACEMENT_VISION_TICKS,
            );
        }
        if item_def(item).is_some_and(|def| def.public_placement) {
            self.events.push(crate::game::Event::Fact {
                kind: dotaoss_proto::EventKind::ItemPlaced {
                    item,
                    team: side,
                    at: pos,
                },
                visible_to: crate::game::EventVisibility::Everyone,
                gold_hidden_from: None,
                source_told_to: crate::game::EventVisibility::Everyone,
            });
        }
        self.settle();
        true
    }

    fn has_recent_allied_ward(&self, side: Team, pos: Vec2, kind: UnitKind, item: ItemId) -> bool {
        let radius = rules::units(WARD_DOUBLE_CLICK_RADIUS);
        self.kind.iter().any(|(ward, &ward_kind)| {
            ward_kind == kind
                && self.alive(ward)
                && self.team.get(ward).copied() == Some(side)
                && self.pos(ward).is_some_and(|wpos| wpos.within(pos, radius))
                && self.modifiers.get(ward).is_some_and(|mods| {
                    mods.active().any(|held| {
                        held.kind == ModifierKind::TimedLife
                            && held.inflictor == Some(Inflictor::Item(item))
                            && held
                                .ticks_total
                                .zip(held.ticks_left)
                                .is_some_and(|(total, left)| {
                                    total.saturating_sub(left) < WARD_DOUBLE_CLICK_TICKS
                                })
                    })
                })
        })
    }

    /// Plants the kind of ward a Ward Dispenser in a slot is switched to, by
    /// the entry of that ward, and takes one out of the dispenser.
    pub fn dispense_ward(&mut self, user: Entity, slot: usize, target: Target) -> bool {
        let Some(stack) = self
            .held_in_bag(user, slot)
            .filter(|stack| stack.active_charges() > 0)
        else {
            return false;
        };
        let ward = stack.active_ward();
        let Some((UseSpec::Ward { units, ticks }, range)) =
            item_def(ward).map(|def| (def.effect, def.cast_range))
        else {
            return false;
        };
        let holder = self.item_charge_holder(user, slot);
        let spent = self.spend_dispensed(holder, slot);
        let Some(whole) = self.heed(spent) else {
            return false;
        };
        let stands = self.stand_ward(user, target, (ward, units[0].unit()), ticks, range);
        if !stands && let Some(held) = self.dispenser_slot(holder, slot) {
            *held = Some(whole);
        }
        if stands {
            self.sync_mirrored_inventories();
        }
        stands
    }

    fn dispenser_slot(&mut self, holder: Entity, slot: usize) -> Option<&mut Option<ItemStack>> {
        self.inventory.get_mut(holder)?.slot_mut(slot)
    }

    /// Takes the ward it plants next out of the Ward Dispenser in a slot, and answers what the
    /// slot held before.
    fn spend_dispensed(&mut self, holder: Entity, slot: usize) -> Result<ItemStack, Drift> {
        let held = self
            .dispenser_slot(holder, slot)
            .and_then(Option::as_mut)
            .ok_or(Drift::new("the Ward Dispenser to plant from left its slot"))?;
        let whole = *held;
        held.spend_ward().map(|()| whole)
    }

    /// Switches the kind of ward the Ward Dispenser in a slot plants next.
    pub fn switch_ward(&mut self, user: Entity, slot: usize) {
        if !self
            .action_control(user)
            .allows(dotaoss_core::control::Act::Item)
        {
            return;
        }
        let holder = self.item_charge_holder(user, slot);
        if let Some(held) = self
            .inventory
            .get_mut(holder)
            .and_then(|bag| bag.slot_mut(slot))
            .and_then(Option::as_mut)
            .filter(|held| held.id == ItemId::WARD_DISPENSER)
        {
            held.switch_ward();
        }
        self.sync_mirrored_inventories();
    }
}
