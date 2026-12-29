//! The surface a match runs a world through: what the game loop asks of it.

use dotaoss_core::{
    BodyState, CastFlags, OrderClass, clamp_to_map, hero_start_for_slot, map_of, rules,
};
use dotaoss_proto::{
    AttackTarget, Fixed, MatchStats, NavTarget, RejectReason, SlotId, SlotOrder, SlotStats, Target,
    Team,
};

use crate::game::{
    ActionPhase, ActionState, BookSlot, Command, Entity, Event, MatchConfig, MatchRng, OrderQueue,
    PendingCast, Queued, ResolvedOrder, Seat, UnitOrder, World, WorldOrder, wire_id,
};

use super::admission::{VisibleTarget, inventory_transaction};
use super::delay::ReleasedOrder;

impl World {
    /// A world at tick zero for a match, validating `cfg` without panicking.
    pub fn try_for_match(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        cfg: &MatchConfig,
        rng: MatchRng,
    ) -> Result<World, crate::game::MatchConfigError> {
        cfg.validate()?;
        Ok(Self::build_validated_match(kits, cfg, rng))
    }

    /// A world at tick zero for a match: the map standing, the setup's
    /// modifiers put on, and a seat, a hero and a courier per pick.
    pub fn for_match(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        cfg: &MatchConfig,
        rng: MatchRng,
    ) -> World {
        match Self::try_for_match(kits, cfg, rng) {
            Ok(world) => world,
            Err(error) => panic!("the match setup was refused: {error}"),
        }
    }

    fn build_validated_match(
        kits: &'static crate::game::systems::kit_calls::KitCalls,
        cfg: &MatchConfig,
        rng: MatchRng,
    ) -> World {
        let map = map_of(cfg.map);
        let mut world = World::on_map_with_rules(kits, map, cfg.rules);
        // Demo-map pinned replays compare the cached and fresh traces every tick.
        #[cfg(any(test, feature = "testing"))]
        if world.run_test_invariants() && cfg.map == dotaoss_core::DEMO_ID {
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
    pub fn seat_team_slot(&self, index: usize) -> usize {
        let seat = &self.seats[index];
        self.seats
            .iter()
            .filter(|other| other.team == seat.team && other.slot.index() < seat.slot.index())
            .count()
    }

    pub fn next_hero_start(&mut self, index: usize) -> dotaoss_proto::Vec2 {
        let team = self.seats[index].team;
        if !self.rules.use_hero_starts {
            return dotaoss_core::fountain_landing_aim(self.map, team);
        }
        let slot = self.seat_team_slot(index);
        let cursor = &mut self.next_hero_start.0[usize::from(team == Team::Dire)];
        hero_start_for_slot(self.map, team, slot, cursor)
    }

    pub fn hero_entry_position(&mut self, index: usize) -> dotaoss_proto::Vec2 {
        let aim = self.next_hero_start(index);
        let seat = &self.seats[index];
        let unit = dotaoss_core::hero_def(seat.hero).map_or(&dotaoss_core::HERO, |hero| hero.unit);
        let body = crate::game::LandingBody::of_def(unit, seat.team);
        self.open_landing_among_bodies(body, aim).unwrap_or(aim)
    }

    /// One tick of the match: the commands released for it, each checked against the state those before it left and carried
    /// out, then [`World::step`]. A completed Map2 takes no commands and advances no further. What was refused is left in
    /// [`World::refused`], and what is to be recorded added to `recorded`.
    pub fn advance_admitted_into(
        &mut self,
        released: &[ReleasedOrder],
        recorded: &mut Vec<SlotOrder>,
        events: &mut Vec<Event>,
    ) {
        if !self.begin_commands(events) {
            return;
        }
        for ReleasedOrder {
            cmd,
            recorded: as_shown,
            ability,
        } in released
        {
            let stamped = self.check_ability_stamp(&cmd.order, *ability);
            // One whose ability left its slot names nothing a record could tell.
            if stamped.is_ok()
                && let Some(order) = as_shown
            {
                recorded.push(SlotOrder {
                    slot: cmd.slot,
                    order: order.clone(),
                });
            }
            self.take_command_of(cmd, stamped, false, events);
        }
        self.tick_world_into(events);
    }

    /// Rechecks every player request in application order, including cooldowns
    /// and queue capacity, against the state left by earlier commands.
    #[cfg(any(test, feature = "testing"))]
    pub fn advance_checked(&mut self, cmds: &[Command]) -> Vec<Event> {
        let mut events = Vec::new();
        if self.begin_commands(&mut events) {
            for cmd in cmds {
                match self.cheat_from_view(cmd) {
                    Ok(cmd) => self.take_command_of(&cmd, Ok(()), true, &mut events),
                    Err(reason) => self.take_command_of(cmd, Err(reason), true, &mut events),
                }
            }
            self.tick_world_into(&mut events);
        }
        events
    }

    /// Begins a tick, or answers `false` when the match is over and takes no more commands.
    pub fn begin_commands(&mut self, events: &mut Vec<Event>) -> bool {
        self.refused.clear();
        if self.map2_finished() {
            return false;
        }
        self.mark_changed();
        self.economy_events_due(events);
        true
    }

    /// Checks a player's command and carries it out, or refuses it. A player's order to a hero it controls is carried out as
    /// that hero's seat's; a refusal still answers the player.
    fn take_command_of(
        &mut self,
        cmd: &Command,
        stamped: Result<(), RejectReason>,
        from_view: bool,
        events: &mut Vec<Event>,
    ) {
        match stamped.and_then(|()| self.admit(cmd, from_view, events)) {
            Ok(()) => self.settle_after(&cmd.order),
            Err(reason) => self.refused.push(crate::game::RefusedOrder {
                slot: cmd.slot,
                seq: cmd.seq,
                reason,
            }),
        }
    }

    /// Stat-dependent uses and casts must see a transaction given before them on the same tick,
    /// including pools rescaled by a changed attribute bonus.
    pub fn settle_after(&mut self, order: &WorldOrder) {
        if inventory_transaction(order) {
            self.settle();
        }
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

    /// What an order asks of the unit it is given to.
    pub fn order_class(&self, unit: Entity, order: &ResolvedOrder) -> OrderClass {
        let oblivion = self.passive_active(unit, dotaoss_proto::AbilityId::OBLIVION_SAVANT)
            && !self.wears_illusion(unit)
            && self.has_ability_or_innate(unit, dotaoss_proto::AbilityId::OBLIVION_SAVANT);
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
                    let keeps = oblivion
                        && id != dotaoss_proto::AbilityId::LIFE_DRAIN
                        && !def.behavior.has(dotaoss_core::Behavior::CHANNELLED);
                    let never_waits = self.casts_through_stun(unit, id)
                        || (!self.held(unit) && self.can_cast_overwhelming_odds_in_duel(unit, id));
                    OrderClass::of_ability(def, never_waits).with_keeps_channel(keeps)
                })
            }
            ResolvedOrder::Use { slot, target } => self
                .item_def_in(unit, usize::from(slot.index()))
                .map_or(OrderClass::Body, |def| {
                    let keeps = oblivion
                        && !def.behavior.has(dotaoss_core::Behavior::CHANNELLED)
                        && def.scroll().is_none();
                    OrderClass::of_item_at(def, matches!(target, dotaoss_proto::Target::Unit(_)))
                        .with_keeps_channel(keeps)
                }),
            _ if order.queues() => OrderClass::Body,
            _ => OrderClass::Bodiless,
        }
    }

    /// What a unit is in the middle of as an order of `class` comes.
    pub fn body_state(&self, unit: Entity, class: OrderClass) -> BodyState {
        BodyState {
            // The user of a Wind Waker walks inside its cyclone, and can do nothing else there.
            stunned: if class == OrderClass::Body {
                self.held_cannot_walk(unit)
            } else {
                self.held(unit) || self.command_locked(unit)
            },
            casting: self.is_casting(unit),
            channelling: self.is_channelling(unit),
            busy: !self.order_done(unit),
            queued: self.has_queued(unit),
        }
    }

    /// The cast an order makes when what it casts or uses goes off beside
    /// whatever the body is doing: Dota's `DOTA_ABILITY_BEHAVIOR_IMMEDIATE`,
    /// a toggle switched in the middle of a channel, or an immediate
    /// unit-targeted item used alongside an active channel.
    pub fn immediate_cast(&self, unit: Entity, order: &ResolvedOrder) -> Option<PendingCast> {
        let beside = match self.order_class(unit, order) {
            OrderClass::Cast(cast) => {
                cast.immediate
                    || ((cast.toggle || cast.unit_immediate) && self.is_channelling(unit))
            }
            OrderClass::Halt | OrderClass::Bodiless | OrderClass::Body => false,
        };
        beside.then(|| cast_of(order)).flatten()
    }

    /// Whether an order casts an ability Dota marks
    /// `DOTA_ABILITY_BEHAVIOR_DONT_CANCEL_CHANNEL`: a cast order of it, or an
    /// order at a map objective whose hidden ability it is.
    pub fn keeps_channel(&self, unit: Entity, order: &ResolvedOrder) -> bool {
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
    pub fn set_off_this_tick(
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
    pub fn going_off(&self, unit: Entity) -> usize {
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
    pub fn forget_waiting(&mut self, unit: Entity) {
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
    pub fn take_waiting(&mut self, unit: Entity, at: usize) -> Option<Queued> {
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
            resumed: false,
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
    pub fn wait_in_turn(
        &mut self,
        seat: SlotId,
        giver: SlotId,
        unit: Entity,
        order: ResolvedOrder,
        seq: u32,
    ) {
        let going_off = self.going_off(unit);
        let held = self.held(unit) || self.command_locked(unit);
        let mut waiting = self.waiting.remove(unit).unwrap_or_default();
        waiting.keep(|at, earlier| {
            at < going_off
                || (order.is_cast()
                    && earlier.order.is_cast()
                    && !(held && self.displaces_held_cast(unit, &order, &earlier.order)))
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
    pub fn take_place_in_queue(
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

    pub fn clear_displaced_orders(&mut self, unit: Entity) {
        if let Some(orders) = self.orders.get_mut(unit) {
            orders.demoted = None;
            orders.immediate = None;
        }
        self.interrupt_inner(
            unit,
            &ResolvedOrder::Move {
                target: NavTarget::None,
            },
            false,
        );
        self.target.remove(unit);
        self.queue.remove(unit);
        self.set_order(unit, UnitOrder::Stand);
        self.forget_walk(unit);
    }

    /// What an order to the body breaks off: the action under way, as an
    /// animation cancel, a held cast, and an errand.
    pub fn interrupt(&mut self, unit: Entity, order: &ResolvedOrder) {
        self.interrupt_inner(unit, order, true);
    }

    fn interrupt_inner(&mut self, unit: Entity, order: &ResolvedOrder, from_player_order: bool) {
        self.forget_waiting(unit);
        let stopped_channel = if from_player_order
            && matches!(
                order,
                ResolvedOrder::Move {
                    target: NavTarget::None
                } | ResolvedOrder::Attack {
                    target: AttackTarget::None
                }
            ) {
            match self.action.get(unit).map(|action| action.state) {
                Some(ActionState::CastAbility {
                    slot,
                    phase: ActionPhase::During { .. },
                    ..
                }) => Some(self.ability_in(unit, slot)),
                _ => None,
            }
        } else {
            None
        };
        self.cancel_action(unit);
        if let Some(ability) = stopped_channel {
            self.trigger_last_word_after_channel(unit, ability);
        }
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
    pub fn take_body_order(
        &mut self,
        unit: Entity,
        order: ResolvedOrder,
        mark: Option<&VisibleTarget>,
    ) {
        // What the order broke off may have taken it off the map.
        let mark = mark
            .map(VisibleTarget::entity)
            .filter(|&mark| self.entities.contains(mark));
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
                let Some(mark) = mark else {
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
                        self.take_from_afar(unit, mark);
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
                self.put_item_to(unit, usize::from(slot.index()), target, mark);
                return;
            }
            ResolvedOrder::Take { .. } => {
                if let Some(mark) = mark {
                    self.take_from_afar(unit, mark);
                }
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
pub struct TeamKnownWorld<'a> {
    world: &'a World,
    team: Team,
}

impl<'a> TeamKnownWorld<'a> {
    pub fn new(world: &'a World, team: Team) -> Self {
        Self { world, team }
    }

    /// Nearest tree known to `self.team` within `radius` of `pos`.
    pub fn nearest_known_tree(
        &self,
        pos: dotaoss_proto::Vec2,
        radius: dotaoss_proto::Fixed,
    ) -> Option<(dotaoss_proto::Vec2, Option<u32>)> {
        self.world.trees.nearest_known(self.team, pos, radius)
    }

    /// Whether `pos` is clear according to static terrain, standing structures,
    /// and the forest as `self.team` last saw it (never live fogged trees).
    pub fn stands_clear_known(&self, pos: dotaoss_proto::Vec2) -> bool {
        let tree_radius = dotaoss_core::rules::units(dotaoss_core::rules::TREE_RADIUS);
        self.world.clearance.walkable(pos)
            && self.world.tree_clearance.stands_clear(pos)
            && self.nearest_known_tree(pos, tree_radius).is_none()
    }

    /// Whether `body` can land at `pos` according to static terrain, standing
    /// structures, static team base blockers, and team-known trees.
    pub fn landing_clear_known(
        &self,
        body: crate::game::LandingBody,
        pos: dotaoss_proto::Vec2,
    ) -> bool {
        self.stands_clear_known(pos) && self.world.map_placement_clear(body, pos)
    }
}

impl World {
    pub fn known_world(&self, team: Team) -> TeamKnownWorld<'_> {
        TeamKnownWorld::new(self, team)
    }
}

/// The cast an order asks for, whatever it is.
pub const fn cast_of(order: &ResolvedOrder) -> Option<PendingCast> {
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
