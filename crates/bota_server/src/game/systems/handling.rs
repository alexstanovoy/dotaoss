//! Item errands: walking an item out of a bag, into another, or off the
//! ground.

use bota_core::rules;
use bota_proto::{EntityId, EventKind, Fixed, Target, Team, Vec2};

use crate::game::{
    AreaQuery, BAG_SLOTS, Entity, Event, EventVisibility, Handling, ItemStack, Loot, Pierce,
    UnitOrder, Visibility, World, wire_id,
};

impl World {
    /// Illusion bags are copies for stats and display, never physical inventories.
    pub(crate) fn copied_inventory(&self, unit: Entity) -> bool {
        !self.owns_physical_items(unit) || self.illusion.contains(unit) || self.wears_illusion(unit)
    }
    pub(crate) fn physical_inventory(&self, unit: Entity) -> bool {
        self.inventory.contains(unit) && !self.copied_inventory(unit)
    }
    /// Whether using what `unit` holds in `slot` spends a real item: one of its own physical bag,
    /// or of the main hero a mirrored clone draws its charges from. A copy spends only itself.
    pub(crate) fn spends_physical_item(&self, unit: Entity, slot: usize) -> bool {
        self.physical_inventory(self.item_charge_holder(unit, slot))
    }
    pub(crate) fn may_receive_item(&self, unit: Entity, item: bota_proto::ItemId) -> bool {
        bota_core::may_receive_item(
            self.physical_inventory(unit),
            self.has_hero_inventory(unit),
            item,
        )
    }

    /// Whether `unit` may receive a specific stack via handoff (`Order::Put`), including an
    /// owner's undropped Divine Rapier transferred to its own courier (`COUR-18`).
    pub(crate) fn may_receive_stack(&self, unit: Entity, stack: &ItemStack) -> bool {
        self.may_receive_item(unit, stack.id)
            || (stack.id == bota_proto::ItemId::RAPIER
                && stack.owner != bota_proto::SlotId(u8::MAX)
                && self.physical_inventory(unit)
                && self
                    .seat_of_courier(unit)
                    .is_some_and(|idx| self.seats[idx].slot == stack.owner))
    }

    pub(crate) fn has_hero_inventory(&self, unit: Entity) -> bool {
        self.is_non_illusion_hero(unit)
            || self.inventory_role.get(unit) == Some(&crate::game::InventoryRole::BearWealth)
    }

    pub(crate) fn stash_ejection_seat(
        &self,
        slot: bota_proto::SlotId,
        named: Option<EntityId>,
        at: usize,
    ) -> Result<usize, bota_proto::RejectReason> {
        use bota_proto::RejectReason;

        let seat = self
            .seats
            .iter()
            .position(|seat| seat.slot == slot)
            .ok_or(RejectReason::HeroDead)?;
        if named.is_some_and(|named| self.seats[seat].unit.map(wire_id) != Some(named)) {
            return Err(RejectReason::NotYourUnit);
        }
        if !bota_core::in_stash(at) {
            return Err(RejectReason::NotInBag);
        }
        Ok(seat)
    }

    pub(crate) fn stashed_item_for_ejection(
        &self,
        slot: bota_proto::SlotId,
        named: Option<EntityId>,
        at: usize,
    ) -> Result<usize, bota_proto::RejectReason> {
        let seat = self.stash_ejection_seat(slot, named, at)?;
        let held = self.seats[seat]
            .stash
            .slot(at - BAG_SLOTS)
            .copied()
            .flatten();
        bota_core::stash_ejection_refusal(at, held.map(Into::into))?;
        Ok(seat)
    }

    pub(crate) fn eject_from_stash(
        &mut self,
        slot: bota_proto::SlotId,
        named: Option<EntityId>,
        at: usize,
    ) {
        let Ok(seat) = self.stashed_item_for_ejection(slot, named, at) else {
            return;
        };
        let home = bota_core::fountain_landing_aim(self.map, self.seats[seat].team);
        let hero = self.seats[seat].unit;
        let landing = hero
            .and_then(|unit| self.open_landing_for(unit, home))
            .unwrap_or(home);
        let stack = self.seats[seat].stash.slots[at - BAG_SLOTS]
            .take()
            .expect("the checked stack still occupies its stash slot");
        if let Some(hero) = hero {
            self.lay_loot_from(hero, stack, landing);
        } else {
            self.lay_loot(stack, landing);
        }
    }

    /// Starts walking an item out of one of a unit's bag slots.
    ///
    /// Aimed at a point the item will be laid there; aimed at nothing, at the
    /// unit's own feet; aimed at an allied unit with a bag, handed into it.
    /// The walking and the doing live with [`World::tick_handling`].
    pub fn put_item(&mut self, unit: Entity, slot: usize, target: Target) -> bool {
        if slot >= BAG_SLOTS || !self.may_put_item(unit, slot) {
            return false;
        }
        let errand = match target {
            Target::None => {
                let Some(pos) = self.pos(unit) else {
                    return false;
                };
                Handling::PutAt { slot, pos }
            }
            Target::Pos(pos) => Handling::PutAt { slot, pos },
            Target::Vector { .. } | Target::VectorUnit { .. } => return false,
            Target::Unit(target) => {
                let Some(to) = self.of_wire(target) else {
                    return false;
                };
                if to == unit
                    || self.team.get(to) != self.team.get(unit)
                    || self
                        .held_in_bag(unit, slot)
                        .is_none_or(|s| !self.may_receive_stack(to, &s))
                {
                    return false;
                }
                Handling::PutTo { slot, to }
            }
        };
        self.handling.insert(unit, errand);
        true
    }

    fn may_put_item(&self, unit: Entity, slot: usize) -> bool {
        self.physical_inventory(unit)
            && bota_core::put_item_refusal(
                slot,
                false,
                self.held_in_bag(unit, slot).map(Into::into),
            )
            .is_ok()
    }

    /// Starts walking a hero over to a rune to destroy it: an attack order
    /// at a rune [LIQ Runes: "Can be destroyed by an attack command"].
    pub fn deny_rune_order(&mut self, unit: Entity, target: EntityId) -> bool {
        let Some(mark) = self.of_wire(target) else {
            return false;
        };
        if self.rune.get(mark).is_none() || !self.is_non_illusion_hero(unit) {
            return false;
        }
        self.handling.insert(unit, Handling::Deny { rune: mark });
        true
    }

    /// Starts walking a unit over to a ground item to take it.
    pub fn take_item(&mut self, unit: Entity, target: EntityId) -> bool {
        let Some(mark) = self.of_wire(target) else {
            return false;
        };
        // A rune is walked to and taken there ([`World::walk_to_rune`]); a
        // ground item goes into a free slot.
        let takes = if self.rune.get(mark).is_some() {
            self.is_non_illusion_hero(unit)
        } else {
            self.loot
                .get(mark)
                .is_some_and(|stack| self.may_receive_item(unit, stack.0.id))
        };
        if !takes {
            return false;
        }
        self.handling.insert(unit, Handling::Take { loot: mark });
        true
    }

    /// Carries every item errand one tick on.
    ///
    /// A unit not yet in reach walks; one in reach does the thing and is left
    /// standing; one that cannot act waits. An errand that comes to nothing (the slot emptied, the target
    /// fallen or full, the item taken by somebody quicker) ends where it is
    /// found, the same way.
    pub fn tick_handling(&mut self) {
        let entities = self.take_entity_snapshot();
        for unit in entities.iter().copied() {
            let Some(errand) = self.handling.get(unit).copied() else {
                continue;
            };
            if !self.alive(unit) {
                self.handling.remove(unit);
                continue;
            }
            // A unit that cannot act (stunned, carried, feared, hexed) does nothing of its errand,
            // in reach or not, like every other order; the errand waits for it.
            if self.held(unit) || self.feared(unit) || self.hexed(unit) {
                continue;
            }
            let done = match errand {
                Handling::PutAt { slot, pos } => self.lay_at(unit, slot, pos),
                Handling::PutTo { slot, to } => self.hand_to(unit, slot, to),
                Handling::Take { loot } => self.take_from_ground(unit, loot),
                Handling::Deny { rune } => self.deny_rune(unit, rune),
            };
            if done {
                self.handling.remove(unit);
                self.set_order(unit, UnitOrder::Stand);
            }
        }
        self.recycle_entity_snapshot(entities);
        self.auto_pickup();
        self.sync_mirrored_inventories();
    }

    fn auto_pickup(&mut self) {
        let ground_items: Vec<_> = self
            .loot
            .iter()
            .filter_map(|(loot, &Loot(stack, _))| {
                let radius = bota_core::item_def(stack.id)?.auto_pickup_radius;
                (radius > 0).then_some((loot, stack, self.pos(loot)?, rules::units(radius)))
            })
            .collect();
        for (loot, stack, at, reach) in ground_items {
            let query = AreaQuery::both(Team::Neutral, at, reach, Pierce::Bkb).nearest();
            for unit in self.area_targets(query) {
                if self.is_real_hero(unit)
                    && self.may_receive_item(unit, stack.id)
                    && self.pos(unit).is_some_and(|pos| pos.within(at, reach))
                    && self.pick_up_stack(unit, loot, stack)
                {
                    break;
                }
            }
        }
    }

    /// Walks a unit within reach of a spot and lays the stack there.
    fn lay_at(&mut self, unit: Entity, slot: usize, pos: Vec2) -> bool {
        if !self.may_put_item(unit, slot) {
            return true;
        }
        if self.pos(unit).is_none() {
            return true;
        }
        if !self.walk_into_reach(unit, pos, rules::PUT_ITEM_RANGE) {
            return false;
        }
        if !self.clearance.stands_clear(pos) {
            return true;
        }
        let Some(stack) = self.take_from_bag(unit, slot) else {
            return true;
        };
        self.lay_loot_from(unit, stack, pos);
        true
    }

    /// Walks a unit within reach of an ally and hands the stack into its bag.
    fn hand_to(&mut self, unit: Entity, slot: usize, to: Entity) -> bool {
        if !self.may_put_item(unit, slot) {
            return true;
        }
        if !self.alive(to)
            || self.team.get(to) != self.team.get(unit)
            || self
                .held_in_bag(unit, slot)
                .is_none_or(|s| !self.may_receive_stack(to, &s))
        {
            return true;
        }
        let (Some(_), Some(at)) = (self.pos(unit), self.pos(to)) else {
            return true;
        };
        if !self.walk_into_reach(unit, at, rules::GIVE_ITEM_RANGE) {
            return false;
        }
        self.track_backpack(unit);
        let Some(mut stack) = self.held_in_bag(unit, slot) else {
            return true;
        };
        if self.try_auto_consume_roshan_scepter(to, stack.id) {
            self.take_from_bag(unit, slot);
            return true;
        }
        stack.touched = true;
        stack.backpack.leave();
        let handed = self.as_received_by(to, stack, Some(unit));
        if self
            .inventory
            .get(to)
            .is_none_or(|bag| bag.receiving_slot(&handed).is_none())
        {
            return true;
        }
        // Nothing changes in the recipient between checking room and receipt.
        // A refused give must not end the sender's current backpack residence.
        self.take_from_bag(unit, slot)
            .expect("the preflight item still occupies its slot");
        assert!(
            self.inventory
                .get_mut(to)
                .expect("the preflight recipient has a bag")
                .receive(handed)
        );
        true
    }

    /// Walks a unit over to a ground item and takes it into the first free
    /// bag slot, a scroll into a hero's town portal slot.
    fn take_from_ground(&mut self, unit: Entity, loot: Entity) -> bool {
        if self.rune.get(loot).is_some() {
            return self.walk_to_rune(unit, loot);
        }
        let Some(Loot(stack, _)) = self.loot.get(loot).copied() else {
            return true;
        };
        if !self.may_receive_item(unit, stack.id) {
            return true;
        }
        let Some(spot) = self.pos(loot) else {
            return true;
        };
        if self.pos(unit).is_none() {
            return true;
        }
        let reach =
            bota_core::item_def(stack.id).map_or(rules::TAKE_ITEM_RANGE, |def| def.take_reach());
        if !self.walk_into_reach(unit, spot, reach) {
            return false;
        }
        self.pick_up_stack(unit, loot, stack);
        true
    }

    fn pick_up_stack(&mut self, unit: Entity, loot: Entity, stack: ItemStack) -> bool {
        if stack.id == bota_proto::ItemId::MADSTONE_BUNDLE {
            self.loot.remove(loot);
            self.despawn(loot);
            self.award_camp_madstone(unit, Some(stack.level));
            return true;
        }
        let received = self.as_received_by(
            unit,
            ItemStack {
                touched: true,
                ..stack
            },
            None,
        );
        let taken = self.try_auto_consume_roshan_scepter(unit, received.id)
            || self
                .inventory
                .get_mut(unit)
                .is_some_and(|bag| bag.receive(received));
        if !taken {
            return false;
        }
        if bota_core::item_def(received.id).is_some_and(|def| def.public_loot)
            && let Some(seat) = self.owner_seat_of(unit).and_then(|slot| self.seat(slot))
        {
            self.events.push(Event::Fact {
                kind: EventKind::ItemTaken {
                    item: received.id,
                    by: seat.slot,
                    team: seat.team,
                },
                visible_to: EventVisibility::Everyone,
                gold_hidden_from: None,
                source_told_to: EventVisibility::Everyone,
            });
        }
        self.loot.remove(loot);
        self.despawn(loot);
        true
    }

    /// A stack as it is once in the bag of `unit`: a build that enters the bag of a
    /// unit its owner does not drive can no longer be taken apart (Dota ends the
    /// window there).
    fn as_received_by(&self, unit: Entity, stack: ItemStack, from: Option<Entity>) -> ItemStack {
        if stack.id == bota_proto::ItemId::RAPIER {
            return self.receive_rapier(unit, stack);
        }
        let mut stack = stack;
        if stack.id == bota_core::SCEPTER_ITEM
            && let Some(from) = from
            && (self.bear_druid(unit) == Some(from) || self.bear_druid(from) == Some(unit))
            && !self.at_any_shop(unit)
            && !self.at_any_shop(from)
        {
            let cooldown = bota_core::heroes::lone_druid::data::LONE_DRUID_SPIRIT_BEAR
                .value("scepter_gained_cooldown")
                .first()
                .secs()
                .ticks();
            stack.cooldown = stack.cooldown.max(cooldown);
        }
        if stack.owner == bota_proto::SlotId(u8::MAX) {
            if let Some(owner) = self.owner.get(unit).copied() {
                stack.owner = owner;
            }
            stack.life = bota_core::item_def(stack.id)
                .map_or(stack.life, |def| def.pickup_lifetime.max(stack.life));
        }
        if self.owner.get(unit) == Some(&stack.owner) {
            return stack;
        }
        ItemStack {
            disassemble_until: 0,
            ..stack
        }
    }

    /// Walks a hero into attack range of a rune and destroys it there. An
    /// attack on a rune is neither a last hit nor a deny. Only the attacker's
    /// side and sides seeing both the spot and attacker are told. The swing's own time is not spent.
    fn deny_rune(&mut self, unit: Entity, rune: Entity) -> bool {
        let (Some(held), Some(spot), Some(from)) =
            (self.rune.get(rune).copied(), self.pos(rune), self.pos(unit))
        else {
            return true;
        };
        if !self
            .team
            .get(unit)
            .is_some_and(|&team| self.can_see_point(team, spot))
        {
            return true;
        }
        let reach = self
            .stats
            .get(unit)
            .map_or(Fixed::ZERO, |stats| stats.attack_range);
        if !from.within(spot, reach) {
            self.set_order(unit, UnitOrder::Move { pos: spot });
            return false;
        }
        if self.disarmed(unit) {
            return false;
        }
        self.consume_invis_on_attack(unit);
        self.reveal_from_attack(unit, rune);
        self.note_invis_broken(unit);
        self.rune.remove(rune);
        self.despawn(rune);
        let side = self.team.get(unit).copied().unwrap_or(Team::Neutral);
        let spot_seen = self.who_sees_spot(spot, side);
        let knows = |team| team == side || spot_seen.tells(team) && self.sees_now(team, unit);
        let told = crate::game::EventVisibility::of(knows(Team::Radiant), knows(Team::Dire));
        self.events.push(Event::Fact {
            kind: EventKind::RuneDenied {
                unit: wire_id(unit),
                kind: held.kind,
                at: spot,
                team: side,
            },
            visible_to: told,
            gold_hidden_from: None,
            source_told_to: told,
        });
        true
    }

    /// Walks a hero over to a rune and takes it there. An errand ends with the
    /// rune, taken by anyone or gone with the next spawn; a rune a hook drags
    /// is followed until it lies again.
    fn walk_to_rune(&mut self, unit: Entity, rune: Entity) -> bool {
        let (Some(held), Some(spot)) = (self.rune.get(rune).copied(), self.pos(rune)) else {
            return true;
        };
        if !self.is_non_illusion_hero(unit)
            || self.pos(unit).is_none()
            || !self
                .team
                .get(unit)
                .is_some_and(|&team| self.can_see_point(team, spot))
        {
            return true;
        }
        if !self.walk_into_reach(unit, spot, bota_core::RUNE_PICKUP_RANGE)
            || self.rune_is_dragged(rune)
        {
            return false;
        }
        self.rune.remove(rune);
        self.despawn(rune);
        self.take_rune(unit, held);
        true
    }

    /// Whether a unit stands within `range` of a spot, sending it walking
    /// there when it does not.
    pub(super) fn walk_into_reach(&mut self, unit: Entity, to: Vec2, range: i32) -> bool {
        if self
            .pos(unit)
            .is_some_and(|at| at.within(to, rules::units(range)))
        {
            return true;
        }
        if !self.rooted(unit) {
            self.set_order(unit, UnitOrder::Move { pos: to });
        }
        false
    }

    /// Stands a ground item up holding a stack.
    pub fn lay_loot(&mut self, mut stack: ItemStack, pos: Vec2) -> Entity {
        stack.backpack.leave();
        let def = if bota_core::item_def(stack.id).is_none_or(|def| def.limits.killable) {
            &bota_core::GROUND_ITEM
        } else {
            &bota_core::UNBREAKABLE_ITEM
        };
        let entity = self.spawn_body(def, Team::Neutral, pos);
        self.loot.insert(
            entity,
            Loot(
                ItemStack {
                    touched: true,
                    ..stack
                },
                None,
            ),
        );
        // A row in the sight table is what makes it something sides can see.
        self.visibility.insert(entity, Visibility::NONE);
        entity
    }

    /// Lays a stack a unit dropped, by hand or by dying. An item that lights the ground it
    /// lies on lights it for the dropper's side.
    pub(crate) fn lay_loot_from(&mut self, dropper: Entity, stack: ItemStack, pos: Vec2) {
        let lights = bota_core::item_def(stack.id).is_some_and(|def| def.passive_true_sight > 0);
        let side = self.team.get(dropper).copied();
        let loot = self.lay_loot(stack, pos);
        if lights && let Some(Loot(_, lit_for)) = self.loot.get_mut(loot) {
            *lit_for = side;
        }
    }

    /// Whether `on` is a ground item owned by a teammate of `attacker` (not `attacker` itself).
    pub(crate) fn is_teammate_loot(&self, attacker: Entity, on: Entity) -> bool {
        let Some(Loot(stack, _)) = self.loot.get(on) else {
            return false;
        };
        let Some(owner_seat) = self.seat(stack.owner) else {
            return false;
        };
        self.team.get(attacker) == Some(&owner_seat.team)
            && self.owner_seat_of(attacker) != Some(stack.owner)
    }

    /// The stack in one of a unit's own bag slots, read in place.
    pub(crate) fn held_in_bag(&self, unit: Entity, slot: usize) -> Option<ItemStack> {
        self.inventory
            .get(unit)
            .and_then(|bag| bag.slot(slot).copied().flatten())
    }

    pub(crate) fn take_from_bag(&mut self, unit: Entity, slot: usize) -> Option<ItemStack> {
        self.track_backpack(unit);
        let mut stack = self.inventory.get_mut(unit)?.slot_mut(slot)?.take()?;
        stack.backpack.leave();
        Some(stack)
    }
}
