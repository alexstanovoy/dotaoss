//! Whether a seat may give an order now: the one set of rules a player's order meets as it is given, as its tick comes, and
//! as it is carried out. Nothing here changes the world.

use dotaoss_core::control::{Act, ActionControl};
use dotaoss_core::heroes::skywrath_mage::data::SKYWRATH_MAGE_ARCANE_BOLT_V;
use dotaoss_core::{AllyUse, ItemDef, ItemTarget, item_def};
use dotaoss_proto::{
    Aim, Cheat, Order, PutTarget, QueueMode, RejectReason, SeatOrder, SlotId, TakeTarget, Target,
};

use crate::game::{BookSlot, Entity, ResolvedOrder, Seat, World, WorldOrder, in_stash, wire_id};

#[derive(Clone, Copy)]
struct CastAimFlags {
    scepter_totem: bool,
    tricks_ally_cast: bool,
    scepter_eclipse: bool,
}

/// Transactions mutate storage immediately, beside the body's queued action.
/// Their validation and application must share the same ordered world state.
pub(crate) fn inventory_transaction(order: &WorldOrder) -> bool {
    matches!(
        order,
        WorldOrder::Unit(
            ResolvedOrder::Buy { .. }
                | ResolvedOrder::Sell { .. }
                | ResolvedOrder::Swap { .. }
                | ResolvedOrder::SwitchWard { .. }
                | ResolvedOrder::ToggleAuto { .. }
                | ResolvedOrder::ConsumeEdda { .. }
                | ResolvedOrder::Disassemble { .. }
                | ResolvedOrder::SetCombineLock { .. }
                | ResolvedOrder::CraftNeutral { .. }
        ) | WorldOrder::Seat(SeatOrder::EjectFromStash { .. })
    )
}

/// Inventory-dependent actions validate against the same ordered state as
/// storage transactions; reading an item or its bonuses is not an exception.
/// A buyback is one: its cost and the gold for it are what the sales and
/// purchases given before it on the same tick leave. `CraftNeutral` depends
/// only on the neutral knob, clock, Madstone, and offer (not the 6-slot bag
/// or gold), so it validates at the door in [`World::check_incoming_order`].
pub(crate) fn inventory_dependent(order: &WorldOrder) -> bool {
    !matches!(order, WorldOrder::Unit(ResolvedOrder::CraftNeutral { .. }))
        && (inventory_transaction(order)
            || matches!(
                order,
                WorldOrder::Unit(
                    ResolvedOrder::Use { .. }
                        | ResolvedOrder::Put { .. }
                        | ResolvedOrder::Take { .. }
                        | ResolvedOrder::Cast { .. }
                ) | WorldOrder::Seat(SeatOrder::Buyback)
            ))
}

impl World {
    /// Admission cannot read an inventory that preceding transactions have
    /// yet to change. Check authority for dependent requests here;
    /// [`Self::advance_checked`] rechecks every player request, including
    /// cooldowns and queue capacity, against the state left by its predecessors.
    pub(crate) fn check_incoming_order(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &WorldOrder,
        queue: QueueMode,
        has_pending_inventory_tx: bool,
    ) -> Result<(), RejectReason> {
        let slot = self.acting_seat(slot, named, order);
        if !has_pending_inventory_tx || !inventory_dependent(order) {
            return self.check_world_order_inner(slot, named, order, queue, false);
        }
        if let WorldOrder::Seat(SeatOrder::EjectFromStash { slot: item_slot }) = order {
            self.stash_ejection_seat(slot, usize::from(item_slot.index()))?;
            return Ok(());
        }
        if let WorldOrder::Seat(SeatOrder::Buyback) = order {
            self.seat(slot).ok_or(RejectReason::HeroDead)?;
            return Ok(());
        }
        self.resolve_order_body(slot, named)?;
        if let WorldOrder::Unit(ResolvedOrder::Use {
            slot: item_slot, ..
        }) = order
        {
            let at = usize::from(item_slot.index());
            if !dotaoss_core::valid_item_slot(at) || in_stash(at) {
                return Err(RejectReason::WrongTargetKind);
            }
            if dotaoss_core::in_neutral(at) && !self.neutral_crafting.enabled {
                return Err(RejectReason::NeutralItemsDisabled);
            }
        }
        Ok(())
    }

    /// Whether a seat may issue a unit order right now.
    ///
    /// A seat with no body standing may order nothing, and a target it cannot
    /// see may as well not exist. Everything else is allowed to be asked for,
    /// whether or not it can be carried out.
    pub fn validate_order(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &Order,
    ) -> Result<(), RejectReason> {
        let resolved = ResolvedOrder::from_hud(*order);
        self.validate_unit_order_inner(slot, named, &resolved, true)
    }

    /// Whether a seat may issue a seat-level order (`Glyph`, `Buyback`, `Scan`, `EjectFromStash`).
    pub fn validate_seat_order(&self, slot: SlotId, order: SeatOrder) -> Result<(), RejectReason> {
        match order {
            SeatOrder::Glyph => self.check_glyph(slot),
            SeatOrder::Buyback => self.check_buyback(slot),
            SeatOrder::Scan { .. } => self.check_scan(slot),
            SeatOrder::EjectFromStash { slot: item_slot } => {
                self.stashed_item_for_ejection(slot, usize::from(item_slot.index()))?;
                Ok(())
            }
        }
    }

    /// Whether a seat may execute `cheat` right now.
    pub fn validate_cheat(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        cheat: &Cheat,
    ) -> Result<(), RejectReason> {
        let Some(seat) = self.seat(slot) else {
            return Err(RejectReason::HeroDead);
        };
        if self.for_dead_hero(slot, named) {
            return self.check_cheat(slot, None, cheat);
        }
        if named.is_none()
            && let Some(hero) = seat.unit.filter(|&hero| self.specialist_substituted(hero))
        {
            return self.check_cheat(slot, Some(hero), cheat);
        }
        let unit = self.resolve_order_body(slot, named)?;
        self.check_cheat(slot, Some(unit), cheat)
    }

    pub(in crate::game) fn validate_resolved_unit_order(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &ResolvedOrder,
    ) -> Result<(), RejectReason> {
        self.validate_unit_order_inner(slot, named, order, false)
    }

    fn validate_world_order_inner(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &WorldOrder,
        from_view: bool,
    ) -> Result<(), RejectReason> {
        match order {
            WorldOrder::Seat(seat_order) => self.validate_seat_order(slot, *seat_order),
            WorldOrder::Cheat(cheat) => self.validate_cheat(slot, named, cheat),
            WorldOrder::Unit(unit_order) => {
                self.validate_unit_order_inner(slot, named, unit_order, from_view)
            }
        }
    }

    fn validate_unit_order_inner(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &ResolvedOrder,
        from_view: bool,
    ) -> Result<(), RejectReason> {
        let slot = self.acting_unit_seat(slot, named);
        let Some(seat) = self.seat(slot) else {
            return Err(RejectReason::HeroDead);
        };
        if self.for_dead_hero(slot, named) {
            let resolved = self.unit_order_while_down(seat, order, from_view)?;
            return self.check_unit_while_down(seat, &resolved);
        }
        let unit = self.resolve_order_body(slot, named)?;
        if !self.alive(unit) {
            return Err(RejectReason::HeroDead);
        }
        if self.locks_trance_commands(unit)
            && matches!(
                order,
                ResolvedOrder::Move { .. }
                    | ResolvedOrder::MoveDirection { .. }
                    | ResolvedOrder::Patrol { .. }
                    | ResolvedOrder::Attack { .. }
            )
        {
            return Err(RejectReason::Disabled);
        }
        let resolved;
        let order = if from_view {
            resolved = self
                .map_resolved_ability_order(unit, *order, true)
                .ok_or(RejectReason::EmptySlot)?;
            &resolved
        } else {
            order
        };
        self.check_live_order(unit, seat, order)
    }

    fn check_live_order(
        &self,
        unit: Entity,
        seat: &Seat,
        order: &ResolvedOrder,
    ) -> Result<(), RejectReason> {
        self.check_body_command(unit, order)?;
        match order {
            ResolvedOrder::Move { target } => {
                self.check_navigation(unit, seat, &target.to_target(), false)
            }
            ResolvedOrder::Attack { target } => {
                self.check_navigation(unit, seat, &target.to_target(), true)
            }
            ResolvedOrder::Cast { slot, target } => self.check_cast(unit, seat, *slot, target),
            ResolvedOrder::Buy { item } => {
                if *item == dotaoss_core::SHARD_ITEM && self.bear_druid(unit).is_some() {
                    self.check_buy_bear_shard(seat, unit)
                } else {
                    self.check_buy(seat, *item)
                }
            }
            ResolvedOrder::CraftNeutral {
                artifact,
                enchantment,
            } => self.check_craft_neutral(seat.slot, artifact.index(), enchantment.index()),
            ResolvedOrder::Sell { slot: named } => {
                self.check_sale(unit, seat, usize::from(named.index()))
            }
            ResolvedOrder::SwitchWard { slot: named } => {
                self.check_switch(unit, usize::from(named.index()))
            }
            ResolvedOrder::ToggleAuto { slot: named } => self.check_toggle_auto(unit, *named),
            ResolvedOrder::Disassemble { slot: named } => {
                self.disassembly_refusal(unit, seat, usize::from(named.index()))
            }
            ResolvedOrder::SetCombineLock { slot: named, .. } => {
                self.lock_refusal(unit, seat, usize::from(named.index()))
            }
            ResolvedOrder::Put {
                slot: named,
                target,
            } => self.check_put(unit, seat, usize::from(named.index()), target),
            ResolvedOrder::Take { target } => self.check_take(unit, seat, *target),
            ResolvedOrder::Swap { from, to } => self
                .swap_refusal(
                    unit,
                    seat,
                    usize::from(from.index()),
                    usize::from(to.index()),
                )
                .map_or(Ok(()), Err),
            ResolvedOrder::Use { slot, target } => {
                self.check_use(unit, seat, usize::from(slot.index()), target)
            }
            ResolvedOrder::ConsumeEdda { slot } => {
                self.check_consume_edda(unit, usize::from(slot.index()))
            }
            ResolvedOrder::ChooseUpgrade { upgrade, option } => self
                .upgrade_choice_refusal(unit, *upgrade, *option)
                .map(drop),
            ResolvedOrder::Patrol { .. } | ResolvedOrder::MoveDirection { .. } => Ok(()),
            _ if order.act() == Act::Learn => self.check_learning(unit, order),
            _ => Ok(()),
        }
    }

    fn check_navigation(
        &self,
        unit: Entity,
        seat: &Seat,
        target: &Target,
        attack: bool,
    ) -> Result<(), RejectReason> {
        if let Target::Unit(named) = *target {
            let mark = self.seen_by(seat, named)?;
            if attack && self.is_teammate_loot(unit, mark) {
                return Err(RejectReason::WrongTargetKind);
            }
            if let Some(slot) = self.interaction_at(unit, named) {
                return self.check_interaction(unit, seat, slot, target);
            }
        }
        Ok(())
    }

    fn check_learning(&self, unit: Entity, order: &ResolvedOrder) -> Result<(), RejectReason> {
        if self.kind.get(unit) == Some(&dotaoss_proto::UnitKind::Hero)
            && !self.seats.iter().any(|seat| seat.unit == Some(unit))
        {
            return Err(RejectReason::NotAHero);
        }
        match order {
            ResolvedOrder::Learn { slot } => self.check_learn(unit, *slot),
            ResolvedOrder::LearnTalent { talent } => {
                dotaoss_core::learning_refusal(self.can_learn_talent(unit, *talent))
            }
            ResolvedOrder::LearnAttributeBonus => {
                dotaoss_core::learning_refusal(self.can_learn_attribute_bonus(unit))
            }
            _ => Ok(()),
        }
    }

    fn check_body_command(&self, unit: Entity, order: &ResolvedOrder) -> Result<(), RejectReason> {
        let ignores_taunt = matches!(
            order,
            ResolvedOrder::Cast { slot, .. }
                if {
                    let id = self.ability_in(unit, *slot);
                    self.can_cast_overwhelming_odds_in_duel(unit, id)
                        || self.cast_ignores_disable(unit, id)
                }
        );
        let consume_in_infest = matches!(
            order,
            ResolvedOrder::Cast { slot, .. }
                if self.ability_in(unit, *slot) == dotaoss_proto::AbilityId::CONSUME
                    && self.is_infesting(unit)
        );
        let action = order.act();
        let taunt = ActionControl {
            taunted: self.command_locked(unit) && !ignores_taunt,
            ..ActionControl::default()
        };
        if !taunt.allows(action) {
            return Err(RejectReason::Disabled);
        }
        if matches!(
            action,
            Act::Walk | Act::Attack | Act::Cast | Act::Item | Act::Transfer
        ) && (self.astral_spirit_busy(unit)
            || (self.is_swallowed(unit) && !self.swallowed_can_exit(unit))
            || (self.is_infesting(unit) && !consume_in_infest))
        {
            return Err(RejectReason::Disabled);
        }
        Ok(())
    }

    fn check_learn(&self, unit: Entity, slot: BookSlot) -> Result<(), RejectReason> {
        let index = usize::from(slot.index());
        let Some(book) = self.abilities.get(unit) else {
            return Err(RejectReason::EmptySlot);
        };
        let Some(held) = book.slot(index) else {
            return Err(RejectReason::EmptySlot);
        };
        if held.id == dotaoss_proto::AbilityId::SONG_OF_THE_SIREN_CANCEL {
            return Err(RejectReason::CannotLearn);
        }
        let explicit = book
            .explicit_hud()
            .is_some_and(|hud| hud.contains(&Some(slot.index())));
        if dotaoss_core::ability_def(held.id).is_none_or(|def| def.hidden && !explicit) {
            return Err(RejectReason::EmptySlot);
        }
        let level = self.level.get(unit).map_or(1, |level| level.0);
        let can_learn = self.may_learn_directly(unit) && book.can_raise(index, level);
        dotaoss_core::learning_refusal(can_learn)
    }

    /// Whether a seat may issue a unit order, queued or not: as
    /// [`World::validate_order`], and a queued order needs room in its
    /// unit's queue.
    pub fn check_order(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &Order,
        queue: QueueMode,
    ) -> Result<(), RejectReason> {
        let world_order = WorldOrder::from_hud(*order);
        self.check_world_order_inner(slot, named, &world_order, queue, true)
    }

    pub(in crate::game) fn check_world_order_inner(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &WorldOrder,
        queue: QueueMode,
        from_view: bool,
    ) -> Result<(), RejectReason> {
        self.validate_world_order_inner(slot, named, order, from_view)?;
        let slot = self.acting_seat(slot, named, order);
        let full = queue == QueueMode::Append
            && order.queues()
            && self
                .driven_by(slot, named)
                .and_then(|unit| self.queue.get(unit))
                .is_some_and(crate::game::OrderQueue::is_full);
        if full {
            return Err(RejectReason::QueueFull);
        }
        Ok(())
    }

    /// Whether a seat may buy an item: one that exists, with gold enough
    /// for what it lacks of it, room for what it buys, and some left on its
    /// side's shelf.
    fn check_buy(&self, seat: &Seat, item: dotaoss_proto::ItemId) -> Result<(), RejectReason> {
        if self.catalogue.sold(item).is_none() {
            return Err(RejectReason::UnknownItem);
        }
        if self.upgrade_purchase_restricted(seat, item) {
            return Err(RejectReason::ItemRestricted);
        }
        let plan = self
            .purchase_plan(seat.slot, item)
            .ok_or(RejectReason::HeroDead)?;
        if seat.gold < plan.cost {
            return Err(RejectReason::NotEnoughGold);
        }
        plan.berths.map(|_| ())?;
        if !self.purchase_in_stock(seat.team, &plan.parts) {
            return Err(RejectReason::OutOfStock);
        }
        Ok(())
    }

    /// Whether a unit with a bag may take a seen item off the ground.
    fn check_take(
        &self,
        unit: Entity,
        seat: &Seat,
        target: TakeTarget,
    ) -> Result<(), RejectReason> {
        let mark = self.seen_by(seat, target.entity())?;
        dotaoss_core::take_refusal(
            self.rune.contains(mark),
            self.is_non_illusion_hero(unit),
            self.loot
                .get(mark)
                .is_some_and(|loot| self.may_receive_item(unit, loot.0.id)),
        )
    }

    /// Whether a unit may cast the ability in one of its slots at a target
    /// right now.
    fn check_cast(
        &self,
        unit: Entity,
        seat: &Seat,
        slot: BookSlot,
        target: &Target,
    ) -> Result<(), RejectReason> {
        if self.selects_escape_box(*target)
            && let Target::Unit(id) = *target
        {
            self.seen_by(seat, id)?;
            return Err(RejectReason::WrongTargetKind);
        }
        let ability = self.slot_ability(unit, slot)?;
        let explicit = self
            .abilities
            .get(unit)
            .and_then(|book| book.explicit_hud())
            .is_some_and(|hud| hud.contains(&Some(slot.index())));
        let def = dotaoss_core::ability_def(ability.id)
            .filter(|def| {
                (!def.hidden
                    || explicit
                    || ability.id == dotaoss_proto::AbilityId::SONG_OF_THE_SIREN_CANCEL
                    || ability.id == dotaoss_proto::AbilityId::COURIER_TRANSFER_TO_OTHER
                    || self.native_upgrade_slot_shown(unit, &ability, true) == Some(true))
                    && self.ability_slot_available(unit, ability)
            })
            .ok_or(RejectReason::EmptySlot)?;
        if matches!(
            ability.id,
            dotaoss_proto::AbilityId::BOULDER_SMASH
                | dotaoss_proto::AbilityId::GEOMAGNETIC_GRIP
                | dotaoss_proto::AbilityId::PETRIFY
                | dotaoss_proto::AbilityId::STONE_FORM_SELF_CAST
        ) {
            return self.check_hero_target_cast(unit, seat, ability, def, *target);
        }
        self.cast_refusal(unit, seat, ability, def, target)
    }

    fn check_hero_target_cast(
        &self,
        unit: Entity,
        seat: &Seat,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
        target: Target,
    ) -> Result<(), RejectReason> {
        if let Some(reason) = self.cast_order_refusal(unit, ability, def) {
            return Err(reason);
        }
        if let Target::Unit(id) = target {
            self.seen_by(seat, id)?;
        }
        let allowed = if ability.id == dotaoss_proto::AbilityId::STONE_FORM_SELF_CAST {
            self.familiar_stone_form_aim(unit, target).is_some()
        } else {
            self.earth_spirit_target_allowed(unit, ability.id, target)
        };
        if !allowed {
            return Err(RejectReason::WrongTargetKind);
        }
        if self.short_of_mana_for_cast(unit, ability) {
            return Err(RejectReason::NotEnoughMana);
        }
        Ok(())
    }

    /// Whether a unit may cast the hidden ability of the map objective an
    /// order at it names, as a cast of it would be taken.
    fn check_interaction(
        &self,
        unit: Entity,
        seat: &Seat,
        slot: BookSlot,
        target: &Target,
    ) -> Result<(), RejectReason> {
        let ability = self.slot_ability(unit, slot)?;
        let def = dotaoss_core::ability_def(ability.id).ok_or(RejectReason::EmptySlot)?;
        let control = self.order_control(unit);
        if !control.allows(Act::Interact)
            || ((ability.id == dotaoss_proto::AbilityId::TWIN_GATE_WARP
                || slot == crate::game::FIENDS_GATE_SLOT)
                && !control.allows_teleport())
        {
            return Err(RejectReason::Disabled);
        }
        if slot == crate::game::FIENDS_GATE_SLOT {
            return self
                .cast_order_refusal(unit, ability, def)
                .map_or(Ok(()), Err);
        }
        self.cast_refusal(unit, seat, ability, def, target)
    }

    fn check_keen_teleport_cast(
        &self,
        unit: Entity,
        seat: &Seat,
        ability: crate::game::AbilityState,
        target: &Target,
    ) -> Result<(), RejectReason> {
        if let Target::Unit(mark) = target {
            self.seen_by(seat, *mark)?;
        }
        if !self.keen_cast_has_destination(unit, ability.level, *target) {
            return Err(RejectReason::WrongTargetKind);
        }
        if self.short_of_mana_for_cast(unit, ability) {
            Err(RejectReason::NotEnoughMana)
        } else {
            Ok(())
        }
    }

    /// What a cast of a held ability at a target is refused for right now:
    /// what bars it whatever it is aimed at ([`World::cast_order_refusal`]), a
    /// target it may not be aimed at, and too little mana.
    fn cast_refusal(
        &self,
        unit: Entity,
        seat: &Seat,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
        target: &Target,
    ) -> Result<(), RejectReason> {
        if let Some(reason) = self.cast_order_refusal(unit, ability, def) {
            return Err(reason);
        }
        if let Some(res) = self.check_cast_shortcuts(unit, seat, ability, target) {
            return res;
        }
        let targeting = self.targeting(unit, def, ability.auto_cast);
        let (adjusted, flags) = self.check_cast_aim(unit, seat, ability, &targeting, target)?;
        if let Target::Unit(target_id)
        | Target::VectorUnit {
            unit: target_id, ..
        } = adjusted
        {
            if flags.scepter_totem {
                return self.check_cast_mana(unit, ability);
            }
            self.check_cast_unit_target(unit, seat, ability, &targeting, target_id, flags)?;
        }
        self.check_cast_mana(unit, ability)
    }

    fn check_cast_mana(
        &self,
        unit: Entity,
        ability: crate::game::AbilityState,
    ) -> Result<(), RejectReason> {
        if self.short_of_mana_for_cast(unit, ability) {
            Err(RejectReason::NotEnoughMana)
        } else {
            Ok(())
        }
    }

    fn check_cast_shortcuts(
        &self,
        unit: Entity,
        seat: &Seat,
        ability: crate::game::AbilityState,
        target: &Target,
    ) -> Option<Result<(), RejectReason>> {
        if dotaoss_core::relocate_fountain_target(ability.id, target, wire_id(unit)) {
            return Some(self.check_cast_mana(unit, ability));
        }
        if ability.id == dotaoss_proto::AbilityId::REINCARNATION {
            if !matches!(target, Target::None)
                && !matches!(target, Target::Unit(id) if *id == wire_id(unit))
            {
                return Some(Err(RejectReason::WrongTargetKind));
            }
            return Some(self.check_cast_mana(unit, ability));
        }
        if ability.id == dotaoss_proto::AbilityId::DARK_PORTAL
            && matches!(target, Target::Unit(id) if *id == wire_id(unit))
        {
            return Some(self.check_cast_mana(unit, ability));
        }
        if ability.id == dotaoss_proto::AbilityId::KEEN_TELEPORT {
            return Some(self.check_keen_teleport_cast(unit, seat, ability, target));
        }
        if ability.id == dotaoss_proto::AbilityId::SUPERNOVA
            && let Target::Unit(id) = target
        {
            if !self.has_scepter(unit) {
                return Some(Err(RejectReason::WrongTargetKind));
            }
            let ally = match self.seen_by(seat, *id) {
                Ok(ally) => ally,
                Err(reason) => return Some(Err(reason)),
            };
            if !self.supernova_ally_target(unit, ally) {
                return Some(Err(RejectReason::WrongTargetKind));
            }
            return Some(self.check_cast_mana(unit, ability));
        }
        None
    }

    fn check_cast_aim(
        &self,
        unit: Entity,
        seat: &Seat,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
        target: &Target,
    ) -> Result<(Target, CastAimFlags), RejectReason> {
        use dotaoss_proto::AbilityId as Ab;
        let scepter = self.has_scepter(unit);
        let id = ability.id;
        let scepter_totem = id == Ab::ENCHANT_TOTEM && scepter;
        if scepter_totem {
            match target {
                // The leap is what a root bars; the totem in place goes off under one.
                Target::Pos(_) if !self.order_control(unit).allows_teleport() => {
                    return Err(RejectReason::Disabled);
                }
                Target::Pos(_) => {}
                _ if *target == Target::Unit(wire_id(unit)) => {}
                _ => return Err(RejectReason::WrongTargetKind),
            }
        }
        let tricks_ally_cast =
            id == Ab::TRICKS_OF_THE_TRADE && scepter && matches!(target, Target::Unit(_));
        let scepter_eclipse = id == Ab::ECLIPSE && scepter;
        let adjusted = self.ability_cast_target(unit, id, *target);
        let allowed = scepter_totem
            || (id == Ab::DEAD_SHOT
                && matches!(target, Target::Pos(p) if self
                    .known_world(seat.team)
                    .nearest_known_tree(*p, dotaoss_core::rules::units(150))
                    .is_some()))
            || (id == Ab::GRAPPLING_CLAW
                && self.grappling_claw_tree_target(unit, *target).is_some())
            || dotaoss_core::ability_aimed_right(def, &adjusted);
        if !allowed {
            return Err(RejectReason::WrongTargetKind);
        }
        if id == Ab::TREE_DANCE && self.tree_dance_target(unit, adjusted).is_none() {
            return Err(RejectReason::UnknownTarget);
        }
        Ok((
            adjusted,
            CastAimFlags {
                scepter_totem,
                tricks_ally_cast,
                scepter_eclipse,
            },
        ))
    }

    fn check_cast_unit_target(
        &self,
        unit: Entity,
        seat: &Seat,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
        target: dotaoss_proto::EntityId,
        flags: CastAimFlags,
    ) -> Result<(), RejectReason> {
        let mark = self.seen_by(seat, target).or_else(|reason| {
            self.of_wire(target)
                .filter(|&mark| self.knows_disrupted_target(unit, ability.id, mark))
                .ok_or(reason)
        })?;
        if self.rune.contains(mark) {
            let allowed = def.behavior.has(dotaoss_core::Behavior::RUNE_TARGET)
                && !(ability.id == dotaoss_proto::AbilityId::SPIRIT_BEAR_FETCH
                    && self.rune_is_dragged(mark));
            return allowed.then_some(()).ok_or(RejectReason::WrongTargetKind);
        }
        if self
            .persuasion_dismissal_target(unit, ability.id, Target::Unit(target))
            .is_some()
        {
            return (!self.persuasion_dismissal_locked(unit, mark))
                .then_some(())
                .ok_or(RejectReason::Disabled);
        }
        if let Some(reason) = self.cast_target_refusal(unit, def, mark) {
            return Err(reason);
        }
        if dotaoss_core::cast_unit_refusal(ability.id, mark == unit, false, Default::default())
            .is_some()
            || (ability.id == dotaoss_proto::AbilityId::STATIC_LINK
                && self.static_link_target(unit) == Some(mark))
        {
            return Err(RejectReason::WrongTargetKind);
        }
        if ability.id == dotaoss_proto::AbilityId::SPIRIT_BEAR_FETCH
            && (mark == unit
                || Some(mark) == self.bear_druid(unit)
                || self.kind.get(mark).is_some_and(|&kind| {
                    matches!(
                        kind,
                        dotaoss_proto::UnitKind::Roshan | dotaoss_proto::UnitKind::Tormentor
                    )
                }))
        {
            return Err(RejectReason::WrongTargetKind);
        }
        if ability.id == dotaoss_proto::AbilityId::DOOM
            && ((mark == unit && !self.has_scepter(unit))
                || (mark != unit && self.team.get(mark) == self.team.get(unit)))
        {
            return Err(RejectReason::WrongTargetKind);
        }
        if (ability.id == dotaoss_proto::AbilityId::SPROUT
            && self.def.get(mark).is_some_and(|def| def.0.ancient))
            || (flags.tricks_ally_cast && mark == unit)
            || (mark != unit
                && self.team.get(mark) == Some(&seat.team)
                && self.blocks_ally_targeting(mark))
        {
            return Err(RejectReason::WrongTargetKind);
        }
        self.check_cast_unit_team_and_aim(unit, seat, ability, def, mark, flags)
    }

    fn check_cast_unit_team_and_aim(
        &self,
        unit: Entity,
        seat: &Seat,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
        mark: Entity,
        flags: CastAimFlags,
    ) -> Result<(), RejectReason> {
        if (matches!(
            ability.id,
            dotaoss_proto::AbilityId::FROST_SHIELD | dotaoss_proto::AbilityId::DEATH_CHARGE
        ) && !self.valid_lich_friendly_target(unit, ability.id, mark))
            || (matches!(
                ability.id,
                dotaoss_proto::AbilityId::BLOODLUST | dotaoss_proto::AbilityId::FIRE_SHIELD
            ) && !self.valid_ogre_friendly_target(unit, ability.id, mark))
            || (ability.id == dotaoss_proto::AbilityId::DEATH_PACT
                && !self.valid_death_pact_target(
                    unit,
                    mark,
                    usize::from(ability.level.saturating_sub(1)),
                ))
        {
            return Err(RejectReason::WrongTargetKind);
        }
        if flags.tricks_ally_cast || flags.scepter_eclipse {
            let is_ally = self.team.get(mark) == Some(&seat.team);
            let ok_kind = self.kind.get(mark).is_some_and(|&k| {
                if flags.scepter_eclipse {
                    dotaoss_core::TargetFilter::HEROES_AND_BASIC.takes(k, true)
                } else {
                    def.targets.takes(k, true)
                }
            });
            return if is_ally && ok_kind {
                Ok(())
            } else {
                Err(RejectReason::WrongTargetKind)
            };
        }
        if self.can_swallow_ally(unit, ability.id, mark)
            || self.can_frostbite_own_clone(unit, ability.id, mark)
            || self.can_target_own_ice_spire(unit, ability.id, mark)
            || self.can_target_nether_ward(unit, ability.id, mark)
            || self.can_shackle_ward(unit, ability.id, mark)
            || (ability.id == dotaoss_proto::AbilityId::DEATH_PACT && self.is_skeleton_archer(mark))
            || (ability.id == dotaoss_proto::AbilityId::ENCHANT
                && self.team.get(mark) == self.team.get(unit)
                && self.enchant_target_eligible(
                    unit,
                    mark,
                    usize::from(ability.level.saturating_sub(1)),
                ))
            || (self.drafted_kits.enabled
                && ability.id == dotaoss_proto::AbilityId::POOF
                && self.ad_poof_target(unit, mark))
        {
            return Ok(());
        }
        if def.at_an_enemy
            && !self.hostile_spell_target(unit, ability.id, mark)
            && !(self.foes(unit, mark) && self.can_target_disrupted(ability.id, mark))
        {
            return Err(RejectReason::WrongTargetKind);
        }
        self.check_cast_unit_aimable(unit, ability, def, mark)
    }

    fn check_cast_unit_aimable(
        &self,
        unit: Entity,
        ability: crate::game::AbilityState,
        def: &dotaoss_core::AbilityDef,
        mark: Entity,
    ) -> Result<(), RejectReason> {
        let takes_kind = self
            .effective_target_kind(mark)
            .is_some_and(|k| def.targets.takes(k, false));
        let shard_poison_attack = ability.id == dotaoss_proto::AbilityId::POISON_ATTACK
            && self.has_shard(unit)
            && !self.is_escape_boxed(mark)
            && self
                .kind
                .get(mark)
                .is_some_and(|&k| dotaoss_core::kind_def(k).structure);
        let bypass = shard_poison_attack
            || (takes_kind
                && ability.id == dotaoss_proto::AbilityId::ARCANE_BOLT
                && self.lv_int(unit, &SKYWRATH_MAGE_ARCANE_BOLT_V.pierce_spell_immunity, 0) > 0);
        if !bypass && !self.aimable(unit, def, mark) {
            return Err(RejectReason::WrongTargetKind);
        }
        Ok(())
    }

    /// Whether an ability slot supports autocast / alt-cast toggling.
    fn check_toggle_auto(&self, unit: Entity, slot: BookSlot) -> Result<(), RejectReason> {
        let reel_in = self.ensnare_reel_in_slot(unit, usize::from(slot.index()));
        let resolved = reel_in.map_or(slot, |index| BookSlot::new(index as u8));
        let ability = self.slot_ability(unit, resolved)?;
        let def = dotaoss_core::ability_def(ability.id).ok_or(RejectReason::EmptySlot)?;
        if dotaoss_core::ability_alt_cast(def, Some(self.effective_upgrades_of(unit))) != Some(true)
            || (ability.id == dotaoss_proto::AbilityId::SHADOW_POISON && !self.drafted_kits.enabled)
            || ability.level == 0
        {
            return Err(RejectReason::NotCastable);
        }
        self.toggle_refusal(unit, &ability).map_or(Ok(()), Err)
    }

    /// Whether a bag slot holds the Ward Dispenser an order would switch.
    fn check_switch(&self, unit: Entity, at: usize) -> Result<(), RejectReason> {
        let held = self
            .inventory
            .get(unit)
            .and_then(|bag| bag.slot(at).copied().flatten());
        dotaoss_core::switch_refusal(at, held.map(|held| held.id), self.copied_inventory(unit))?;
        self.action_control(unit)
            .allows(Act::Item)
            .then_some(())
            .ok_or(RejectReason::Disabled)
    }

    /// Whether a seat may sell or mark what one of its slots holds. Away
    /// from the shop the order marks rather than sells, so only a stack
    /// that is not the seat's own is refused.
    fn check_sale(&self, unit: Entity, seat: &Seat, at: usize) -> Result<(), RejectReason> {
        if at == dotaoss_proto::NEUTRAL_SLOT {
            return Err(RejectReason::ItemRestricted);
        }
        let stack = self.stack_at(unit, seat, at);
        let at_shop = self.at_any_shop(unit)
            || (seat.dead() && stack.is_some_and(|s| !seat.unsellable_while_down(&s)));
        let held = stack.map(|stack| dotaoss_core::OrderItemFacts {
            fresh: self.sells_fresh(&stack),
            ..stack.into()
        });
        dotaoss_core::sale_refusal(at, self.copied_inventory(unit), held, seat.slot, at_shop)?;
        if (in_stash(at) || at_shop)
            && stack.is_some_and(|stack| seat.unsellable_while_down(&stack))
        {
            return Err(RejectReason::HeroDead);
        }
        Ok(())
    }

    /// What a seat whose hero lies dead may still do: buy into its inventory
    /// and overflow stash, swap its carried slots, and sell back what it bought
    /// since the hero fell ("Items cannot be sold while
    /// dead, unless they were purchased during that death", against buyback
    /// abuse). Anything else waits for the hero.
    fn check_unit_while_down(
        &self,
        seat: &Seat,
        order: &ResolvedOrder,
    ) -> Result<(), RejectReason> {
        match order {
            ResolvedOrder::Buy { item } => self.check_buy(seat, *item),
            ResolvedOrder::CraftNeutral {
                artifact,
                enchantment,
            } => self.check_craft_neutral(seat.slot, artifact.index(), enchantment.index()),
            // The hero lies at no shop: its own slots alone.
            ResolvedOrder::Swap { from, to } => {
                let hero = seat.unit.ok_or(RejectReason::HeroDead)?;
                let (from, to) = (usize::from(from.index()), usize::from(to.index()));
                self.swap_refusal(hero, seat, from, to).map_or(Ok(()), Err)
            }
            ResolvedOrder::Sell { slot } => self
                .sale_while_down(seat, usize::from(slot.index()))
                .map(|_| ()),
            ResolvedOrder::Disassemble { slot } => {
                let hero = seat.unit.ok_or(RejectReason::HeroDead)?;
                self.disassembly_refusal(hero, seat, usize::from(slot.index()))
            }
            ResolvedOrder::SetCombineLock { slot, .. } => {
                let hero = seat.unit.ok_or(RejectReason::HeroDead)?;
                self.lock_refusal(hero, seat, usize::from(slot.index()))
            }
            ResolvedOrder::Learn { slot } => {
                let unit = seat.unit.ok_or(RejectReason::HeroDead)?;
                dotaoss_core::learning_refusal(
                    self.abilities
                        .get(unit)
                        .is_some_and(|book| book.can_raise(usize::from(slot.index()), seat.level)),
                )
            }
            _ if order.act() == Act::Learn => {
                self.check_learning(seat.unit.ok_or(RejectReason::HeroDead)?, order)
            }
            _ => Err(RejectReason::HeroDead),
        }
    }

    fn unit_order_while_down(
        &self,
        seat: &Seat,
        order: &ResolvedOrder,
        from_view: bool,
    ) -> Result<ResolvedOrder, RejectReason> {
        if !(ActionControl {
            dead: true,
            ..ActionControl::default()
        })
        .allows(order.act())
        {
            return Err(RejectReason::HeroDead);
        }
        if from_view && order.act() == Act::Learn {
            let unit = seat.unit.ok_or(RejectReason::HeroDead)?;
            self.map_resolved_ability_order(unit, *order, true)
                .ok_or(RejectReason::EmptySlot)
        } else {
            Ok(*order)
        }
    }

    pub(in crate::game) fn order_while_down(
        &self,
        seat: &Seat,
        order: &WorldOrder,
        from_view: bool,
    ) -> Result<WorldOrder, RejectReason> {
        match order {
            WorldOrder::Cheat(cheat) => Ok(WorldOrder::Cheat(cheat.clone())),
            WorldOrder::Seat(seat_order) => Ok(WorldOrder::Seat(*seat_order)),
            WorldOrder::Unit(unit_order) => self
                .unit_order_while_down(seat, unit_order, from_view)
                .map(WorldOrder::Unit),
        }
    }

    /// An inventory or stash slot a seat whose hero lies dead may sell from: one holding
    /// a stack of its own bought since the hero fell (Dota: "Items cannot be
    /// sold while dead, unless they were purchased during that death").
    pub(crate) fn sale_while_down(&self, seat: &Seat, at: usize) -> Result<usize, RejectReason> {
        let hero = seat.unit.ok_or(RejectReason::HeroDead)?;
        self.check_sale(hero, seat, at)?;
        let held = self
            .stack_at(hero, seat, at)
            .ok_or(RejectReason::EmptySlot)?;
        if seat.unsellable_while_down(&held) {
            return Err(RejectReason::HeroDead);
        }
        Ok(at)
    }

    /// Whether a unit may lay what a bag slot holds on open ground, underfoot
    /// or into a seen ally's bag.
    fn check_put(
        &self,
        unit: Entity,
        seat: &Seat,
        at: usize,
        target: &PutTarget,
    ) -> Result<(), RejectReason> {
        if at == dotaoss_proto::NEUTRAL_SLOT {
            return Err(RejectReason::ItemRestricted);
        }
        let held = self.held_in_bag(unit, at);
        dotaoss_core::put_item_refusal(at, self.copied_inventory(unit), held.map(Into::into))?;
        match target {
            PutTarget::None => Ok(()),
            PutTarget::Pos(pos) => self
                .known_world(seat.team)
                .stands_clear_known(*pos)
                .then_some(())
                .ok_or(RejectReason::ClosedGround),
            PutTarget::Unit(target) => {
                let to = self.seen_by(seat, *target)?;
                dotaoss_core::put_recipient_refusal(
                    to == unit,
                    self.team.get(to) == Some(&seat.team),
                    held.is_some_and(|held| self.may_receive_stack(to, &held)),
                )
            }
        }
    }

    /// Whether a unit may use the item in one of its inventory slots at a
    /// target right now.
    fn check_use(
        &self,
        unit: Entity,
        seat: &Seat,
        at: usize,
        target: &Target,
    ) -> Result<(), RejectReason> {
        if !dotaoss_core::valid_item_slot(at) || in_stash(at) {
            return Err(RejectReason::WrongTargetKind);
        }
        if dotaoss_core::in_neutral(at) && !self.neutral_crafting.enabled {
            return Err(RejectReason::NeutralItemsDisabled);
        }
        let stack = self
            .inventory
            .get(unit)
            .and_then(|bag| bag.usable_stack(at))
            .copied()
            .ok_or(RejectReason::EmptySlot)?;
        let def = item_def(stack.id).ok_or(RejectReason::EmptySlot)?;
        if !dotaoss_core::can_use_item_slot(at, def) {
            return Err(RejectReason::WrongTargetKind);
        }
        // Alchemist Greevil's Greed Scepter Synth: Aghanim's Scepter can be targeted onto an
        // allied hero who doesn't already hold Scepter Blessing.
        if stack.id == dotaoss_core::SCEPTER_ITEM
            && !crate::game::item_muted_for_foreign_owner(self.owner.get(unit).copied(), &stack)
            && let Target::Unit(id) = target
        {
            let mark = self.seen_by(seat, *id)?;
            if self.can_gift_scepter(unit, mark) {
                if !self.order_control(unit).allows(Act::Item) {
                    return Err(RejectReason::Disabled);
                }
                return Ok(());
            }
        }
        self.check_item_use(unit, seat, &stack, def, target)
    }

    fn check_item_use(
        &self,
        unit: Entity,
        seat: &Seat,
        stack: &crate::game::ItemStack,
        def: &ItemDef,
        target: &Target,
    ) -> Result<(), RejectReason> {
        let aim = self.usable(unit, stack, def)?;
        // What is given away waits for nothing and costs nothing; what lands on an ally is a use.
        let ally = self.ally_use_on(unit, def, target);
        let gives = ally.is_some_and(|ally| matches!(ally, AllyUse::Give { .. }));
        self.ready(unit, stack, def, gives)?;
        self.check_item_target(unit, seat, def, target, aim, ally)?;
        if !gives && self.short_of_mana_for(unit, stack.id) {
            return Err(RejectReason::NotEnoughMana);
        }
        // A channel is no bar: the order breaks it off or waits for it, as in Dota.
        let control = self.order_control(unit);
        if !control.allows(Act::Item)
            || (def.behavior.has(dotaoss_core::Behavior::ROOT_DISABLES)
                && !control.allows_teleport())
        {
            return Err(RejectReason::Disabled);
        }
        if def.mana_deficit && !self.can_replenish_mana(unit, *target) {
            return Err(RejectReason::NotReady);
        }
        if aim == dotaoss_proto::Aim::Building
            && def.scroll().is_none_or(|scroll| {
                self.scroll_destination_known(seat.team, unit, *target, scroll)
                    .is_none()
            })
        {
            return Err(RejectReason::WrongTargetKind);
        }
        Ok(())
    }

    fn check_item_target(
        &self,
        unit: Entity,
        seat: &Seat,
        def: &ItemDef,
        target: &Target,
        aim: Aim,
        ally: Option<AllyUse>,
    ) -> Result<(), RejectReason> {
        let allied_mend = def.is_allied_unit_mend();
        // What the side cannot see is refused as a dead target, whatever it is aimed for.
        if (ally.is_some() || allied_mend)
            && let Target::Unit(id) = target
        {
            self.seen_by(seat, *id)?;
        }
        let aimed = if def.id == dotaoss_proto::ItemId::CHAINMAIL {
            *target == Target::Unit(wire_id(unit))
        } else {
            match dotaoss_core::item_target(def, ally) {
                ItemTarget::AlliedCombatant => {
                    matches!(target, Target::Unit(id) if self.takes_allied_mend(seat, *id))
                }
                ItemTarget::Ally(ally) => {
                    matches!(target, Target::Unit(id) if self.takes_ally_use(unit, seat, *id, ally))
                }
                ItemTarget::OwnPools => {
                    matches!(target, Target::None) || *target == Target::Unit(wire_id(unit))
                }
                ItemTarget::Shape => {
                    dotaoss_core::item_aimed_right(def, aim, target)
                        && self.item_reaches(seat, def, target)
                }
            }
        };
        if !aimed {
            return Err(RejectReason::WrongTargetKind);
        }
        if let Target::Unit(target) | Target::VectorUnit { unit: target, .. } = target {
            let mark = self.seen_by(seat, *target)?;
            if mark != unit
                && self.team.get(mark) == Some(&seat.team)
                && self.blocks_ally_targeting(mark)
            {
                return Err(RejectReason::WrongTargetKind);
            }
            // What is given away is no cast at the unit: only a use is admitted by its data.
            if !matches!(ally, Some(AllyUse::Give { .. }))
                && let Some(reason) = self.item_target_refusal(unit, def, mark)
            {
                return Err(reason);
            }
        }
        Ok(())
    }

    /// Whether a use aimed by its shape reaches the kind of unit it names, as far as the side sees.
    fn item_reaches(&self, seat: &Seat, def: &ItemDef, target: &Target) -> bool {
        let Target::Unit(id) = target else {
            return true;
        };
        self.seen_by(seat, *id).map_or(true, |mark| {
            self.kind
                .get(mark)
                .is_none_or(|kind| dotaoss_core::item_reaches_kind(def.id, *kind))
        })
    }

    /// What a use of `def` aimed at `target` does for an ally, when the target is another unit
    /// and the item has something to do for one.
    pub(crate) fn ally_use_on(
        &self,
        unit: Entity,
        def: &ItemDef,
        target: &Target,
    ) -> Option<AllyUse> {
        match (def.ally, target) {
            (Some(ally), Target::Unit(id)) if *id != crate::game::wire_id(unit) => Some(ally),
            _ => None,
        }
    }

    /// Whether a seen unit is one an ally use of this kind may be aimed at: another unit of the
    /// user's side, a hero for an effect and any unit with a bag for a give.
    fn takes_ally_use(
        &self,
        unit: Entity,
        seat: &Seat,
        id: dotaoss_proto::EntityId,
        kind: AllyUse,
    ) -> bool {
        let Ok(to) = self.seen_by(seat, id) else {
            return false;
        };
        if to == unit || self.team.get(to) != Some(&seat.team) || !self.alive(to) {
            return false;
        }
        let Some(&target_kind) = self.kind.get(to) else {
            return false;
        };
        dotaoss_core::takes_ally_use(kind, target_kind, self.inventory.get(to).is_some())
    }

    /// Whether a seen unit may take an allied unit-targeted mend (Polliwog Charm): a living
    /// allied combatant (hero or creep — never an enemy, structure, ward, or courier).
    fn takes_allied_mend(&self, seat: &Seat, id: dotaoss_proto::EntityId) -> bool {
        let Ok(to) = self.seen_by(seat, id) else {
            return false;
        };
        self.alive(to)
            && self.team.get(to) == Some(&seat.team)
            && self
                .kind
                .get(to)
                .is_some_and(|kind| dotaoss_core::is_mendable_unit(*kind))
    }
}
