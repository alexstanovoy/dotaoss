//! Couriers: standing them up, sending them on errands, bringing them back.

use dotaoss_core::{ModifierKind, courier_home_facing, courier_home_pos, item_def, rules};
use dotaoss_proto::{AbilityId, Inflictor, SlotId, Target, UnitKind};

use crate::game::{Errand, Inventory, ItemStack, Modifier, UnitOrder, World};

use crate::engine::Entity;
use dotaoss_core::heroes::marci::data::MARCI_SPECIAL_DELIVERY_V;

impl World {
    /// Stands a courier up for one seat by its own fountain, at its side's
    /// courier home: the fountain itself is a building no walker stands in.
    /// The first time it is put on the map; after a fall the same courier
    /// stands again with what it carried, as Dota's ("Only the following
    /// units can respawn: Heroes, Couriers and Roshan", Liquipedia).
    pub fn stand_up_courier(&mut self, seat: usize) {
        let side = self.seats[seat].team;
        let at = self.courier_home(seat);
        let courier = match self.seats[seat].courier {
            Some(courier) => {
                if !self.raise_fallen_courier(seat, at) {
                    return;
                }
                courier
            }
            None => {
                let load = Inventory::empty(dotaoss_proto::COURIER_ITEM_SLOTS);
                let courier = self.spawn_courier(side, at, self.seats[seat].slot, load);
                self.seats[seat].courier = Some(courier);
                courier
            }
        };
        let facing = courier_home_facing(self.map, side, self.seat_team_slot(seat));
        if let Some(transform) = self.transform.get_mut(courier) {
            transform.facing = facing;
        }
        if self.courier_effective_level(seat) >= rules::COURIER_FLYING_LEVEL {
            self.put_flight(courier);
        }
        self.level_courier(seat);
    }

    fn special_delivery_team(&self, team: dotaoss_proto::Team) -> bool {
        self.seats.iter().any(|seat| {
            seat.team == team
                && seat.unit.is_some_and(|hero| {
                    self.carried_level(hero, AbilityId::MARCI_SPECIAL_DELIVERY) > 0
                })
        })
    }

    pub(crate) fn courier_effective_level(&self, seat: usize) -> u8 {
        let seat = &self.seats[seat];
        if self.special_delivery_team(seat.team) {
            let bonus = MARCI_SPECIAL_DELIVERY_V.bonus_levels.at(0).int() as u8;
            let cap = MARCI_SPECIAL_DELIVERY_V.courier_max_level.at(0).int() as u8;
            seat.level.saturating_add(bonus).min(cap)
        } else {
            seat.level
        }
    }

    /// Updates courier level, flight and team innate bonuses.
    pub(crate) fn level_courier(&mut self, seat: usize) {
        let Some(courier) = self.seats[seat].courier else {
            return;
        };
        let level = self.courier_effective_level(seat);
        if self.level.get(courier).is_none_or(|old| old.0 != level) {
            self.set_level(courier, level);
        }
        let bonus_hp = if self.special_delivery_team(self.seats[seat].team) {
            MARCI_SPECIAL_DELIVERY_V.bonus_hp.at(0).int()
        } else {
            0
        };
        let mut bonus = self.stat_bonus.get(courier).copied().unwrap_or_default();
        if bonus.max_hp != bonus_hp {
            bonus.max_hp = bonus_hp;
            if bonus_hp == 0 && bonus.damage == 0 {
                self.stat_bonus.remove(courier);
            } else {
                self.stat_bonus.insert(courier, bonus);
            }
            self.ensure_stats(courier);
        }
        if level >= rules::COURIER_FLYING_LEVEL && !self.wears(courier, ModifierKind::Flying) {
            self.take_flight(courier);
        }
    }

    fn put_flight(&mut self, courier: Entity) {
        self.put_modifier(
            courier,
            Modifier::new(ModifierKind::Flying, Some(courier), None, None),
        );
    }

    /// Puts a walking courier to flight, as Dota's courier gains
    /// `modifier_courier_flying` at its owner's flying level: the same unit,
    /// its errand, orders and cooldowns going on, now flying straight.
    /// Taking flight disjoints every attack aimed at it (Liquipedia, Courier:
    /// "When the Courier gains the flying modifier, ... disjointing all
    /// attacks (melee or ranged alike) targeted at the original unit"). A
    /// courier falling this tick is left to fall, and stands up flying.
    fn take_flight(&mut self, courier: Entity) {
        if !self.alive(courier) {
            return;
        }
        self.put_flight(courier);
        // A walker's route and plan mean nothing to a flyer.
        self.forget_walk(courier);
        self.disjoint(courier);
    }

    /// Carries every errand one tick on and brings back every courier whose
    /// wait is out.
    pub fn tick_couriers(&mut self) {
        self.run_errands();
        for seat in 0..self.seats.len() {
            self.level_courier(seat);
            if self.seats[seat].courier_left == 0 {
                continue;
            }
            self.seats[seat].courier_left -= 1;
            if self.seats[seat].courier_left == 0 {
                self.stand_up_courier(seat);
            }
        }
    }

    pub(crate) fn seat_of_courier(&self, courier: Entity) -> Option<usize> {
        self.seats
            .iter()
            .position(|seat| seat.courier == Some(courier))
    }

    /// Makes a courier fly faster for a while (castable even while already hasted, `COUR-15`).
    pub fn courier_burst(&mut self, courier: Entity) -> bool {
        if self.seat_of_courier(courier).is_none() {
            return false;
        }
        self.put_modifier(
            courier,
            Modifier::new(
                ModifierKind::Haste {
                    pct: rules::COURIER_BURST_PCT,
                },
                Some(courier),
                Some(Inflictor::Ability(AbilityId::BURST)),
                Some(rules::COURIER_BURST_TICKS),
            ),
        );
        true
    }

    /// Sends a courier directly to its side's secret shop (`COUR-07`).
    pub fn courier_go_to_secret_shop(&mut self, courier: Entity) -> bool {
        let Some(seat) = self.seat_of_courier(courier) else {
            return false;
        };
        let idx = usize::from(self.seats[seat].team == dotaoss_proto::Team::Dire);
        let Some(shop) = self
            .map
            .secret_shops
            .get(idx)
            .or_else(|| self.map.secret_shops.first())
        else {
            return false;
        };
        self.errand.insert(courier, Errand::None);
        self.set_order(courier, UnitOrder::Move { pos: shop.pos });
        true
    }

    /// Sends it for what waits in its owner's stash.
    pub fn courier_take_stash(&mut self, courier: Entity) -> bool {
        self.send_courier(courier, Errand::ToStash)
    }

    /// Sends it to put back what it holds.
    pub fn courier_return_items(&mut self, courier: Entity) -> bool {
        self.send_courier(courier, Errand::PutBack)
    }

    /// Puts a shield on it that nothing gets through.
    pub fn courier_shield(&mut self, courier: Entity) -> bool {
        if self.seat_of_courier(courier).is_none() {
            return false;
        }
        self.put_modifier(
            courier,
            Modifier::new(
                ModifierKind::Shielded,
                Some(courier),
                Some(Inflictor::Ability(AbilityId::SHIELD)),
                Some(rules::COURIER_SHIELD_TICKS),
            ),
        );
        true
    }

    /// Sends it to its owner with what it holds.
    pub fn courier_deliver(&mut self, courier: Entity) -> bool {
        self.send_courier(courier, Errand::ToOwner)
    }

    /// Toggles persistent auto-delivery mode (`courier_autodeliver`, Dota 7.42a build 7029).
    ///
    /// Both `Order::Cast` (toggle) and `Order::ToggleAuto` (autocast) flip the same persistent
    /// flag without interrupting active movement orders or errands.
    pub fn courier_toggle_autodeliver(&mut self, courier: Entity) -> bool {
        if self.seat_of_courier(courier).is_none() {
            return false;
        }
        let Some(book) = self.abilities.get_mut(courier) else {
            return false;
        };
        let Some(slot) = book
            .slots
            .iter_mut()
            .find(|slot| slot.id == AbilityId::COURIER_AUTODELIVER)
        else {
            return false;
        };
        slot.auto_cast = !slot.auto_cast;
        let enabled = slot.auto_cast;
        if enabled {
            self.on_courier_autodeliver_enabled(courier);
        }
        true
    }

    /// Starts an auto-delivery errand immediately when auto-deliver is enabled on an idle courier.
    pub(super) fn on_courier_autodeliver_enabled(&mut self, courier: Entity) {
        let Some(seat) = self.seat_of_courier(courier) else {
            return;
        };
        if self.errand.get(courier).copied() == Some(Errand::None)
            && self.courier_idle_for_autodeliver(courier)
        {
            self.try_start_autodeliver(seat, courier);
        }
    }

    /// Remaps a unit-targeted cast on `DELIVER` to the hidden `COURIER_TRANSFER_TO_OTHER` book
    /// slot (and maps queued orders back to `DELIVER` when projecting HUD slots).
    pub(crate) fn remap_courier_transfer_slot(
        book: &crate::game::AbilityBook,
        index: usize,
        mapped: usize,
        to_book: bool,
        unit_target_cast: bool,
    ) -> usize {
        if to_book
            && unit_target_cast
            && book
                .slots
                .get(mapped)
                .is_some_and(|held| held.id == AbilityId::DELIVER)
            && let Some(transfer) = book
                .slots
                .iter()
                .position(|held| held.id == AbilityId::COURIER_TRANSFER_TO_OTHER)
        {
            return transfer;
        }
        if !to_book
            && book
                .slots
                .get(index)
                .is_some_and(|held| held.id == AbilityId::COURIER_TRANSFER_TO_OTHER)
            && let Some(deliver) = book
                .slots
                .iter()
                .position(|held| held.id == AbilityId::DELIVER)
        {
            return deliver;
        }
        mapped
    }

    /// Sends a courier to deliver eligible items to an allied hero (`courier_transfer_items_to_other_player`).
    pub fn courier_transfer_to_other(&mut self, courier: Entity, target: Target) -> bool {
        let Some(seat) = self.seat_of_courier(courier) else {
            return false;
        };
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(ally) = self.of_wire(id) else {
            return false;
        };
        if !self.alive(ally)
            || self.kind.get(ally) != Some(&UnitKind::Hero)
            || self.team.get(ally) != Some(&self.seats[seat].team)
        {
            return false;
        }
        self.errand.insert(courier, Errand::ToAlly(ally));
        true
    }

    /// Sends a seat's courier on an errand.
    fn send_courier(&mut self, courier: Entity, errand: Errand) -> bool {
        if self.seat_of_courier(courier).is_none() {
            return false;
        }
        self.errand.insert(courier, errand);
        true
    }

    /// Carries every errand one tick on.
    fn run_errands(&mut self) {
        let entities = self.take_entity_snapshot();
        for courier in entities.iter().copied() {
            let Some(errand) = self.errand.get(courier).copied() else {
                continue;
            };
            let Some(seat) = self.seat_of_courier(courier) else {
                continue;
            };
            if !self.alive(courier) {
                continue;
            }
            let done = match errand {
                Errand::None => {
                    if self.ability_auto_cast(courier, AbilityId::COURIER_AUTODELIVER)
                        && self.courier_idle_for_autodeliver(courier)
                    {
                        self.try_start_autodeliver(seat, courier);
                    }
                    continue;
                }
                Errand::ToStash => self.take_the_stash(seat, courier),
                Errand::PutBack => self.put_the_stash_back(seat, courier),
                Errand::ToOwner => self.deliver(seat, courier),
                Errand::ToAlly(ally) => self.deliver_to_ally(seat, courier, ally),
                Errand::Whistled => self.deliver_whistled(seat, courier),
                Errand::GoingHome => self.go_home(seat, courier),
            };
            if done {
                self.errand.insert(courier, Errand::None);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Takes what waits in a seat stash, from the spot by the shop.
    ///
    /// With the stash empty it takes what it carries on to its owner, or,
    /// carrying nothing, goes home. What it takes it carries on to its owner
    /// at once.
    fn take_the_stash(&mut self, seat: usize, courier: Entity) -> bool {
        if self.seats[seat].stash.held().next().is_none() {
            let carrying = self
                .inventory
                .get(courier)
                .is_some_and(|bag| bag.held().next().is_some());
            self.errand.insert(
                courier,
                if carrying {
                    Errand::ToOwner
                } else {
                    Errand::GoingHome
                },
            );
            return false;
        }
        if !self.at_the_stash(seat, courier) {
            return false;
        }
        self.transfer_courier_stash(seat, courier);
        if self.bag_has_items(courier) {
            self.errand.insert(courier, Errand::ToOwner);
        }
        false
    }

    pub(super) fn courier_reaches_own_stash(&self, seat: usize, courier: Entity) -> bool {
        self.at_shop(courier) && self.in_own_fountain(courier, self.seats[seat].team)
    }

    pub(super) fn transfer_courier_stash(&mut self, seat: usize, courier: Entity) -> bool {
        if !self.courier_reaches_own_stash(seat, courier) {
            return false;
        }
        let Some(bag) = self.inventory.get_mut(courier) else {
            return false;
        };
        let mut moved = false;
        // A stack the full bag cannot take stays behind; a later one may still join a stack.
        for held in &mut self.seats[seat].stash.slots {
            if let Some(stack) = *held
                && bag.receive(stack)
            {
                *held = None;
                moved = true;
            }
        }
        moved
    }

    fn bag_has_items(&self, unit: Entity) -> bool {
        self.inventory
            .get(unit)
            .is_some_and(|bag| bag.held().next().is_some())
    }

    /// Puts back what a courier holds, from any home shop (`COUR-01`, `COUR-12`).
    fn put_the_stash_back(&mut self, seat: usize, courier: Entity) -> bool {
        if !self.bag_has_items(courier) {
            self.errand.insert(courier, Errand::GoingHome);
            return false;
        }
        if !self.at_the_stash(seat, courier) {
            return false;
        }
        let owner_slot = self.seats[seat].slot;
        let slots = self.inventory.get(courier).map_or(0, |b| b.slots.len());
        for at in 0..slots {
            let Some(stack) = self.held_in_bag(courier, at) else {
                continue;
            };
            if stack.locked
                || stack.owner != owner_slot
                || dotaoss_core::item_def(stack.id).is_some_and(|def| !def.limits.stash())
            {
                continue;
            }
            if !self.transfer_cargo(courier, at, stack, |world| {
                Some(&mut world.seats[seat].stash)
            }) {
                break;
            }
        }
        self.errand.insert(courier, Errand::GoingHome);
        false
    }

    /// Sends a courier home if it is outside its team's home-shop stash reach (`COUR-12`).
    fn at_the_stash(&mut self, seat: usize, courier: Entity) -> bool {
        if self.courier_reaches_own_stash(seat, courier) {
            return true;
        }
        let home = self.courier_home(seat);
        self.set_order(courier, UnitOrder::Move { pos: home });
        false
    }

    /// Where a seat's courier stands up and walks home to: the courier spawn
    /// of the seat's slot among its side's seats.
    fn courier_home(&self, seat: usize) -> dotaoss_proto::Vec2 {
        let side = self.seats[seat].team;
        courier_home_pos(self.map, side, self.seat_team_slot(seat))
    }

    /// Carries cargo to its owner, hands it over (auto-combining into full bags, `COUR-04`,
    /// skipping locked/teammate items, `COUR-06`), and collects items marked for sale.
    /// Continues delivery while owner reincarnates (`COUR-10`), keeps undelivered cargo aboard
    /// when a living hero's bag is full (`COUR-11`), and returns cargo to stash on real death.
    fn deliver(&mut self, seat: usize, courier: Entity) -> bool {
        let empty = !self.bag_has_items(courier);
        let Some(owner) = self.seats[seat].unit else {
            self.errand.insert(
                courier,
                if empty {
                    Errand::GoingHome
                } else {
                    Errand::PutBack
                },
            );
            return false;
        };
        if !self.alive(owner) {
            if let Some(reinc_pos) = self.seats[seat].reincarnating_at {
                if self.walk_into_reach(courier, reinc_pos, rules::COURIER_HANDOFF_RANGE) {
                    self.set_order(courier, UnitOrder::Stand);
                }
                return false;
            }
            self.errand.insert(
                courier,
                if empty {
                    Errand::GoingHome
                } else {
                    Errand::PutBack
                },
            );
            return false;
        }
        if empty && !self.holds_marked(owner) {
            self.errand.insert(courier, Errand::GoingHome);
            return false;
        }
        let Some(to) = self.pos(owner) else {
            return false;
        };
        if !self.walk_into_reach(courier, to, rules::COURIER_HANDOFF_RANGE) {
            return false;
        }
        self.hand_over(seat, courier, owner);
        self.collect_marked(courier, owner);
        self.errand.insert(courier, Errand::GoingHome);
        false
    }

    fn deliver_whistled(&mut self, seat: usize, courier: Entity) -> bool {
        let Some(owner) = self.seats[seat].unit else {
            return true;
        };
        if !self.alive(owner) {
            return self.seats[seat].reincarnating_at.is_none();
        }
        let Some(pos) = self.pos(owner) else {
            return true;
        };
        if !self.bag_has_items(courier) {
            return true;
        }
        if !self.walk_into_reach(courier, pos, rules::COURIER_HANDOFF_RANGE) {
            return false;
        }
        let transferred = self.hand_over(seat, courier, owner);
        if transferred && !self.bag_has_items(courier) {
            self.errand.insert(courier, Errand::GoingHome);
            return false;
        }
        self.set_order(courier, UnitOrder::Stand);
        true
    }

    fn holds_marked(&self, unit: Entity) -> bool {
        self.inventory.get(unit).is_some_and(|bag| {
            bag.held()
                .any(|stack| stack.for_sale && stack.rune.is_none())
        })
    }

    /// Takes every stack a unit has marked for sale into a courier's free slots.
    fn collect_marked(&mut self, courier: Entity, owner: Entity) {
        let slots = self.inventory.get(owner).map_or(0, |bag| bag.slots.len());
        for at in 0..slots {
            if let Some(stack) = self.held_in_bag(owner, at)
                && stack.for_sale
                && stack.rune.is_none()
                && !self.transfer_cargo(owner, at, stack, |world| world.inventory.get_mut(courier))
            {
                return;
            }
        }
    }

    /// Walks home, to the spot by the fountain it stands up at, and stands there.
    fn go_home(&mut self, seat: usize, courier: Entity) -> bool {
        if self.ability_auto_cast(courier, AbilityId::COURIER_AUTODELIVER)
            && self.courier_reaches_own_stash(seat, courier)
            && self.courier_has_autodeliver_stash_work(seat, courier)
        {
            self.errand.insert(courier, Errand::ToStash);
            return false;
        }
        let home = self.courier_home(seat);
        if self.pos(courier) == Some(home) {
            // Called back before it left, it still has the flight it was sent on.
            if !self.courier_idle_for_autodeliver(courier) {
                self.set_order(courier, UnitOrder::Stand);
            }
            return true;
        }
        self.set_order(courier, UnitOrder::Move { pos: home });
        false
    }

    /// Whether `courier` is not busy executing a manual move/follow/patrol order.
    fn courier_idle_for_autodeliver(&self, courier: Entity) -> bool {
        match self.orders.get(courier).map(|o| o.current) {
            None | Some(UnitOrder::Idle | UnitOrder::Stand | UnitOrder::Hold) => true,
            Some(UnitOrder::Move { pos }) => self.walked_to(courier, pos),
            _ => false,
        }
    }

    /// Launches an automatic stash pickup or owner delivery when `courier_autodeliver` is on.
    ///
    /// Does not dispatch when the owner is dead (and not reincarnating) or has no slot/recipe
    /// capable of receiving any deliverable item, preventing endless full-bag looping.
    fn try_start_autodeliver(&mut self, seat: usize, courier: Entity) -> bool {
        let Some(owner) = self.seats[seat].unit else {
            return false;
        };
        if !self.alive(owner) && self.seats[seat].reincarnating_at.is_none() {
            return false;
        }
        let stash_ready = self.courier_has_autodeliver_stash_work(seat, courier);
        if stash_ready && self.courier_reaches_own_stash(seat, courier) {
            self.errand.insert(courier, Errand::ToStash);
            return true;
        }
        let owner_slot = self.seats[seat].slot;
        let bag_ready = self.inventory.get(courier).is_some_and(|bag| {
            bag.held().any(|stack| {
                !stack.locked
                    && stack.owner == owner_slot
                    && self.owner_can_accept_delivery(owner, stack)
            })
        });
        let marked_ready = self.alive(owner)
            && self.holds_marked(owner)
            && self.inventory.get(courier).is_some_and(|bag| {
                self.inventory.get(owner).is_some_and(|obag| {
                    obag.held()
                        .any(|s| s.for_sale && s.rune.is_none() && bag.receiving_slot(s).is_some())
                })
            });
        if bag_ready || marked_ready {
            self.errand.insert(courier, Errand::ToOwner);
            return true;
        }
        if stash_ready {
            self.errand.insert(courier, Errand::ToStash);
            return true;
        }
        false
    }

    fn courier_has_autodeliver_stash_work(&self, seat: usize, courier: Entity) -> bool {
        let Some(owner) = self.seats[seat].unit else {
            return false;
        };
        if !self.alive(owner) && self.seats[seat].reincarnating_at.is_none() {
            return false;
        }
        let Some(cbag) = self.inventory.get(courier) else {
            return false;
        };
        let owner_slot = self.seats[seat].slot;
        self.seats[seat].stash.held().any(|stack| {
            !stack.locked
                && stack.owner == owner_slot
                && cbag.receiving_slot(stack).is_some()
                && self.owner_can_accept_delivery(owner, stack)
        })
    }

    fn owner_can_accept_delivery(&self, owner: Entity, stack: &ItemStack) -> bool {
        if item_def(stack.id).is_some_and(|d| d.key == "item_ultimate_scepter_roshan")
            && self
                .seats
                .iter()
                .find(|s| s.unit == Some(owner))
                .is_some_and(|s| !s.upgrades.scepter_blessing)
        {
            return true;
        }
        let Some(bag) = self.inventory.get(owner) else {
            return false;
        };
        if bag.receiving_slot(stack).is_some() {
            return true;
        }
        self.incoming_completes_recipe(bag, stack)
    }

    fn incoming_completes_recipe(&self, bag: &Inventory, incoming: &ItemStack) -> bool {
        for def in dotaoss_core::ITEMS {
            for recipe in def.recipes() {
                if !recipe.parts.contains(&incoming.id) {
                    continue;
                }
                let mut used_incoming = false;
                let mut used_slots = [false; dotaoss_core::BAG_SLOTS];
                let mut ok = true;
                for &part in recipe.parts {
                    if !used_incoming && part == incoming.id {
                        used_incoming = true;
                        continue;
                    }
                    let found = bag.slots.iter().enumerate().position(|(i, slot)| {
                        !used_slots[i]
                            && slot.is_some_and(|s| {
                                !s.locked && s.owner == incoming.owner && s.id == part
                            })
                    });
                    if let Some(i) = found {
                        used_slots[i] = true;
                    } else {
                        ok = false;
                        break;
                    }
                }
                if ok && used_incoming {
                    return true;
                }
            }
        }
        false
    }

    /// Carries eligible cargo to an allied hero (`courier_transfer_items_to_other_player`),
    /// handing over items owned by the target, neutral/unowned items, and items shareable with
    /// allies while retaining non-shareable or refused items on the courier.
    fn deliver_to_ally(&mut self, seat: usize, courier: Entity, ally: Entity) -> bool {
        if self.seats[seat].unit == Some(ally) {
            return self.deliver(seat, courier);
        }
        if !self.alive(ally)
            || self.team.get(ally) != Some(&self.seats[seat].team)
            || !self.bag_has_items(courier)
        {
            self.errand.insert(courier, Errand::GoingHome);
            return false;
        }
        let Some(to) = self.pos(ally) else {
            return false;
        };
        if !self.walk_into_reach(courier, to, rules::COURIER_HANDOFF_RANGE) {
            return false;
        }
        if self.physical_inventory(ally) {
            let ally_owner = self.owner.get(ally).copied();
            let slots = self.inventory.get(courier).map_or(0, |b| b.slots.len());
            for at in 0..slots {
                let Some(stack) = self.held_in_bag(courier, at) else {
                    continue;
                };
                if stack.locked || !self.may_receive_stack(ally, &stack) {
                    continue;
                }
                let allowed = ally_owner == Some(stack.owner)
                    || stack.owner == SlotId::UNOWNED
                    || item_def(stack.id).is_some_and(|def| def.shareable_with_allies());
                if !allowed {
                    continue;
                }
                if self.try_auto_consume_roshan_scepter(ally, stack.id) {
                    self.take_from_bag(courier, at);
                } else {
                    let received = self.as_received_by(ally, stack, Some(courier));
                    self.transfer_cargo(courier, at, received, |world| {
                        world.inventory.get_mut(ally)
                    });
                }
            }
        }
        self.errand.insert(courier, Errand::GoingHome);
        false
    }

    /// Moves eligible cargo into the owner's bag, auto-combining completing components into a
    /// full bag (`COUR-04`), auto-consuming Roshan Scepter (`L6`), and skipping combine-locked or
    /// teammate-owned items (`COUR-06`).
    fn hand_over(&mut self, seat: usize, courier: Entity, owner: Entity) -> bool {
        let owner_slot = self.seats[seat].slot;
        let slots = self.inventory.get(courier).map_or(0, |b| b.slots.len());
        let mut transferred = false;
        loop {
            let mut combined = false;
            for at in 0..slots {
                let Some(stack) = self.held_in_bag(courier, at) else {
                    continue;
                };
                if stack.locked || stack.owner != owner_slot {
                    continue;
                }
                if self.try_auto_consume_roshan_scepter(owner, stack.id) {
                    self.take_from_bag(courier, at);
                    transferred = true;
                } else if self
                    .transfer_cargo(courier, at, stack, |world| world.inventory.get_mut(owner))
                {
                    transferred = true;
                } else if self.try_combine_into_hero(seat, owner, stack) {
                    self.take_from_bag(courier, at);
                    transferred = true;
                    combined = true;
                }
            }
            if !combined {
                break;
            }
        }
        transferred
    }

    /// Try the receiving container first so an item refused by a full bag stays in its slot.
    fn transfer_cargo(
        &mut self,
        from: Entity,
        at: usize,
        stack: ItemStack,
        receiving: impl FnOnce(&mut Self) -> Option<&mut Inventory>,
    ) -> bool {
        if !receiving(self).is_some_and(|bag| bag.receive(stack)) {
            return false;
        }
        self.take_from_bag(from, at);
        true
    }
}
