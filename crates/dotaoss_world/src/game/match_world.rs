//! The surface a match runs a world through: what the game loop asks of it.

use dotaoss_core::{
    BodyState, CastFlags, Disposition, OrderClass, clamp_to_map, dispose, hero_start_for_slot,
    map_of, rules,
};
use dotaoss_proto::{
    AttackTarget, Fixed, MatchStats, NavTarget, QueueMode, RejectReason, SeatOrder, SlotId,
    SlotOrder, SlotStats, TakeTarget, Target, Team,
};

use crate::game::{
    ActionPhase, ActionState, BookSlot, Command, Entity, Event, MatchConfig, MatchRng, OrderQueue,
    PendingCast, Queued, ResolvedOrder, Seat, UnitOrder, World, WorldOrder, wire_id,
};

use super::admission::inventory_transaction;
use super::delay::ReleasedOrder;

impl World {
    /// A world at tick zero for a match, validating `cfg` without panicking.
    pub fn try_for_match(
        cfg: &MatchConfig,
        rng: MatchRng,
    ) -> Result<World, crate::game::MatchConfigError> {
        cfg.validate()?;
        Ok(Self::build_validated_match(cfg, rng))
    }

    /// A world at tick zero for a match: the map standing, the setup's
    /// modifiers put on, and a seat, a hero and a courier per pick.
    pub fn for_match(cfg: &MatchConfig, rng: MatchRng) -> World {
        match Self::try_for_match(cfg, rng) {
            Ok(world) => world,
            Err(error) => panic!("the match setup was refused: {error}"),
        }
    }

    fn build_validated_match(cfg: &MatchConfig, rng: MatchRng) -> World {
        let map = map_of(cfg.map);
        let mut world = World::on_map_with_rules(map, cfg.rules);
        // Demo-map pinned replays compare the cached and fresh traces every tick.
        #[cfg(test)]
        if cfg.map == dotaoss_core::DEMO_ID {
            world.sight_scratch.verify_fresh_trace();
        }
        world.rng = rng;
        world.cheats = cfg.cheats;
        world.catalogue = cfg.catalogue;
        world.shop_stock = crate::game::fresh_stock(cfg.catalogue);
        world.immortal_structures = cfg.immortal_structures;
        world.immortal_heroes = cfg.immortal_heroes;
        world.skip_fountain_linger = crate::game::SkipFountainLinger(cfg.skip_fountain_linger);
        world.rule_overrides = crate::game::RuleOverrides {
            death_limit: cfg.death_limit_override,
            fixed_respawn: cfg.fixed_respawn_override,
        };
        world.spawn_modifiers = cfg.spawn_modifiers.clone();
        world.apply_spawn_modifiers_to_all();
        // In tick order; events of one tick keep the order the setup gave.
        let mut events = cfg.economy_events.clone();
        events.sort_by_key(|event| event.tick);
        world.economy_events = crate::game::EconomySchedule(events.into());
        world.stand_up_objectives(cfg.rules.objectives);
        world.stand_up_runes(cfg.rules.runes);
        for pick in &cfg.picks {
            let mut seat = Seat::new(
                pick.slot,
                pick.team,
                pick.hero,
                rules::STARTING_GOLD - cfg.gold_lost_by(pick.slot).clamp(0, rules::STARTING_GOLD),
                rules::STASH_SLOTS,
            );
            // The scroll every hero starts with comes on a wait.
            seat.item_clocks.push((
                dotaoss_proto::ItemId::TOWN_PORTAL_SCROLL,
                world.schedule().scroll_first_ready(),
            ));
            world.seats.push(seat);
        }
        for index in 0..world.seats.len() {
            let at = world.hero_entry_position(index);
            let seat = &world.seats[index];
            let hero = world.spawn_hero(seat.team, at, seat.slot, seat.hero);
            world.seats[index].unit = Some(hero);
        }
        for seat in 0..world.seats.len() {
            world.stand_up_courier(seat);
        }
        world.init_neutral_crafting(cfg.neutral_items);
        world.settle();
        // Passability ignores dead structures; stats must fill new bodies' pools first.
        world.lay_passability();
        world.spawn_initial_zealots();
        world.tell_initial_hero_spawns();
        world
    }

    /// The seat's zero-based rank among its team's occupied lobby slots.
    pub(crate) fn seat_team_slot(&self, index: usize) -> usize {
        let seat = &self.seats[index];
        self.seats
            .iter()
            .filter(|other| other.team == seat.team && other.slot.index() < seat.slot.index())
            .count()
    }

    pub(super) fn next_hero_start(&mut self, index: usize) -> dotaoss_proto::Vec2 {
        let team = self.seats[index].team;
        if !self.rules.use_hero_starts {
            return dotaoss_core::fountain_landing_aim(self.map, team);
        }
        let slot = self.seat_team_slot(index);
        let cursor = &mut self.next_hero_start.0[usize::from(team == Team::Dire)];
        hero_start_for_slot(self.map, team, slot, cursor)
    }

    pub(super) fn hero_entry_position(&mut self, index: usize) -> dotaoss_proto::Vec2 {
        let aim = self.next_hero_start(index);
        let seat = &self.seats[index];
        let unit = dotaoss_core::hero_def(seat.hero).map_or(&dotaoss_core::HERO, |hero| hero.unit);
        let body = crate::game::LandingBody::of_def(unit, seat.team);
        self.open_landing_among_bodies(body, aim).unwrap_or(aim)
    }

    /// One tick of the match: every command taken in the order given, then
    /// [`World::step`]. Commands are trusted simulation inputs, not player
    /// requests: use [`super::DelayLine`] for untrusted orders. A completed
    /// Map2 ignores commands and advances no further. What it refused is
    /// left in [`World::refused`].
    pub fn advance_trusted(&mut self, cmds: &[Command]) -> Vec<Event> {
        self.advance_commands(
            cmds.iter().cloned().map(|cmd| ReleasedOrder {
                recorded: None,
                cmd,
                ability: None,
            }),
            false,
            true,
            None,
        )
    }

    /// Rechecks every player request in application order, including cooldowns
    /// and queue capacity, against the state left by earlier commands.
    #[cfg(test)]
    pub(super) fn advance_checked(&mut self, cmds: &[Command]) -> Vec<Event> {
        self.advance_commands(
            cmds.iter().cloned().map(|cmd| ReleasedOrder {
                recorded: None,
                cmd,
                ability: None,
            }),
            true,
            true,
            None,
        )
    }

    pub(super) fn advance_admitted_into(
        &mut self,
        cmds: &[ReleasedOrder],
        recorded: &mut Vec<SlotOrder>,
        events: &mut Vec<Event>,
    ) {
        self.advance_commands_into(cmds.iter().cloned(), true, false, Some(recorded), events);
    }

    fn advance_commands(
        &mut self,
        cmds: impl Iterator<Item = ReleasedOrder>,
        check: bool,
        from_view: bool,
        recorded: Option<&mut Vec<SlotOrder>>,
    ) -> Vec<Event> {
        let mut events = Vec::new();
        self.advance_commands_into(cmds, check, from_view, recorded, &mut events);
        events
    }

    fn advance_commands_into(
        &mut self,
        cmds: impl Iterator<Item = ReleasedOrder>,
        check: bool,
        from_view: bool,
        mut recorded: Option<&mut Vec<SlotOrder>>,
        events: &mut Vec<Event>,
    ) {
        self.refused.clear();
        if self.map2_finished() {
            return;
        }
        self.economy_events_due(events);
        for ReleasedOrder {
            cmd: given,
            recorded: recorded_order,
            ability: stamp,
        } in cmds
        {
            if let Err(reason) = self.check_ability_stamp(&given.order, stamp) {
                self.refused.push(crate::game::RefusedOrder {
                    slot: given.slot,
                    seq: given.seq,
                    reason,
                });
                continue;
            }
            if let (Some(recorded), Some(order)) = (&mut recorded, recorded_order) {
                recorded.push(SlotOrder {
                    slot: given.slot,
                    order,
                });
            }
            // A player's order to a hero it controls is carried out as that hero's seat's;
            // a refusal still answers the player.
            let acting_slot = self.acting_seat(given.slot, given.unit, &given.order);
            let given_slot = given.slot;
            let acting = Command {
                slot: acting_slot,
                ..given
            };
            let cmd = &acting;
            if check
                && let Err(reason) = self
                    .check_world_order_inner(cmd.slot, cmd.unit, &cmd.order, cmd.queue, from_view)
            {
                self.refused.push(crate::game::RefusedOrder {
                    slot: given_slot,
                    seq: cmd.seq,
                    reason,
                });
                continue;
            }
            self.with_order_in_hand(given_slot, cmd.seq, |world| {
                world.take_order(given_slot, cmd, events, from_view);
            });
            if inventory_transaction(&cmd.order) {
                // Stat-dependent uses and casts must see this transaction too,
                // including pools rescaled by a changed attribute bonus.
                self.settle();
            }
        }
        // A command may decide a Map2 match itself (a cheat's fall): the tick it was given for
        // still runs and is told, as the tick of a deciding blow is.
        self.tick_world_into(events);
    }

    /// Carries out the setup's economic events due this tick, before its
    /// orders: gold into or out of the seat's hand, never below nothing, and
    /// items handed out as the shop would deliver them.
    fn economy_events_due(&mut self, events: &mut Vec<Event>) {
        while self
            .economy_events
            .0
            .front()
            .is_some_and(|event| event.tick <= self.tick)
        {
            let Some(event) = self.economy_events.0.pop_front() else {
                break;
            };
            let Some(seat) = self.seats.iter().position(|seat| seat.slot == event.slot) else {
                continue;
            };
            self.seats[seat].adjust_gold(event.gold);
            for item in event.items {
                self.hand_out(seat, item, events);
            }
        }
    }

    /// Hands one order to the unit it is for: into its queue when it is
    /// queued behind something, else to be carried out now.
    fn take_order(
        &mut self,
        giver: SlotId,
        cmd: &Command,
        events: &mut Vec<Event>,
        from_view: bool,
    ) {
        if let WorldOrder::Seat(seat_order) = cmd.order {
            match seat_order {
                SeatOrder::Glyph => self.use_glyph(cmd.slot),
                SeatOrder::Buyback => self.buy_back(cmd.slot, events),
                SeatOrder::Scan { at } => self.use_scan(cmd.slot, at.pos()),
                SeatOrder::EjectFromStash { slot } => {
                    self.eject_from_stash(cmd.slot, usize::from(slot.index()));
                }
            }
            return;
        }
        if self.for_dead_hero(cmd.slot, cmd.unit) {
            let order = self
                .seat(cmd.slot)
                .and_then(|seat| self.order_while_down(seat, &cmd.order, from_view).ok());
            if let Some(order) = order {
                self.take_order_while_down(cmd.slot, order, events);
            }
            return;
        }
        if self.cheat_for_substituted_hero(cmd, events) {
            return;
        }
        let Some(unit) = self.driven_by(cmd.slot, cmd.unit) else {
            return;
        };
        let order = if from_view {
            let Some(order) = self.map_world_ability_order(unit, cmd.order.clone(), true) else {
                return;
            };
            order
        } else {
            cmd.order.clone()
        };
        let unit_order = match order {
            WorldOrder::Cheat(cheat) => {
                self.cheat(cmd.slot, Some(unit), *cheat, events);
                return;
            }
            WorldOrder::Seat(_) => return,
            WorldOrder::Unit(unit_order) => unit_order,
        };
        // OBJ-11: Post-respawn FountainInvulnerable is stripped only by active unit orders
        // (moving, attacking, casting, using/handling items), NOT by shop, learn, swap, or Glyph.
        let breaks_fountain_invuln = matches!(
            unit_order,
            ResolvedOrder::Move { .. }
                | ResolvedOrder::MoveDirection { .. }
                | ResolvedOrder::Patrol { .. }
                | ResolvedOrder::Attack { .. }
                | ResolvedOrder::Cast { .. }
                | ResolvedOrder::Use { .. }
                | ResolvedOrder::Put { .. }
                | ResolvedOrder::Take { .. }
                | ResolvedOrder::ConsumeEdda { .. }
        );
        if breaks_fountain_invuln
            && self
                .seat(cmd.slot)
                .is_some_and(|seat| seat.unit == Some(unit))
        {
            self.take_modifier(
                unit,
                dotaoss_core::ModifierKind::FountainInvulnerable,
                Some(unit),
            );
        }
        let class = self.order_class(unit, &unit_order);
        match dispose(class, self.body_state(unit, class), cmd.queue) {
            Disposition::Enqueue => {
                self.enqueue(unit, giver, cmd.slot, cmd.seq, &unit_order);
            }
            Disposition::ReplaceQueue => {
                self.take_place_in_queue(unit, giver, cmd.slot, cmd.seq, &unit_order);
            }
            Disposition::RunNow { .. } | Disposition::Wait => {
                // An order to the body given unqueued replaces the queue; what goes
                // off beside the body, and what needs no body, leaves it be.
                if cmd.queue != QueueMode::Append
                    && unit_order.queues()
                    && self.immediate_cast(unit, &unit_order).is_none()
                {
                    self.queue.remove(unit);
                }
                self.carry_out(cmd.slot, giver, unit, unit_order, cmd.seq, events);
            }
        }
    }

    /// What an order asks of the unit it is given to.
    pub(super) fn order_class(&self, unit: Entity, order: &ResolvedOrder) -> OrderClass {
        match *order {
            _ if order.halts() => OrderClass::Halt,
            ResolvedOrder::Cast { slot, .. } => {
                let id = self.ability_in(unit, slot);
                // Smoke Screen is thrown from inside Tricks of the Trade.
                if id == dotaoss_proto::AbilityId::SMOKE_SCREEN
                    && self.wears(unit, dotaoss_core::ModifierKind::TricksOfTheTradePhase)
                {
                    return OrderClass::Cast(CastFlags {
                        immediate: true,
                        ignores_channel: true,
                        ..CastFlags::default()
                    });
                }
                dotaoss_core::ability_def(id).map_or(OrderClass::Body, |def| {
                    OrderClass::of_ability(def, self.casts_through_stun(unit, id))
                })
            }
            ResolvedOrder::Use { slot, .. } => self
                .item_def_in(unit, usize::from(slot.index()))
                .map_or(OrderClass::Body, OrderClass::of_item),
            _ if order.queues() => OrderClass::Body,
            _ => OrderClass::Bodiless,
        }
    }

    /// What a unit is in the middle of as an order of `class` comes.
    fn body_state(&self, unit: Entity, class: OrderClass) -> BodyState {
        BodyState {
            // The user of a Wind Waker walks inside its cyclone, and can do nothing else there.
            stunned: if class == OrderClass::Body {
                self.held_cannot_walk(unit)
            } else {
                self.held(unit)
            },
            casting: self.is_casting(unit),
            channelling: self.is_channelling(unit),
            busy: !self.order_done(unit),
            queued: self.has_queued(unit),
        }
    }

    /// Carries one order out on a unit of the seat that acts for it, with
    /// `giver` remembering the player who issued it for any deferred refusal.
    pub(crate) fn carry_out(
        &mut self,
        seat: SlotId,
        giver: SlotId,
        unit: Entity,
        order: ResolvedOrder,
        seq: u32,
        events: &mut Vec<Event>,
    ) {
        if let ResolvedOrder::Cast { slot, target } = order {
            let pending = PendingCast::Ability { slot, target };
            if self.pending_refuses_immune_target(unit, pending) {
                return;
            }
            if self.is_repeating_manual_orb(unit, slot, target) {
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
        if active_command && self.astral_spirit_busy(unit) {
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
            ResolvedOrder::ConsumeEdda { slot } => {
                self.consume_edda(unit, usize::from(slot.index()));
            }
            ResolvedOrder::Learn { slot } => {
                self.learn(unit, usize::from(slot.index()));
            }
            ResolvedOrder::LearnTalent { talent } => {
                self.learn_talent(unit, talent);
            }
            ResolvedOrder::LearnAttributeBonus => {
                self.learn_attribute_bonus(unit);
            }
            ResolvedOrder::ChooseUpgrade { upgrade, option } => {
                // Refused when the order was checked; a change since leaves the upgrade pending.
                #[expect(
                    clippy::let_underscore_must_use,
                    reason = "deferred upgrade choice may already have been resolved before execution"
                )]
                let _ = self.choose_upgrade(unit, upgrade, option);
            }
            ResolvedOrder::Swap { from, to } => {
                let used = self.item_in_use(unit);
                let (from, to) = (usize::from(from.index()), usize::from(to.index()));
                if self.move_item(seat, unit, from, to)
                    && let Some(used) = used
                {
                    self.follow_used_item(unit, used, from, to);
                }
            }
            ResolvedOrder::Sell { slot: at } => {
                let used = self.item_in_use(unit);
                let at = usize::from(at.index());
                if self.sell_item(seat, unit, at)
                    && let Some(used) = used
                {
                    self.follow_used_item(unit, used, at, at);
                }
            }
            ResolvedOrder::Buy { item } => {
                if item == dotaoss_core::SHARD_ITEM && self.bear_druid(unit).is_some() {
                    self.buy_bear_shard(seat, unit, events);
                } else {
                    self.buy(seat, item, events);
                }
            }
            ResolvedOrder::CraftNeutral {
                artifact,
                enchantment,
            } => {
                self.craft_neutral(seat, artifact.index(), enchantment.index());
            }
            ResolvedOrder::SwitchWard { slot } => self.switch_ward(unit, usize::from(slot.index())),
            ResolvedOrder::ToggleAuto { slot } => {
                let index = usize::from(slot.index());
                self.toggle_auto_cast(
                    unit,
                    self.ensnare_reel_in_slot(unit, index).unwrap_or(index),
                );
            }
            ResolvedOrder::Disassemble { slot: at } => {
                self.disassemble_item(seat, unit, usize::from(at.index()));
            }
            ResolvedOrder::SetCombineLock { slot: at, locked } => {
                self.set_combine_lock(seat, unit, usize::from(at.index()), locked);
            }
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
                self.take_body_order(unit, order);
            }
            // An order to cast what Dota marks DONT_CANCEL_CHANNEL leaves the
            // channel running and asks nothing more: the warp's gate clicked
            // again while the warp runs.
            order if self.is_channelling(unit) && self.keeps_channel(unit, &order) => {}
            order => {
                self.interrupt(unit, &order);
                self.take_body_order(unit, order);
            }
        }
    }

    /// The cast an order makes when what it casts or uses goes off beside
    /// whatever the body is doing: Dota's `DOTA_ABILITY_BEHAVIOR_IMMEDIATE`,
    /// and any toggle switched in the middle of a channel.
    pub(super) fn immediate_cast(
        &self,
        unit: Entity,
        order: &ResolvedOrder,
    ) -> Option<PendingCast> {
        let beside = match self.order_class(unit, order) {
            OrderClass::Cast(cast) => cast.immediate || (cast.toggle && self.is_channelling(unit)),
            OrderClass::Halt | OrderClass::Bodiless | OrderClass::Body => false,
        };
        beside.then(|| cast_of(order)).flatten()
    }

    /// Whether an order casts an ability Dota marks
    /// `DOTA_ABILITY_BEHAVIOR_DONT_CANCEL_CHANNEL`: a cast order of it, or an
    /// order at a map objective whose hidden ability it is.
    fn keeps_channel(&self, unit: Entity, order: &ResolvedOrder) -> bool {
        let slot = match *order {
            ResolvedOrder::Cast { slot, .. } => Some(slot),
            ResolvedOrder::Move {
                target: NavTarget::Unit(at),
            }
            | ResolvedOrder::Attack {
                target: AttackTarget::Unit(at),
            } => self.interaction_at(unit, at),
            _ => None,
        };
        slot.and_then(|slot| dotaoss_core::ability_def(self.ability_in(unit, slot)))
            .is_some_and(|def| def.dont_cancel_channel())
    }

    /// Has an immediate cast go off in this tick's action step, whatever is ordered after it, as
    /// Dota sets it off the moment it is ordered: behind those given before it this tick, and
    /// ahead of those a stun held, which go off one a tick. The same cast given again stands in
    /// the place of the one that waits.
    fn set_off_this_tick(
        &mut self,
        seat: SlotId,
        giver: SlotId,
        unit: Entity,
        order: ResolvedOrder,
        seq: u32,
        cast: PendingCast,
    ) {
        let queued = self.queued(seat, giver, unit, order, seq);
        let going_off = self.going_off(unit);
        let mut before_it = 0;
        let mut waiting = self.waiting.remove(unit).unwrap_or_default();
        waiting.keep(|at, earlier| {
            let stays = !casts_the_same(&order, &earlier.order);
            before_it += usize::from(stays && at < going_off);
            stays
        });
        if waiting.insert(before_it, queued) {
            if let Some(orders) = self.orders.get_mut(unit) {
                orders.immediate = Some(cast);
            }
        } else {
            self.refuse_for_a_full_queue(giver, seq);
        }
        self.waiting.insert(unit, waiting);
    }

    /// How many of the orders waiting are casts this tick's action step sets off: the first
    /// ones, up to the last given, which [`Orders::immediate`](crate::game::Orders::immediate)
    /// names until then. None when it names a cast nobody ordered (a neutral's own).
    pub(super) fn going_off(&self, unit: Entity) -> usize {
        let Some(last) = self.orders.get(unit).and_then(|orders| orders.immediate) else {
            return 0;
        };
        self.waiting
            .get(unit)
            .and_then(|waiting| {
                waiting
                    .iter()
                    .position(|queued| cast_of(&queued.order) == Some(last))
            })
            .map_or(0, |at| at + 1)
    }

    /// Does away with the orders waiting, but for the casts going off this tick.
    fn forget_waiting(&mut self, unit: Entity) {
        let going_off = self.going_off(unit);
        let Some(mut waiting) = self.waiting.remove(unit) else {
            return;
        };
        waiting.keep(|at, _| at < going_off);
        if !waiting.is_empty() {
            self.waiting.insert(unit, waiting);
        }
    }

    /// Takes the order at place `at` out of those waiting.
    pub(super) fn take_waiting(&mut self, unit: Entity, at: usize) -> Option<Queued> {
        let waiting = self.waiting.get_mut(unit)?;
        let taken = waiting.remove(at);
        if waiting.is_empty() {
            self.waiting.remove(unit);
        }
        taken
    }

    /// An order as it waits, to be checked again and answered for once it is taken up.
    fn queued(
        &self,
        seat: SlotId,
        giver: SlotId,
        unit: Entity,
        order: ResolvedOrder,
        seq: u32,
    ) -> Queued {
        Queued {
            order,
            seq,
            giver: (giver != seat).then_some(giver),
            layout_epoch: self.ability_order_epoch(unit, &order),
        }
    }

    fn refuse_for_a_full_queue(&mut self, giver: SlotId, seq: u32) {
        self.refused.push(crate::game::RefusedOrder {
            slot: giver,
            seq,
            reason: RejectReason::QueueFull,
        });
    }

    /// Holds an order given in a cast point until the cast has gone off, or to a stunned unit
    /// until the stun ends, as Dota's pseudo-queue does (Liquipedia, *Turn Rate*: a command given
    /// then "gets queued up and executed once the spell is cast"; the 2017-05-31
    /// update lets casts given then go off in turn). Only a stop or a hold goes through at once,
    /// and does away with what waits. A cast given then waits behind the casts already
    /// waiting, or replaces the one move, attack or the like waiting; any
    /// other order replaces whatever waits. A stun holds the immediate casts given in it and one
    /// order that takes the body, the latest ([`World::displaces_held_cast`]), and the order the
    /// unit had before it stands meanwhile. Refused when the casts waiting
    /// fill [`MAX_QUEUED_ORDERS`](dotaoss_core::rules::MAX_QUEUED_ORDERS).
    fn wait_in_turn(
        &mut self,
        seat: SlotId,
        giver: SlotId,
        unit: Entity,
        order: ResolvedOrder,
        seq: u32,
    ) {
        let going_off = self.going_off(unit);
        let stunned = self.held(unit);
        let mut waiting = self.waiting.remove(unit).unwrap_or_default();
        waiting.keep(|at, earlier| {
            at < going_off
                || (order.is_cast()
                    && earlier.order.is_cast()
                    && !(stunned && self.displaces_held_cast(unit, &order, &earlier.order)))
        });
        if !waiting.push(self.queued(seat, giver, unit, order, seq)) {
            self.refuse_for_a_full_queue(giver, seq);
        }
        self.waiting.insert(unit, waiting);
    }

    /// Puts an order in the place of what a unit has queued behind the action in hand. A cast
    /// leaves the casts it would leave in a stun ([`World::displaces_held_cast`]): of a Black
    /// King Bar and a Blink Dagger given in a teleport both go off on landing, however often the
    /// blink is aimed again (Dota 7.42a).
    fn take_place_in_queue(
        &mut self,
        unit: Entity,
        giver: SlotId,
        seat: SlotId,
        seq: u32,
        order: &ResolvedOrder,
    ) {
        let left = order.is_cast().then(|| self.queue.remove(unit)).flatten();
        let Some(mut left) = left else {
            self.replace_queue(unit, giver, seat, seq, order);
            return;
        };
        left.keep(|_, earlier| {
            earlier.order.is_cast() && !self.displaces_held_cast(unit, order, &earlier.order)
        });
        let queued = self.queued(seat, giver, unit, *order, seq);
        if left.is_full() {
            left.replace_with(queued);
        } else {
            let kept = left.push(queued);
            debug_assert!(kept, "the queue has room");
        }
        self.queue.insert(unit, left);
    }

    /// Whether a cast given to a stunned unit stands in the place of one it was given before: of
    /// the same ability or item given again the later goes off, and so does the later of two
    /// casts that take the body.
    fn displaces_held_cast(
        &self,
        unit: Entity,
        later: &ResolvedOrder,
        earlier: &ResolvedOrder,
    ) -> bool {
        casts_the_same(later, earlier)
            || (self.immediate_cast(unit, later).is_none()
                && self.immediate_cast(unit, earlier).is_none())
    }

    pub(crate) fn clear_displaced_orders(&mut self, unit: Entity) {
        if let Some(orders) = self.orders.get_mut(unit) {
            orders.demoted = None;
            orders.immediate = None;
        }
        self.interrupt(
            unit,
            &ResolvedOrder::Move {
                target: NavTarget::None,
            },
        );
        self.target.remove(unit);
        self.queue.remove(unit);
        self.set_order(unit, UnitOrder::Stand);
        self.forget_walk(unit);
    }

    /// What an order to the body breaks off: the action under way, as an
    /// animation cancel, a held cast, and an errand.
    fn interrupt(&mut self, unit: Entity, order: &ResolvedOrder) {
        self.forget_waiting(unit);
        self.cancel_action(unit);
        self.break_swing_off(unit, order);
        self.handling.remove(unit);
        self.order_cast_off(unit);
        if let Some(errand) = self.errand.get_mut(unit) {
            *errand = crate::game::Errand::None;
        }
    }

    /// Breaks off a swing in its windup, at no cost, for a move, a cast, or an attack at
    /// anything but the swing's own target, as Dota's animation cancel does (Liquipedia, "Attack
    /// Animation"); an attack order at that target lets it strike.
    fn break_swing_off(&mut self, unit: Entity, order: &ResolvedOrder) {
        let Some(action) = self.action.get(unit).copied() else {
            return;
        };
        let ActionState::Attack {
            target,
            phase: ActionPhase::Before { .. },
        } = action.state
        else {
            return;
        };
        let breaks = match order {
            ResolvedOrder::Attack {
                target: AttackTarget::Unit(named),
            } => *named != wire_id(target),
            ResolvedOrder::Move { .. }
            | ResolvedOrder::MoveDirection { .. }
            | ResolvedOrder::Patrol { .. }
            | ResolvedOrder::Attack { .. }
            | ResolvedOrder::Cast { .. }
            | ResolvedOrder::Use { .. } => true,
            _ => false,
        };
        if breaks && let Some(action) = self.action.get_mut(unit) {
            action.state = ActionState::Ready;
            action.attack_cooldown = 0;
        }
    }

    /// Sets a body on what an order asks of it.
    fn take_body_order(&mut self, unit: Entity, order: ResolvedOrder) {
        if let ResolvedOrder::Move {
            target: NavTarget::Pos(pos),
        }
        | ResolvedOrder::Attack {
            target: AttackTarget::Pos(pos),
        } = order
            && self.steer_dissimilate(unit, pos)
        {
            return;
        }
        let wanted = match order {
            ResolvedOrder::Move {
                target: NavTarget::Pos(pos),
            } => UnitOrder::Move { pos },
            ResolvedOrder::Attack {
                target: AttackTarget::Pos(pos),
            } => UnitOrder::AttackMove { pos },
            ResolvedOrder::MoveDirection { toward } => {
                let by = clamp_to_map(toward) - self.pos_of(unit);
                if by == dotaoss_proto::Vec2::ZERO {
                    UnitOrder::Stand
                } else {
                    UnitOrder::Direction { by }
                }
            }
            ResolvedOrder::Patrol { to } => {
                let from = self.pos_of(unit);
                let to = clamp_to_map(to);
                if from == to {
                    UnitOrder::Stand
                } else {
                    UnitOrder::Patrol {
                        from,
                        to,
                        returning: false,
                    }
                }
            }
            ResolvedOrder::Move {
                target: NavTarget::None,
            } => UnitOrder::Stand,
            ResolvedOrder::Attack {
                target: AttackTarget::None,
            } => UnitOrder::Hold,
            ResolvedOrder::Move {
                target: NavTarget::Unit(target),
            }
            | ResolvedOrder::Attack {
                target: AttackTarget::Unit(target),
            } => {
                let Some(mark) = self.of_wire(target) else {
                    return;
                };
                if self.board_snowball(unit, mark) {
                    return;
                }
                let attack = matches!(order, ResolvedOrder::Attack { .. });
                if self.rune.contains(mark) {
                    if attack {
                        if !self.can_deny_rune(unit) {
                            return;
                        }
                        UnitOrder::Attack {
                            target: mark,
                            last_seen: self.pos_of(mark),
                        }
                    } else {
                        self.take_item(unit, target);
                        return;
                    }
                } else {
                    if let Some(slot) = self.interaction_at(unit, target) {
                        self.take_cast(unit, slot, Target::Unit(target));
                        return;
                    }
                    let last_seen = self.pos_of(mark);
                    if attack {
                        self.rouse_bystanders(unit, mark);
                        UnitOrder::Attack {
                            target: mark,
                            last_seen,
                        }
                    } else {
                        UnitOrder::Follow {
                            target: mark,
                            last_seen,
                        }
                    }
                }
            }
            ResolvedOrder::Cast { slot, target } => {
                self.take_cast(unit, slot, target);
                return;
            }
            ResolvedOrder::Use { slot, target } => {
                if let Some(def) = self.item_def_in(unit, usize::from(slot.index()))
                    && order.ends_standing_order(None, Some(def.id))
                {
                    let cleared = if def.behavior.has(dotaoss_core::Behavior::DONT_RESUME_ATTACK) {
                        UnitOrder::Stand
                    } else {
                        UnitOrder::Idle
                    };
                    self.set_order(unit, cleared);
                }
                self.order_cast(unit, PendingCast::Item { slot, target });
                return;
            }
            ResolvedOrder::Put { slot, target } => {
                self.put_item(unit, usize::from(slot.index()), target);
                return;
            }
            ResolvedOrder::Take {
                target: TakeTarget(target),
            } => {
                self.take_item(unit, target);
                return;
            }
            ResolvedOrder::Learn { .. }
            | ResolvedOrder::LearnTalent { .. }
            | ResolvedOrder::LearnAttributeBonus
            | ResolvedOrder::ChooseUpgrade { .. }
            | ResolvedOrder::CraftNeutral { .. }
            | ResolvedOrder::Swap { .. }
            | ResolvedOrder::Sell { .. }
            | ResolvedOrder::SwitchWard { .. }
            | ResolvedOrder::ToggleAuto { .. }
            | ResolvedOrder::ConsumeEdda { .. }
            | ResolvedOrder::Disassemble { .. }
            | ResolvedOrder::SetCombineLock { .. }
            | ResolvedOrder::Buy { .. } => return,
        };
        if order.halts() {
            self.on_stop_order(unit);
        }
        self.set_order(unit, wanted);
    }

    fn on_stop_order(&mut self, unit: Entity) {
        self.stop_armageddon_order(unit);
        self.cancel_hoof_stomp_windup(unit);
    }

    /// Where an entity stands, or the map's origin for one that stands
    /// nowhere.
    fn pos_of(&self, entity: Entity) -> dotaoss_proto::Vec2 {
        self.transform
            .get(entity)
            .map_or(dotaoss_proto::Vec2::ZERO, |t| t.pos)
    }

    /// Orders a cast. A spell draws neither creeps nor towers, whoever it
    /// is aimed at; an aimed cast takes the body over, so what it was doing
    /// is not returned to, while a cast at oneself leaves its order be. A
    /// courier's errand ends its flight by the way it takes instead: stopped
    /// here, a courier told the same at every tick would never move.
    fn take_cast(&mut self, unit: Entity, slot: BookSlot, target: Target) {
        let order = ResolvedOrder::Cast { slot, target };
        let ability = self.ability_in(unit, slot);
        let finds_its_way = target == Target::None && dotaoss_core::is_courier_errand(ability);
        if order.ends_standing_order(Some(ability), None) && !finds_its_way {
            self.set_order(unit, UnitOrder::Idle);
        }
        self.order_cast(unit, PendingCast::Ability { slot, target });
    }

    /// A cheat naming nobody reaches a seat's hero hidden by a substitution, as it reaches a
    /// dead one: no other order does.
    fn cheat_for_substituted_hero(&mut self, cmd: &Command, events: &mut Vec<Event>) -> bool {
        let WorldOrder::Cheat(cheat) = &cmd.order else {
            return false;
        };
        let hero = self.seat(cmd.slot).and_then(|seat| seat.unit);
        let Some(hero) =
            hero.filter(|&hero| cmd.unit.is_none() && self.specialist_substituted(hero))
        else {
            return false;
        };
        self.cheat(cmd.slot, Some(hero), **cheat, events);
        true
    }

    /// The seat at a slot, if that slot is in the match.
    pub fn seat(&self, slot: SlotId) -> Option<&Seat> {
        self.seats.iter().find(|s| s.slot == slot)
    }

    /// The entity behind a handle from the wire, while it still stands.
    pub fn of_wire(&self, id: dotaoss_proto::EntityId) -> Option<Entity> {
        self.entities
            .resolve(crate::game::Index(id.index()), id.generation())
    }

    /// The match result, when complete. `Team::Neutral` denotes a Map2 draw.
    pub fn victor(&self) -> Option<Team> {
        self.winner
    }

    /// Final numbers for every seat.
    pub fn match_stats(&self) -> MatchStats {
        MatchStats {
            duration: dotaoss_proto::Ticks::new(self.tick),
            leaves: Vec::new(),
            slots: self
                .seats
                .iter()
                .map(|s| SlotStats {
                    slot: s.slot,
                    kills: s.kills,
                    deaths: s.deaths,
                    assists: s.assists,
                    last_hits: s.last_hits,
                    denies: s.denies,
                    net_worth: s.net_worth,
                    hero_damage: (s.hero_damage >> Fixed::FRAC_BITS).min(i64::from(i32::MAX))
                        as i32,
                    structure_damage: (s.structure_damage >> Fixed::FRAC_BITS)
                        .min(i64::from(i32::MAX)) as i32,
                    current_net_worth: self.owned_net_worth(s),
                })
                .collect(),
        }
    }
}

/// FoW-safe read facade over [`World`] for synchronous order admission.
/// Exposes only team-known forest, terrain, and clearance queries so order
/// rejection cannot act as an oracle for fogged tree cuts or plantings.
#[derive(Clone, Copy)]
pub(crate) struct TeamKnownWorld<'a> {
    world: &'a World,
    team: Team,
}

impl<'a> TeamKnownWorld<'a> {
    pub(crate) fn new(world: &'a World, team: Team) -> Self {
        Self { world, team }
    }

    /// Nearest tree known to `self.team` within `radius` of `pos`.
    pub(crate) fn nearest_known_tree(
        &self,
        pos: dotaoss_proto::Vec2,
        radius: dotaoss_proto::Fixed,
    ) -> Option<(dotaoss_proto::Vec2, Option<u32>)> {
        self.world.trees.nearest_known(self.team, pos, radius)
    }

    /// Whether `pos` is clear according to static terrain, standing structures,
    /// and the forest as `self.team` last saw it (never live fogged trees).
    pub(crate) fn stands_clear_known(&self, pos: dotaoss_proto::Vec2) -> bool {
        let tree_radius = dotaoss_core::rules::units(dotaoss_core::rules::TREE_RADIUS);
        self.world.clearance.walkable(pos)
            && self.world.tree_clearance.stands_clear(pos)
            && self.nearest_known_tree(pos, tree_radius).is_none()
    }

    /// Whether `body` can land at `pos` according to static terrain, standing
    /// structures, static team base blockers, and team-known trees.
    pub(crate) fn landing_clear_known(
        &self,
        body: crate::game::LandingBody,
        pos: dotaoss_proto::Vec2,
    ) -> bool {
        self.stands_clear_known(pos) && self.world.map_placement_clear(body, pos)
    }
}

impl World {
    pub(crate) fn known_world(&self, team: Team) -> TeamKnownWorld<'_> {
        TeamKnownWorld::new(self, team)
    }
}

/// The cast an order asks for, whatever it is.
pub(super) const fn cast_of(order: &ResolvedOrder) -> Option<PendingCast> {
    match *order {
        ResolvedOrder::Cast { slot, target } => Some(PendingCast::Ability { slot, target }),
        ResolvedOrder::Use { slot, target } => Some(PendingCast::Item { slot, target }),
        _ => None,
    }
}

/// Whether two orders cast or use what is in the same slot, wherever they aim it.
fn casts_the_same(one: &ResolvedOrder, other: &ResolvedOrder) -> bool {
    match (cast_of(one), cast_of(other)) {
        (
            Some(PendingCast::Ability { slot, .. }),
            Some(PendingCast::Ability { slot: other, .. }),
        ) => slot == other,
        (Some(PendingCast::Item { slot, .. }), Some(PendingCast::Item { slot: other, .. })) => {
            slot == other
        }
        _ => false,
    }
}

impl OrderQueue {
    /// Keeps the orders `keep` says, each given with its place in line, in their order.
    fn keep(&mut self, mut keep: impl FnMut(usize, &Queued) -> bool) {
        for at in 0..self.iter().count() {
            let Some(queued) = self.pop() else {
                return;
            };
            if keep(at, &queued) {
                let kept = self.push(queued);
                debug_assert!(kept, "a queue takes back what it held");
            }
        }
    }

    /// Takes the order at place `at` out of the line.
    fn remove(&mut self, at: usize) -> Option<Queued> {
        let mut taken = None;
        for place in 0..self.iter().count() {
            let next = self.pop()?;
            if place == at {
                taken = Some(next);
            } else {
                self.push(next);
            }
        }
        taken
    }

    /// Puts an order at place `at` in line, or answers `false` when the queue is full.
    fn insert(&mut self, at: usize, queued: Queued) -> bool {
        if self.is_full() {
            return false;
        }
        let mut newcomer = Some(queued);
        // One full turn of the line leaves its order as it was.
        for place in 0..=self.iter().count() {
            if place == at
                && let Some(queued) = newcomer.take()
            {
                self.push(queued);
            } else if let Some(next) = self.pop() {
                self.push(next);
            }
        }
        debug_assert!(newcomer.is_none(), "place {at} is past the end of the line");
        true
    }
}
