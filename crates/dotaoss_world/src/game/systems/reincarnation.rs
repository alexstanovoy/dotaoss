//! Passive reincarnation and item-expiry recovery, selected by catalogue rules.
use crate::game::{Entity, Modifier, World};
use dotaoss_core::{ModifierKind, item_def, rules};
use dotaoss_proto::{ItemId, Vec2};

impl World {
    /// The reincarnating item (Aegis) that would bring `unit` back now: its seat, place, slot
    /// and the wait before it stands.
    pub(crate) fn reincarnation_item(&self, unit: Entity) -> Option<(usize, Vec2, usize, u32)> {
        let seat = self.seat_of(unit)?;
        if self.wears_illusion(unit) {
            return None;
        }
        let at = self.pos(unit)?;
        let (slot, delay) = self.inventory.get(unit).and_then(|bag| {
            bag.slots
                .iter()
                .take(rules::INVENTORY_SLOTS)
                .enumerate()
                .find_map(|(slot, stack)| {
                    let stack = stack.as_ref()?;
                    Some((slot, item_def(stack.id)?.reincarnation?))
                })
        })?;
        Some((seat, at, slot, delay))
    }

    pub(crate) fn begin_reincarnation(&mut self, unit: Entity) -> bool {
        if self.try_wk_reincarnation(unit) {
            return true;
        }
        let Some((seat, at, slot, delay)) = self.reincarnation_item(unit) else {
            return false;
        };
        let item = self.inventory.get_mut(unit).expect("bag").slots[slot]
            .take()
            .expect("reincarnation item")
            .id;
        let seen = self.who_sees_actor_action(unit);
        self.tell_item_used(unit, item, dotaoss_proto::Target::Pos(at), seen);
        self.teardown_unit_combat_state(unit, crate::game::TeardownReason::Reincarnation);
        self.carry_fights_on(unit);
        self.seats[seat].reincarnating_at = Some(at);
        self.lay_hero_down(seat, delay);
        true
    }

    pub(crate) fn recover_expired_item(&mut self, unit: Entity, item: ItemId) {
        let Some(recovery) = item_def(item).and_then(|def| def.expiry_recovery) else {
            return;
        };
        if !self.alive(unit) || self.wears_illusion(unit) {
            return;
        }
        self.put_modifier(
            unit,
            Modifier::new(
                ModifierKind::Recovery {
                    health_pct: recovery.health_pct,
                    mana_pct: recovery.mana_pct,
                },
                Some(unit),
                Some(dotaoss_proto::Inflictor::Item(item)),
                Some(recovery.ticks),
            ),
        );
    }

    pub(crate) fn refresh_cooldowns(&mut self, unit: Entity, items: bool) -> bool {
        self.refresh_allowed_cooldowns(unit, items, |_| true)
    }

    /// Resets the cooldowns `allowed` names, and the items' unless `items` is false. Ceaseless
    /// Dirge is never refreshed, whatever the caller allows.
    pub(super) fn refresh_allowed_cooldowns(
        &mut self,
        unit: Entity,
        items: bool,
        allowed: impl Fn(dotaoss_proto::AbilityId) -> bool,
    ) -> bool {
        let allowed = |id: dotaoss_proto::AbilityId| {
            id != dotaoss_proto::AbilityId::CEASELESS_DIRGE && allowed(id)
        };
        if let Some(book) = self.abilities.get_mut(unit) {
            for state in &mut book.slots {
                if allowed(state.id) {
                    state.cooldown = 0;
                }
            }
        }
        self.refresh_matching_ability_charges(unit, allowed);
        if items {
            let keeps_wait = |id: dotaoss_proto::ItemId| {
                item_def(id)
                    .is_some_and(|def| matches!(def.effect, dotaoss_core::UseSpec::Refresh { .. }))
            };
            if let Some(bag) = self.inventory.get_mut(unit) {
                for stack in bag.every_stack_mut() {
                    if !keeps_wait(stack.id) {
                        stack.cooldown = 0;
                    }
                }
            }
            if let Some(seat) = self.seat_of(unit) {
                self.seats[seat]
                    .item_clocks
                    .retain(|&(id, _)| keeps_wait(id));
            } else if let Some(clocks) = self.body_item_clocks.get_mut(unit) {
                clocks.0.retain(|&(id, _)| keeps_wait(id));
                if clocks.0.is_empty() {
                    self.body_item_clocks.remove(unit);
                }
            }
        }
        true
    }
}

impl World {
    /// All temporary vision, with its own ground/flying rule: portal landing or reincarnation.
    pub(crate) fn temporary_sights(
        &self,
    ) -> impl Iterator<Item = (dotaoss_proto::Team, dotaoss_proto::Vec2, i32, bool)> + '_ {
        let mut night = None;
        self.teleport_sights()
            .map(|(team, at, radius)| (team, at, radius, true))
            .chain(self.seats.iter().filter_map(move |seat| {
                let at = seat.reincarnating_at?;
                let night = *night.get_or_insert_with(|| self.time_of_day().night);
                Some((seat.team, at, if night { 800 } else { 1800 }, false))
            }))
            .chain(self.spectral_path_sights())
            .chain(self.owned_zone_sights())
    }
}
