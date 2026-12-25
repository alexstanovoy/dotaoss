//! Item errands: walking an item out of a bag, into another, or off the
//! ground.

use dotaoss_core::{AcquireMode, rules};
use dotaoss_proto::{EntityId, EventKind, Team, Vec2};

use crate::game::{
    AreaQuery, BAG_SLOTS, Drift, Entity, Event, EventVisibility, Handling, ItemStack, Loot, Pierce,
    UnitOrder, Visibility, World, wire_id,
};

/// An item in a seat's stash that may be laid on the ground. Only [`World::stashed_item_for_ejection`] finds one.
#[must_use = "a permit changes nothing until it is used"]
#[derive(Debug)]
pub(crate) struct StashedItem {
    /// The place of the seat in the match.
    seat: usize,
    /// Its place in the stash.
    place: usize,
}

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
    pub(crate) fn may_receive_item(&self, unit: Entity, item: dotaoss_proto::ItemId) -> bool {
        dotaoss_core::may_receive_item(
            self.physical_inventory(unit),
            self.has_hero_inventory(unit),
            item,
        )
    }

    /// Whether `unit` may receive a specific stack via handoff (`Order::Put`), including an
    /// owner's undropped Divine Rapier transferred to its own courier (`COUR-18`).
    pub(crate) fn may_receive_stack(&self, unit: Entity, stack: &ItemStack) -> bool {
        self.may_receive_item(unit, stack.id)
            || (stack.id == dotaoss_proto::ItemId::RAPIER
                && stack.owner != dotaoss_proto::SlotId::UNOWNED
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
        slot: dotaoss_proto::SlotId,
        at: usize,
    ) -> Result<usize, dotaoss_proto::RejectReason> {
        use dotaoss_proto::RejectReason;

        let seat = self
            .seats
            .iter()
            .position(|seat| seat.slot == slot)
            .ok_or(RejectReason::HeroDead)?;
        if !dotaoss_core::in_stash(at) {
            return Err(RejectReason::NotInBag);
        }
        Ok(seat)
    }

    /// The item in one of a seat's stash slots, when it may be laid down from there.
    pub(crate) fn stashed_item_for_ejection(
        &self,
        slot: dotaoss_proto::SlotId,
        at: usize,
    ) -> Result<StashedItem, dotaoss_proto::RejectReason> {
        let seat = self.stash_ejection_seat(slot, at)?;
        let place = at.checked_sub(BAG_SLOTS);
        let held = place
            .and_then(|at| self.seats[seat].stash.slot(at))
            .copied()
            .flatten();
        dotaoss_core::stash_ejection_refusal(at, held.map(Into::into))?;
        let place = place.ok_or(dotaoss_proto::RejectReason::NotInBag)?;
        Ok(StashedItem { seat, place })
    }

    /// Lays an item of a stash on the ground of its seat's fountain.
    pub(crate) fn eject_from_stash(&mut self, item: StashedItem) -> Result<(), Drift> {
        let StashedItem { seat, place } = item;
        let home = dotaoss_core::fountain_landing_aim(self.map, self.seats[seat].team);
        let hero = self.seats[seat].unit;
        let landing = hero
            .and_then(|unit| self.open_landing_for(unit, home))
            .unwrap_or(home);
        let stack = self.seats[seat]
            .stash
            .slot_mut(place)
            .and_then(Option::take)
            .ok_or(Drift::new("the stack to eject left the stash"))?;
        if let Some(hero) = hero {
            self.lay_loot_from(hero, stack, landing);
        } else {
            self.lay_loot(stack, landing);
        }
        Ok(())
    }

    /// Starts walking an item out of one of a unit's bag slots.
    ///
    /// Aimed at a point the item will be laid there; aimed at nothing, at the
    /// unit's own feet; aimed at an allied unit with a bag, handed into it.
    /// The walking and the doing live with [`World::tick_handling`].
    pub fn put_item(
        &mut self,
        unit: Entity,
        slot: usize,
        target: dotaoss_proto::PutTarget,
    ) -> bool {
        self.mark_changed();
        let to = match target {
            dotaoss_proto::PutTarget::Unit(to) => self.of_wire(to),
            dotaoss_proto::PutTarget::None | dotaoss_proto::PutTarget::Pos(_) => None,
        };
        self.put_item_to(unit, slot, target, to)
    }

    /// [`World::put_item`], `to` being the unit it is aimed at.
    pub(crate) fn put_item_to(
        &mut self,
        unit: Entity,
        slot: usize,
        target: dotaoss_proto::PutTarget,
        to: Option<Entity>,
    ) -> bool {
        if slot >= BAG_SLOTS || !self.may_put_item(unit, slot) {
            return false;
        }
        let errand = match target {
            dotaoss_proto::PutTarget::None => {
                let Some(pos) = self.pos(unit) else {
                    return false;
                };
                Handling::PutAt { slot, pos }
            }
            dotaoss_proto::PutTarget::Pos(pos) => Handling::PutAt { slot, pos },
            dotaoss_proto::PutTarget::Unit(_) => {
                let Some(to) = to else {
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
            && dotaoss_core::put_item_refusal(
                slot,
                false,
                self.held_in_bag(unit, slot).map(Into::into),
            )
            .is_ok()
    }

    /// Starts walking a unit over to a ground item to take it.
    pub fn take_item(&mut self, unit: Entity, target: EntityId) -> bool {
        self.mark_changed();
        self.of_wire(target)
            .is_some_and(|mark| self.take_from_afar(unit, mark))
    }

    /// [`World::take_item`] of what is already found.
    pub(crate) fn take_from_afar(&mut self, unit: Entity, mark: Entity) -> bool {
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
                let radius = dotaoss_core::item_def(stack.id)?.auto_pickup_radius;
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
        let given = self.pass_stack((unit, slot), to, handed);
        self.heed(given);
        true
    }

    /// Moves a stack out of a slot into another bag, where it arrives as `handed`. A bag that
    /// refuses it leaves the slot as it was, its stay in a backpack included.
    pub(crate) fn pass_stack(
        &mut self,
        (unit, slot): (Entity, usize),
        to: Entity,
        handed: ItemStack,
    ) -> Result<(), Drift> {
        let kept = self
            .inventory
            .get_mut(unit)
            .and_then(|bag| bag.slot_mut(slot))
            .and_then(Option::take)
            .ok_or(Drift::new("the stack handed over left its slot"))?;
        if self
            .inventory
            .get_mut(to)
            .is_some_and(|bag| bag.receive(handed))
        {
            return Ok(());
        }
        if let Some(held) = self
            .inventory
            .get_mut(unit)
            .and_then(|bag| bag.slot_mut(slot))
        {
            *held = Some(kept);
        }
        Err(Drift::new(
            "a bag with room for a stack handed over refused it",
        ))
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
            dotaoss_core::item_def(stack.id).map_or(rules::TAKE_ITEM_RANGE, |def| def.take_reach());
        if !self.walk_into_reach(unit, spot, reach) {
            return false;
        }
        self.pick_up_stack(unit, loot, stack);
        true
    }

    /// Takes in an item that needs no slot as `unit` comes by it ([`AcquireMode`]): a Madstone
    /// Bundle, of `camp` if it dropped from one, or an Aghanim's Shard, which only a hero that has
    /// to choose what it grants holds until then. `false`: it takes a slot.
    pub(crate) fn take_in_at_once(
        &mut self,
        unit: Entity,
        item: dotaoss_proto::ItemId,
        camp: Option<u8>,
    ) -> bool {
        match dotaoss_core::item_def(item)
            .map_or(AcquireMode::Keep, dotaoss_core::ItemDef::acquire_mode)
        {
            AcquireMode::Keep => false,
            AcquireMode::CastOnPickup => {
                self.award_camp_madstone(unit, camp);
                true
            }
            AcquireMode::Upgrade(upgrade) => {
                if self.numbered_upgrade_options_of(unit) > 0
                    || !self.grant_upgrade_on(unit, upgrade)
                {
                    return false;
                }
                self.sync_shard_abilities();
                self.ensure_stats(unit);
                true
            }
        }
    }

    fn pick_up_stack(&mut self, unit: Entity, loot: Entity, stack: ItemStack) -> bool {
        // A bundle's level names the camp it dropped from.
        if self.take_in_at_once(unit, stack.id, Some(stack.level)) {
            self.loot.remove(loot);
            self.despawn(loot);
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
        let taken = self
            .inventory
            .get_mut(unit)
            .is_some_and(|bag| bag.receive(received));
        if !taken {
            return false;
        }
        if dotaoss_core::item_def(received.id).is_some_and(|def| def.public_loot)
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
    pub(super) fn as_received_by(
        &self,
        unit: Entity,
        stack: ItemStack,
        from: Option<Entity>,
    ) -> ItemStack {
        if stack.id == dotaoss_proto::ItemId::RAPIER {
            return self.receive_rapier(unit, stack);
        }
        let mut stack = stack;
        if stack.id == dotaoss_core::SCEPTER_ITEM
            && let Some(from) = from
            && (self.bear_druid(unit) == Some(from) || self.bear_druid(from) == Some(unit))
            && !self.at_any_shop(unit)
            && !self.at_any_shop(from)
        {
            let cooldown = dotaoss_core::heroes::lone_druid::data::LONE_DRUID_SPIRIT_BEAR
                .value("scepter_gained_cooldown")
                .first()
                .secs()
                .ticks();
            stack.cooldown = stack.cooldown.max(cooldown);
        }
        if stack.owner == dotaoss_proto::SlotId::UNOWNED {
            if let Some(owner) = self.owner.get(unit).copied() {
                stack.owner = owner;
            }
            stack.life = dotaoss_core::item_def(stack.id)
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

    /// Destroys a ground rune when a melee deny swing completes or a ranged deny projectile lands.
    /// An attack on a rune is neither a last hit nor a deny. Only the attacker's side and sides
    /// seeing both the spot and attacker are told.
    pub(crate) fn destroy_rune_by_attack(&mut self, unit: Entity, rune: Entity) {
        let (Some(held), Some(spot)) = (self.rune.get(rune).copied(), self.pos(rune)) else {
            return;
        };
        self.rune.remove(rune);
        self.despawn(rune);
        let entities = self.take_entity_snapshot();
        for other in entities.iter().copied() {
            if self.target_of(other) == Some(rune) {
                self.target.remove(other);
            }
            if matches!(
                self.orders.get(other).map(|o| o.current),
                Some(UnitOrder::Attack { target, .. }) if target == rune
            ) {
                self.set_order(other, UnitOrder::Idle);
            }
        }
        self.recycle_entity_snapshot(entities);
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
        if !self.walk_into_reach(unit, spot, dotaoss_core::RUNE_PICKUP_RANGE)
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
        let def = if dotaoss_core::item_def(stack.id).is_none_or(|def| def.limits.killable) {
            &dotaoss_core::GROUND_ITEM
        } else {
            &dotaoss_core::UNBREAKABLE_ITEM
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
        let lights = dotaoss_core::item_def(stack.id).is_some_and(|def| def.passive_true_sight > 0);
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
