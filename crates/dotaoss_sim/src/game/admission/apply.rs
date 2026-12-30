//! Carrying an order out: the one way a player's order changes the world.

use dotaoss_core::{Disposition, dispose};
use dotaoss_proto::{QueueMode, RejectReason, SlotId};

use super::token::{
    BodyCommand, Deed, ItemRef, Occasion, OwnedBody, Resolved, Revalidated, SeatAct,
};
use crate::game::{
    Command, Drift, Entity, Event, OrderTag, PendingCast, Queued, ResolvedOrder, World,
};

impl World {
    /// Carries a player's command out if the world as it is now allows it, or says why it may not be given. `from_view` as in
    /// [`World::revalidate`]. Nothing comes between the check and what it allows.
    pub fn admit(
        &mut self,
        cmd: &Command,
        from_view: bool,
        events: &mut Vec<Event>,
    ) -> Result<(), RejectReason> {
        let order = self.revalidate(cmd, from_view)?;
        self.carry_out(order, events);
        Ok(())
    }

    /// [`World::admit`] of an order whose turn has come, see [`World::revalidate_queued`].
    pub fn admit_queued(
        &mut self,
        unit: Entity,
        owner: SlotId,
        queued: &Queued,
        events: &mut Vec<Event>,
    ) -> Result<(), RejectReason> {
        let order = self.revalidate_queued(unit, owner, queued)?;
        self.carry_out(order, events);
        Ok(())
    }

    /// Carries an order out, or gives it up and notes the drift when it is no longer what its check said.
    pub fn carry_out(&mut self, order: Revalidated<'_>, events: &mut Vec<Event>) {
        let tag = OrderTag {
            giver: order.giver,
            seq: order.seq,
            label: order.label,
        };
        self.with_order_in_hand(tag, |world| {
            let applied = world.apply(order, events);
            world.heed(applied);
        });
    }

    /// Carries an order out in the world it was checked against. In any other nothing of it is done.
    pub fn apply(&mut self, order: Revalidated<'_>, events: &mut Vec<Event>) -> Result<(), Drift> {
        if order.epoch != self.epoch {
            return Err(Drift::STALE);
        }
        self.mark_changed();
        match order.order {
            Resolved::Seat(act) => self.apply_seat_act(act, events),
            Resolved::Deed(deed) => self.apply_deed(deed, events),
            Resolved::Body {
                seat,
                body,
                command,
                occasion,
            } => {
                let given = Given {
                    seat,
                    giver: order.giver,
                    seq: order.seq,
                };
                match occasion {
                    Occasion::Given(queue) => {
                        self.take_command(given, &body, command, queue, events)
                    }
                    Occasion::InTurn => self.run_command(given, body.entity(), command, events),
                }
                Ok(())
            }
            Resolved::Cheat {
                seat,
                target,
                cheat,
            } => self.apply_cheat(seat, target, *cheat, events),
        }
    }

    fn apply_seat_act(&mut self, act: SeatAct, events: &mut Vec<Event>) -> Result<(), Drift> {
        match act {
            SeatAct::Glyph(permit) => self.use_glyph(permit),
            SeatAct::Buyback(permit) => self.buy_back(permit, events),
            SeatAct::Scan { permit, at } => {
                self.use_scan(permit, at);
                Ok(())
            }
            SeatAct::Eject(item) => self.eject_from_stash(item),
        }
    }

    fn apply_deed(&mut self, deed: Deed, events: &mut Vec<Event>) -> Result<(), Drift> {
        match deed {
            Deed::Learn(ability) => self.apply_learn(ability.owner(), ability.index()),
            Deed::LearnTalent { body, talent } => self.take_talent(body.entity(), talent),
            Deed::LearnAttributeBonus(body) => self.apply_learn_attribute_bonus(body.entity()),
            Deed::ChooseUpgrade {
                body,
                upgrade,
                option,
            } => self.choose_upgrade(body.entity(), upgrade, option),
            Deed::Buy(purchase) => self.make_purchase(purchase, events).map(drop),
            Deed::BuyBearShard(purchase) => self.buy_bear_shard(purchase, events),
            Deed::CraftNeutral(permit) => self.craft_neutral(permit),
            Deed::Sell(sale) => {
                let at = sale.item().at();
                self.keep_item_in_use(sale.item(), at, |world| {
                    world.carry_out_sale(&sale).map(|()| true)
                })
            }
            Deed::Swap { item, to } => {
                let landed = if self.swap_stows_scroll(&item, to) {
                    dotaoss_core::rules::TOWN_PORTAL_SLOT
                } else {
                    to
                };
                self.keep_item_in_use(&item, landed, |world| Ok(world.swap_item(&item, to)))
            }
            Deed::SwitchWard(item) => self.switch_ward(&item),
            Deed::Disassemble(item) => self.disassemble_item(&item),
            Deed::SetCombineLock { item, locked } => self.set_combine_lock(&item, locked),
            Deed::ToggleAuto(ability) => self.toggle_auto_cast(&ability),
            Deed::ConsumeEdda { seat, permit } => {
                let hero = permit.hero();
                self.consume_edda(permit)?;
                self.leave_fountain_protection(seat, hero);
                Ok(())
            }
        }
    }

    /// Has the use of an item its holder is in the middle of go on with it, where a trade moves it to.
    fn keep_item_in_use(
        &mut self,
        item: &ItemRef,
        to: usize,
        trade: impl FnOnce(&mut Self) -> Result<bool, Drift>,
    ) -> Result<(), Drift> {
        let used = self.item_in_use(item.holder());
        if trade(self)?
            && let Some(used) = used
        {
            self.follow_used_item(item.holder(), used, item.at(), to);
        }
        Ok(())
    }

    /// Post-respawn FountainInvulnerable is stripped only by active unit orders
    /// (moving, attacking, casting, using/handling items), NOT by shop, learn, swap, or Glyph.
    fn leave_fountain_protection(&mut self, seat: SlotId, unit: Entity) {
        if self.seat(seat).is_some_and(|seat| seat.unit == Some(unit)) {
            self.take_modifier(
                unit,
                dotaoss_core::ModifierKind::FountainInvulnerable,
                Some(unit),
            );
        }
    }

    /// Hands an order to the body it is for: into its queue when it is
    /// queued behind something, else to be carried out now.
    fn take_command(
        &mut self,
        given: Given,
        body: &OwnedBody,
        command: BodyCommand,
        queue: QueueMode,
        events: &mut Vec<Event>,
    ) {
        let unit = body.entity();
        // Live 7029 (verified with Puck Phase Shift & post-landing controls): Solar Guardian
        // applies `MODIFIER_STATE_COMMAND_RESTRICTED` across both channel and airborne flight,
        // dropping both unqueued and Shift-queued player orders (admitting only `DAWNBREAKER_LAND`
        // while airborne).
        let is_early_land = matches!(
            command.order,
            ResolvedOrder::Cast { slot, .. }
                if self.ability_in(unit, slot) == dotaoss_proto::AbilityId::DAWNBREAKER_LAND
        );
        if self.is_channelling_solar_guardian(unit)
            || (self.is_airborne_solar_guardian(unit) && !is_early_land)
        {
            return;
        }
        let order = command.order;
        if self.has_effect(unit, dotaoss_proto::EffectId::MEEPO_PETRIFY)
            && matches!(
                order,
                ResolvedOrder::Move { .. }
                    | ResolvedOrder::MoveDirection { .. }
                    | ResolvedOrder::Patrol { .. }
                    | ResolvedOrder::Attack { .. }
                    | ResolvedOrder::Cast { .. }
                    | ResolvedOrder::Use { .. }
                    | ResolvedOrder::Put { .. }
                    | ResolvedOrder::Take { .. }
            )
        {
            return;
        }
        self.leave_fountain_protection(given.seat, unit);
        let class = self.order_class(unit, &order);
        match dispose(class, self.body_state(unit, class), queue) {
            Disposition::Enqueue => {
                self.enqueue(unit, given.giver, given.seat, given.seq, &order);
            }
            Disposition::ReplaceQueue => {
                self.take_place_in_queue(unit, given.giver, given.seat, given.seq, &order);
            }
            Disposition::RunNow { keep_channel } => {
                // An order to the body given unqueued replaces the queue; what goes
                // off beside the body or keeps an active channel leaves it be.
                let keeps_active_channel = keep_channel && self.is_channelling(unit);
                if queue != QueueMode::Append
                    && !keeps_active_channel
                    && self.immediate_cast(unit, &order).is_none()
                {
                    self.queue.remove(unit);
                }
                self.run_command(given, unit, command, events);
            }
            Disposition::Wait => {
                if queue != QueueMode::Append && self.immediate_cast(unit, &order).is_none() {
                    self.queue.remove(unit);
                }
                self.run_command(given, unit, command, events);
            }
        }
    }

    /// Carries one order out on a unit of the seat that acts for it, with the
    /// player who issued it remembered for any deferred refusal.
    fn run_command(
        &mut self,
        Given { seat, giver, seq }: Given,
        unit: Entity,
        BodyCommand { order, mark }: BodyCommand,
        events: &mut Vec<Event>,
    ) {
        if let ResolvedOrder::Cast { slot, target } = order {
            let pending = PendingCast::Ability { slot, target };
            if self.pending_refuses_immune_target(unit, pending) {
                return;
            }
            if self.is_repeating_manual_orb(unit, slot, target) {
                self.set_focus_fire_paused(unit, false);
                self.order_cast(unit, pending);
                return;
            }
        }
        let active_command = matches!(
            order,
            ResolvedOrder::Move { .. }
                | ResolvedOrder::MoveDirection { .. }
                | ResolvedOrder::Attack { .. }
                | ResolvedOrder::Cast { .. }
                | ResolvedOrder::Use { .. }
                | ResolvedOrder::Put { .. }
                | ResolvedOrder::Take { .. }
        );
        if active_command
            && (self.astral_spirit_busy(unit)
                || self.has_effect(unit, dotaoss_proto::EffectId::MEEPO_PETRIFY))
        {
            return;
        }
        if active_command && self.is_swallowed(unit) {
            if !self.swallowed_can_exit(unit) {
                return;
            }
            self.eject_swallowed(unit);
        }
        let class = self.order_class(unit, &order);
        let disposition = dispose(class, self.body_state(unit, class), QueueMode::Now);
        if disposition == Disposition::Wait {
            self.wait_in_turn(seat, giver, unit, order, seq);
            return;
        }
        self.set_focus_fire_paused(unit, order.halts());
        // Learning, talents, the bag, the shop, and immediate casts interrupt
        // nothing the body is doing.
        if let Some(cast) = self.immediate_cast(unit, &order) {
            // It goes off beside a swing or a cast point, but ends a channel it
            // does not leave be, unless the channel lets its caster use items.
            let runs_on = disposition == Disposition::RunNow { keep_channel: true }
                || (matches!(order, ResolvedOrder::Use { .. })
                    && self
                        .channel_policy(unit)
                        .is_some_and(|policy| policy.allows_items));
            if self.is_channelling(unit) && !runs_on {
                // What waited for the channel goes with it (Dota 7.42a).
                self.queue.remove(unit);
                self.forget_waiting(unit);
                self.cancel_action(unit);
            }
            self.set_off_this_tick(seat, giver, unit, order, seq, cast);
            return;
        }
        match order {
            ResolvedOrder::Cast { slot, target }
                if self.is_channelling_scepter_gaze(unit)
                    && self.ability_in(unit, slot) != dotaoss_proto::AbilityId::SINISTER_GAZE =>
            {
                self.cast_during_scepter_gaze(unit, slot, target, events);
            }
            ResolvedOrder::Cast { slot, target }
                if self.is_channelling_oblivion_drain(unit)
                    && (self.ability_in(unit, slot) != dotaoss_proto::AbilityId::LIFE_DRAIN
                        || self.has_scepter(unit)) =>
            {
                self.cast_during_oblivion_drain(unit, slot, target, events);
            }
            ResolvedOrder::Use { slot, target }
                if self.is_channelling_oblivion_drain(unit)
                    || self
                        .channel_policy(unit)
                        .is_some_and(|policy| policy.allows_items) =>
            {
                self.use_item_during_channel(unit, slot, target, events);
            }
            ResolvedOrder::Move { .. }
            | ResolvedOrder::MoveDirection { .. }
            | ResolvedOrder::Patrol { .. }
                if self
                    .channel_policy(unit)
                    .is_some_and(|policy| policy.move_speed_pct > 0) =>
            {
                self.take_body_order(unit, order, mark.as_ref());
            }
            // An order to cast what Dota marks DONT_CANCEL_CHANNEL leaves the
            // channel running and asks nothing more: the warp's gate clicked
            // again while the warp runs.
            order if self.is_channelling(unit) && self.keeps_channel(unit, &order) => {}
            order => {
                self.interrupt(unit, &order);
                self.take_body_order(unit, order, mark.as_ref());
            }
        }
    }
}

/// Whose an order is, and the number it was given.
#[derive(Clone, Copy)]
struct Given {
    /// The seat it is carried out as.
    seat: SlotId,
    /// The seat that gave it.
    giver: SlotId,
    seq: u32,
}
