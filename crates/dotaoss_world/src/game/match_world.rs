//! The surface a match runs a world through: what the game loop asks of it.

use dotaoss_core::control::{Act, ActionControl};
use dotaoss_core::{
    AllyUse, BodyState, CastFlags, Disposition, ItemDef, ItemTarget, OrderClass, clamp_to_map,
    dispose, hero_start_for_slot, item_def, map_of, rules,
};
use dotaoss_proto::{
    Aim, AttackTarget, Cheat, Fixed, MatchStats, NavTarget, Order, PutTarget, QueueMode,
    RejectReason, SeatOrder, SlotId, SlotOrder, SlotStats, TakeTarget, Target, Team,
};

use crate::game::{
    ActionPhase, ActionState, BookSlot, Command, Entity, Event, MatchConfig, MatchRng, OrderQueue,
    PendingCast, Queued, ResolvedOrder, Seat, UnitOrder, World, WorldOrder, in_stash, wire_id,
};
use dotaoss_core::heroes::skywrath_mage::data::SKYWRATH_MAGE_ARCANE_BOLT_V;

use super::delay::{AbilityOrderStamp, ReleasedOrder};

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
            self.take_order(given_slot, cmd, events, from_view);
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

    /// Resolves the active body a seat's order drives, rejecting a missing or substituted hero
    /// with `HeroDead` and any unowned, scripted-illusion, or substituted named unit with
    /// `NotYourUnit`.
    fn resolve_order_body(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
    ) -> Result<Entity, RejectReason> {
        let seat = self.seat(slot).ok_or(RejectReason::HeroDead)?;
        let Some(named) = named else {
            return seat
                .unit
                .filter(|&unit| !self.specialist_substituted(unit))
                .ok_or(RejectReason::HeroDead);
        };
        let unit = self.of_wire(named).ok_or(RejectReason::NotYourUnit)?;
        (!self.is_scripted_illusion(unit)
            && !self.specialist_substituted(unit)
            && (self.owner_seat_of(unit) == Some(slot)
                || (self.cheats && self.demo_shared.contains(unit) && !seat.created)
                || self.controlled_seat(slot, named).is_some()))
        .then_some(unit)
        .ok_or(RejectReason::NotYourUnit)
    }

    /// The unit an order is for, if the seat drives it. Naming nobody means
    /// the seat's own hero.
    pub fn driven_by(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
    ) -> Option<Entity> {
        self.resolve_order_body(slot, named).ok()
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

    /// Whether an order is for a seat's hero while it lies dead: naming
    /// nobody, or naming the hero itself.
    fn for_dead_hero(&self, slot: SlotId, named: Option<dotaoss_proto::EntityId>) -> bool {
        self.seat(slot).is_some_and(|seat| {
            seat.dead() && named.is_none_or(|named| seat.unit.map(wire_id) == Some(named))
        })
    }

    /// The seat at a slot, if that slot is in the match.
    pub fn seat(&self, slot: SlotId) -> Option<&Seat> {
        self.seats.iter().find(|s| s.slot == slot)
    }

    pub(super) fn stamp_ability_order(
        &self,
        cmd: &Command,
        seen: Option<u32>,
    ) -> Result<Option<AbilityOrderStamp>, RejectReason> {
        let WorldOrder::Unit(unit_order) = &cmd.order else {
            return Ok(None);
        };
        if unit_order.ability_slot().is_none() {
            return Ok(None);
        }
        let seat = self.acting_seat(cmd.slot, cmd.unit, &cmd.order);
        let Some(unit) = self.driven_by(seat, cmd.unit) else {
            return Ok(None);
        };
        let epoch = self.ability_order_epoch(unit, unit_order);
        if let (Some(book), Some(seen)) = (self.abilities.get(unit), seen) {
            let rebound = epoch != 0 && (seen < book.changed_layout_at() || seen > self.tick);
            // A bar laid out on the fly moves without an edit of the book: a
            // press from a view before it moved would land on another spell.
            let moved = seen < book.shown_bar_at();
            if rebound || moved {
                // The existing wire reason covers a slot whose old binding is gone.
                return Err(RejectReason::EmptySlot);
            }
        }
        Ok(Some(AbilityOrderStamp { unit, epoch }))
    }

    pub(super) fn check_ability_stamp(
        &self,
        order: &WorldOrder,
        stamp: Option<AbilityOrderStamp>,
    ) -> Result<(), RejectReason> {
        if let Some(AbilityOrderStamp { unit, epoch }) = stamp {
            if !self.entities.contains(unit) {
                return Err(RejectReason::NotYourUnit);
            }
            self.check_ability_world_epoch(unit, order, epoch)?;
        }
        Ok(())
    }

    fn ability_order_unit(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &WorldOrder,
    ) -> Option<Entity> {
        let is_ability = match order {
            WorldOrder::Unit(order) => order.ability_slot().is_some(),
            WorldOrder::Cheat(cheat) => {
                matches!(cheat.as_ref(), dotaoss_proto::Cheat::LearnAbility { .. })
            }
            WorldOrder::Seat(_) => false,
        };
        if !is_ability {
            return None;
        }
        let seat = self.acting_seat(slot, named, order);
        let is_learn = matches!(order, WorldOrder::Unit(order) if order.act() == Act::Learn);
        if self.for_dead_hero(seat, named) && is_learn {
            self.seat(seat).and_then(|seat| seat.unit)
        } else {
            self.driven_by(seat, named)
        }
    }

    pub(crate) fn resolve_order_slots(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: WorldOrder,
    ) -> Result<WorldOrder, RejectReason> {
        let Some(unit) = self.ability_order_unit(slot, named, &order) else {
            return Ok(order);
        };
        self.map_world_ability_order(unit, order, true)
            .ok_or(RejectReason::EmptySlot)
    }

    pub(crate) fn view_order_slots(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: WorldOrder,
    ) -> Option<WorldOrder> {
        let unit = self.ability_order_unit(slot, named, &order)?;
        self.map_world_ability_order(unit, order, false)
    }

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

    pub(super) fn validate_resolved_unit_order(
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

    fn check_world_order_inner(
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

    /// The unit an order of a seat is for, in the simulation's handles, or
    /// nothing for an order that needs no body: on one tick, a later
    /// unqueued order replaces the earlier ones of the same key.
    pub fn order_key(
        &self,
        slot: SlotId,
        named: Option<dotaoss_proto::EntityId>,
        order: &WorldOrder,
    ) -> Option<dotaoss_proto::EntityId> {
        if matches!(
            order,
            WorldOrder::Seat(_) | WorldOrder::Unit(ResolvedOrder::CraftNeutral { .. })
        ) {
            return None;
        }
        self.driven_by(self.acting_seat(slot, named, order), named)
            .map(wire_id)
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

    /// The entity a seat names on the wire, while its side's view shows it:
    /// whatever a side was shown it may name, and nothing else.
    fn seen_by(&self, seat: &Seat, named: dotaoss_proto::EntityId) -> Result<Entity, RejectReason> {
        let entity = self.of_wire(named).ok_or(RejectReason::UnknownTarget)?;
        if !self.shows(seat.team, entity) {
            return Err(RejectReason::UnknownTarget);
        }
        Ok(entity)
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

    /// The ability a unit has in a slot.
    fn slot_ability(
        &self,
        unit: Entity,
        slot: BookSlot,
    ) -> Result<crate::game::AbilityState, RejectReason> {
        self.ability_state(unit, slot)
            .ok_or(RejectReason::EmptySlot)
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
                && ((ability.id == dotaoss_proto::AbilityId::STORM_BOLT
                    && self.has_scepter(unit))
                    || (ability.id == dotaoss_proto::AbilityId::ARCANE_BOLT
                        && self.lv_int(
                            unit,
                            &SKYWRATH_MAGE_ARCANE_BOLT_V.pierce_spell_immunity,
                            0,
                        ) > 0)));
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

    fn order_while_down(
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
            && !super::item_muted_for_foreign_owner(self.owner.get(unit).copied(), &stack)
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

#[derive(Clone, Copy)]
struct CastAimFlags {
    scepter_totem: bool,
    tricks_ally_cast: bool,
    scepter_eclipse: bool,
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
