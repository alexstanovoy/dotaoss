//! Walking: where an entity is going, the route and the plan that take it
//! there, and the step it takes this tick.

use dotaoss_core::{
    clamp_to_map, engine_constants, facing_gap, facing_towards, isqrt64, move_towards, per_tick,
    point_ahead, point_along, rules, turn_step_curve,
};
use dotaoss_proto::{Angle, Fixed, Target, Team, Vec2};

use crate::game::{
    ActionPhase, ActionState, Blocked, Entity, LocalAsk, LocalScratch, Obstacles, PendingCast,
    Plan, Planner, Route, Trace, Turn, UnitOrder, World, plan_local_into, plan_radius,
};

use crate::profile::Phase;

/// Headings a wall-tracing walker tries, a sixteenth of a turn apart.
/// Approximation: Dota's short pather traces walls in continuous space; the
/// sixteen headings are ours.
const TRACE_HEADINGS: u16 = 16;
/// A sixteenth of a turn in brads.
const TRACE_TURN_BRADS: u16 = 4096;
/// Dota `m_flFollowRange` (~100u): minimum stopping distance for `UnitOrder::Follow`.
const FOLLOW_RANGE: i32 = 100;

impl World {
    pub fn walking_field(&self, entity: Entity) -> &crate::game::Clearance {
        if self
            .stats
            .get(entity)
            .is_some_and(|stats| stats.tree_walking)
        {
            &self.tree_clearance
        } else {
            &self.clearance
        }
    }

    /// Movement flight does not imply flying vision.
    pub fn pathing_flight(&self, entity: Entity) -> bool {
        self.stats
            .get(entity)
            .is_some_and(|stats| stats.flies || stats.unobstructed_movement)
            || self.def.get(entity).is_some_and(|def| def.0.pathing_flight)
    }

    /// 7.42 lets wild neutrals travel through either base's gates. Controlled creeps
    /// and summoned units still use the gate permissions of their side.
    pub fn walking_base_blockers(&self, entity: Entity) -> &'static [dotaoss_core::BaseBlockerDef] {
        if self.neutral.contains(entity)
            && self.team.get(entity) == Some(&Team::Neutral)
            && !self.owner.contains(entity)
            && !self.expiry.contains(entity)
        {
            &[]
        } else {
            self.active_base_blockers()
        }
    }

    /// The ground and map bodies this particular unit meets while walking.
    pub fn walking_obstacles<'a>(
        &'a self,
        entity: Entity,
        extra: &'a [(Vec2, Fixed)],
    ) -> Obstacles<'a> {
        Obstacles {
            field: self.walking_field(entity),
            extra,
            base_blockers: self.walking_base_blockers(entity),
            team: self.team.get(entity).copied().unwrap_or(Team::Neutral),
            fissures: &self.fissures,
            skip_fissure_of: None,
        }
    }

    /// Returns separate pathing capability bits for `entity`:
    /// bit 0 = flight/unobstructed terrain crossing, bit 1 = tree-walking.
    pub fn pathing_capabilities(&self, entity: Entity) -> u8 {
        let flight = u8::from(self.pathing_flight(entity));
        let tree_walk = u8::from(
            self.stats
                .get(entity)
                .is_some_and(|stats| stats.tree_walking),
        );
        flight | (tree_walk << 1)
    }

    pub fn landing_deferred(&self, unit: Entity) -> bool {
        self.is_out_of_world(unit)
            || self.has_forced_motion(unit)
            || self.is_tree_perched(unit)
            || self.is_cart_passenger(unit)
            || self.is_supernova_passenger(unit)
            || self.is_swallowed(unit)
            || self.is_infesting(unit)
    }

    pub fn record_pending_landing(
        &mut self,
        unit: Entity,
        now_caps: u8,
        tree_radius: i32,
        last_valid: Option<Vec2>,
    ) {
        const PENDING: u8 = 1 << 2;
        let state = crate::game::systems::item_runtime::PathingCapState {
            entity: unit,
            caps: now_caps | PENDING,
            tree_radius,
            last_valid,
        };
        match self
            .motion_assist
            .pathing_caps
            .binary_search_by_key(&unit, |s| s.entity)
        {
            Ok(idx) => {
                let slot = &mut self.motion_assist.pathing_caps[idx];
                slot.caps = now_caps | PENDING;
                slot.tree_radius = slot.tree_radius.max(tree_radius);
                if last_valid.is_some() {
                    slot.last_valid = last_valid;
                }
            }
            Err(idx) => self.motion_assist.pathing_caps.insert(idx, state),
        }
    }

    /// Resolves flight and tree-walking capability losses after stats and movement settle,
    /// retaining pending landing across carry, hook, or banish until the owning motion ends.
    pub fn resolve_free_pathing_transitions(&mut self) {
        const FLIGHT: u8 = 1 << 0;
        const PENDING: u8 = 1 << 2;
        let mut prev = std::mem::take(&mut self.motion_assist.pathing_caps);
        let mut next = std::mem::take(&mut self.pathing_caps_scratch);
        next.clear();
        let mut to_settle = Vec::new();
        for entity in self.entities.iter() {
            if !self.alive(entity) {
                continue;
            }
            let now_caps = self.pathing_capabilities(entity);
            let old = prev
                .binary_search_by_key(&entity, |s| s.entity)
                .ok()
                .map(|i| prev[i]);
            let prev_caps = old.map_or(0, |s| s.caps & !PENDING);
            let was_pending = old.is_some_and(|s| (s.caps & PENDING) != 0);
            let lost_cap = (prev_caps & !now_caps) != 0;
            // Nothing was lost and nothing is to be remembered: no need to judge the landing, which is slow.
            if now_caps == 0 && !was_pending && !lost_cap {
                continue;
            }
            let prev_radius = old.map_or(0, |s| s.tree_radius);
            let last_valid = self
                .pos(entity)
                .filter(|&at| self.landing_clear(entity, at))
                .or_else(|| old.and_then(|s| s.last_valid));
            if (now_caps & FLIGHT) != 0 || (now_caps != 0 && !(was_pending || lost_cap)) {
                next.push(crate::game::systems::item_runtime::PathingCapState {
                    entity,
                    caps: now_caps,
                    tree_radius: 0,
                    last_valid,
                });
            } else if was_pending || lost_cap {
                if now_caps != 0 {
                    next.push(crate::game::systems::item_runtime::PathingCapState {
                        entity,
                        caps: now_caps,
                        tree_radius: 0,
                        last_valid,
                    });
                }
                to_settle.push((entity, prev_radius, last_valid));
            }
        }
        self.motion_assist.pathing_caps = next;
        prev.clear();
        self.pathing_caps_scratch = prev;
        for (entity, radius, last_valid) in to_settle {
            self.settle_free_pathing_with_fallback(
                entity,
                (radius > 0).then_some(radius),
                last_valid,
            );
        }
    }

    /// Hook called when a single unit's free-pathing state ends outside the tick sweep.
    pub fn on_free_pathing_ended(&mut self, unit: Entity) {
        self.settle_free_pathing_end(unit, None);
    }

    /// Revalidates terrain placement against `unit`'s remaining capabilities after losing flight
    /// or tree-walking, deferring cleanly while banished, carried, or hooked.
    pub fn settle_free_pathing_end(&mut self, unit: Entity, tree_radius_override: Option<i32>) {
        let last_valid = self
            .motion_assist
            .pathing_caps
            .binary_search_by_key(&unit, |s| s.entity)
            .ok()
            .and_then(|idx| self.motion_assist.pathing_caps[idx].last_valid);
        self.settle_free_pathing_with_fallback(unit, tree_radius_override, last_valid);
    }

    fn settle_free_pathing_with_fallback(
        &mut self,
        unit: Entity,
        tree_radius_override: Option<i32>,
        last_valid: Option<Vec2>,
    ) {
        const FLIGHT: u8 = 1 << 0;
        const TREE_WALK: u8 = 1 << 1;
        if !self.alive(unit)
            || self.structure(unit)
            || self.kind.get(unit) == Some(&dotaoss_proto::UnitKind::Ward)
        {
            return;
        }
        let now_caps = self.pathing_capabilities(unit);
        if (now_caps & FLIGHT) != 0 {
            return;
        }
        let radius = tree_radius_override.unwrap_or(0);
        if self.landing_deferred(unit) {
            self.record_pending_landing(unit, now_caps, radius, last_valid);
            return;
        }
        let Some(pos) = self.pos(unit) else {
            return;
        };
        if (now_caps & TREE_WALK) != 0 {
            if !self.tree_walk_landing_clear(unit, pos)
                && self
                    .land_forced_move_safe(unit, pos, true, last_valid)
                    .is_none()
            {
                self.record_pending_landing(unit, now_caps, radius, last_valid);
            }
            return;
        }
        if radius > 0 {
            self.fell_trees_along(pos, pos, radius, unit);
        } else if !self.landing_clear(unit, pos) {
            let collision = self
                .hull
                .get(unit)
                .map_or(rules::HERO_COLLISION, |h| h.collision.to_int().max(1));
            self.fell_trees_along(pos, pos, collision + rules::TREE_RADIUS + 16, unit);
        }
        if !self.landing_clear(unit, pos)
            && self
                .land_forced_move_safe(unit, pos, false, last_valid)
                .is_none()
        {
            self.record_pending_landing(unit, now_caps, radius, last_valid);
        }
    }

    pub fn land_forced_move_safe(
        &mut self,
        entity: Entity,
        desired: Vec2,
        tree_walk: bool,
        fallback: Option<Vec2>,
    ) -> Option<Vec2> {
        let landing = self
            .resolve_safe_landing_for(entity, desired, tree_walk)
            .or_else(|| {
                fallback.and_then(|at| self.resolve_safe_landing_for(entity, at, tree_walk))
            })?;
        if let Some(transform) = self.transform.get_mut(entity) {
            transform.step_to(landing);
        }
        self.forget_walk(entity);
        Some(landing)
    }

    pub fn land_forced_move(&mut self, entity: Entity, desired: Vec2) -> Vec2 {
        self.ensure_stats(entity);
        let landing = self.settle_landing_for(entity, desired).at;
        if let Some(transform) = self.transform.get_mut(entity) {
            transform.step_to(landing);
        }
        self.forget_walk(entity);
        landing
    }

    /// Turns and steps everything that has somewhere to be.
    pub fn walk_bodies(&mut self) {
        let _profile = self.scope(Phase::Walk);
        self.judge_before_the_walk();
        self.lay_bodies();
        self.bodies.walked_at = Some(self.tick);
        self.modifiers.set_walked_this_tick(true);
        let mut scratch = std::mem::take(&mut self.local_scratch);
        let entities = self.take_entity_snapshot();
        let abilities_move = self.abilities_move_bodies();
        for entity in entities.iter().copied() {
            // Every mover begins the tick standing; a step taken below
            // says otherwise.
            if let Some(motion) = self.motion.get_mut(entity) {
                motion.delta = Vec2::ZERO;
                motion.still = motion.still.saturating_add(1);
            }
            self.walk_one(entity, abilities_move, &mut scratch);
        }
        self.recycle_entity_snapshot(entities);
        self.local_scratch = scratch;
        self.end_the_walk();
    }

    /// One entity's tick of walking, as its [`World::walk_goal`] says.
    fn walk_one(&mut self, entity: Entity, abilities_move: bool, scratch: &mut LocalScratch) {
        debug_assert!(abilities_move || !self.abilities_move_bodies());
        self.note_cast_gap(entity);
        self.drop_overtaken_turn(entity);
        self.advance_patrol_waypoint(entity);
        let mut goal = self.walk_goal(entity, abilities_move);
        if self.displaced(entity) {
            goal = goal.in_place();
        }
        match goal {
            Goal::Flee(from) => self.flee(entity, from, scratch),
            Goal::Stand => {
                if !self.gazed_by_sinister_gaze(entity)
                    && let Some(motion) = self.motion.get_mut(entity)
                {
                    motion.angular_vel = 0;
                }
                self.stand(entity);
            }
            Goal::Face(at) => {
                if !self.acts_without_turning(entity) {
                    self.turn_to(entity, at);
                }
                self.stand(entity);
            }
            Goal::Turn(heading) => {
                self.turn_to_heading(entity, heading);
                self.stand(entity);
            }
            Goal::Walk(dest, arrive) => self.walk_toward(entity, dest, arrive, scratch),
            Goal::Straight(dest) => self.walk_straight(entity, dest),
            Goal::FleeTo(dest) => self.walk_straight_or_around(entity, dest, scratch),
        }
    }

    /// Whether a push has hold of an entity's body: it turns as it was told, but takes no step of
    /// its own until the push ends.
    fn displaced(&self, entity: Entity) -> bool {
        self.push
            .get(entity)
            .is_some_and(|push| push.kind == crate::game::PushKind::Displace)
            || self.forced_steps.binary_search(&entity).is_ok()
    }

    /// Standing with nothing to walk to, an entity finishes coming round to the heading it was last
    /// turning to: a stop ends the walk and not the turn, and a stun only holds it up (Dota 7.42a,
    /// build 7029).
    fn finish_turn_goal(&self, entity: Entity) -> Goal {
        self.orders
            .get(entity)
            .and_then(|orders| orders.turning_to)
            .map_or(Goal::Stand, |turn| Goal::Turn(turn.heading))
    }

    /// Forgets the unfinished turn of a body that something else has set facing another way.
    fn drop_overtaken_turn(&mut self, entity: Entity) {
        let turn = self.orders.get(entity).and_then(|orders| orders.turning_to);
        if turn.is_some_and(|turn| self.facing_of(entity) != turn.left_at) {
            self.drop_turning_to(entity);
        }
    }

    pub fn drop_turning_to(&mut self, entity: Entity) {
        if let Some(orders) = self.orders.get_mut(entity)
            && orders.turning_to.is_some()
        {
            orders.turning_to = None;
        }
    }

    /// Whether an entity comes round at all when it is told to face somewhere.
    pub fn turns_to_face(&self, entity: Entity) -> bool {
        !self.acts_without_turning(entity)
            && !self.facing_locked(entity)
            && self
                .stats
                .get(entity)
                .is_some_and(|stats| stats.turn_rate != 0)
    }

    /// Gives a heading to an entity whose cast has carried it off before it came round to it: it
    /// goes on turning, at its own rate, and one that cannot turn takes it at once.
    pub fn face_after_leap(&mut self, entity: Entity, heading: Angle) {
        let left_at = self.facing_of(entity);
        if self.turns_to_face(entity)
            && let Some(orders) = self.orders.get_mut(entity)
        {
            orders.turning_to = Some(Turn { heading, left_at });
        } else if let Some(transform) = self.transform.get_mut(entity) {
            transform.facing = heading;
        }
    }

    fn turn_to_heading(&mut self, entity: Entity, heading: Angle) {
        let rate = self.stats.get(entity).map_or(0, |stats| stats.turn_rate);
        if self.turns_to_face(entity) {
            self.turn_entity_towards(entity, heading, rate);
        } else {
            self.drop_turning_to(entity);
        }
    }

    /// Notes how far off the aim of its pending cast an entity stands before this tick turns it:
    /// Dota judges the start of a cast by the facing a tick begins with.
    fn note_cast_gap(&mut self, entity: Entity) {
        let gap = self.pending_cast(entity).and_then(|pending| {
            let spot = self.cast_spot(entity, pending)?;
            let at = self.transform.get(entity)?;
            (at.pos != spot).then(|| facing_gap(at.facing, facing_towards(at.pos, spot)))
        });
        if let Some(orders) = self.orders.get_mut(entity)
            && orders.pending_gap != gap
        {
            orders.pending_gap = gap;
        }
    }

    fn advance_patrol_waypoint(&mut self, entity: Entity) {
        let Some(UnitOrder::Patrol {
            from,
            to,
            returning,
        }) = self.orders.get(entity).map(|o| o.current)
        else {
            return;
        };
        if self.target_of(entity).is_some() {
            return;
        }
        let waypoint = if returning { from } else { to };
        let arrived = self.pos(entity).is_some_and(|at| {
            at == waypoint
                || at.within(waypoint, rules::units(rules::WAYPOINT_RADIUS))
                || self
                    .route
                    .get(entity)
                    .is_some_and(|r| r.done && r.goal == Some(waypoint))
        });
        if arrived {
            if let Some(orders) = self.orders.get_mut(entity) {
                orders.current = UnitOrder::Patrol {
                    from,
                    to,
                    returning: !returning,
                };
            }
            self.forget_walk(entity);
        }
    }

    /// What an entity's state has it do with its body this tick.
    ///
    /// Feared, it runs from whoever put the fear on. Held or channelling it
    /// stands, and so does a disarmed neutral; rooted, it stands too but
    /// comes round to the aim of a cast it was ordered to make, or else to
    /// what it is set on, to swing at it. Mid-swing, or
    /// casting, it stands and comes round to what it acts on. A cast aimed
    /// further off than it reaches walks it in, and one in reach comes
    /// round to its aim before it begins. Past that, what it is set on
    /// decides: in reach it stands and comes round to it, out of reach it
    /// walks at it. Only with nothing to fight does it walk where it was
    /// told.
    fn walk_goal(&self, entity: Entity, abilities_move: bool) -> Goal {
        let steered = abilities_move
            || self
                .modifiers
                .get(entity)
                .is_some_and(|on_it| on_it.state_cache().steered);
        debug_assert!(
            steered || self.carried_goal(entity).is_none() && self.compelled_goal(entity).is_none(),
            "something steers {entity:?} that neither a mark nor a table of moving bodies tells of"
        );
        if steered && let Some(goal) = self.carried_goal(entity) {
            return goal;
        }
        if self.walk_held_stunned(entity) {
            return Goal::Stand;
        }
        if steered && let Some(goal) = self.compelled_goal(entity) {
            return goal;
        }
        self.ordinary_walk_goal(entity)
    }

    /// Whether any ability that moves bodies by itself is under way. Almost always none is, and then nobody has to be
    /// asked whether it is theirs.
    fn abilities_move_bodies(&self) -> bool {
        let (phoenix, bex, pangolier) = (&self.phoenix, &self.bex, &self.pangolier);
        let (ember, dawnbreaker) = (&self.ember_spirit, &self.dawnbreaker);
        !(phoenix.novas.is_empty()
            && phoenix.dives.is_empty()
            && phoenix.rays.is_empty()
            && self.owned_effects.records.searing_swoops.is_empty()
            && pangolier.swashbuckles.is_empty()
            && pangolier.hops.is_empty()
            && pangolier.rolls.is_empty()
            && pangolier.rollups.is_empty()
            && self.kez.rushes.is_empty()
            && self.kez.impales.is_empty()
            && bex.shrieks.is_empty()
            && bex.howling_masses.is_empty()
            && bex.grasp_pulls.is_empty()
            && ember.sleights.is_empty()
            && ember.dashes.is_empty()
            && ember.dash_landed_at.is_empty()
            && self.magnataur.skewers.is_empty()
            && self.storm_spirit.zips.is_empty()
            && self.huskar.leaps.is_empty()
            && dawnbreaker.starbreakers.is_empty()
            && dawnbreaker.hammers.is_empty()
            && dawnbreaker.guardians.is_empty()
            && self.primal_beast.onslaughts.is_empty()
            && self.hoodwink.sharpshooters.is_empty()
            && self.centaur.carts.is_empty())
    }

    /// The aim of a cast that an entity was ordered to make and comes round to between actions.
    fn cast_aim(&self, entity: Entity) -> Option<Vec2> {
        self.pending_cast(entity)
            .filter(|&cast| {
                self.acting_on(entity).is_none() && !self.ignores_cast_angle(entity, cast)
            })
            .and_then(|pending| self.cast_spot(entity, pending))
    }

    /// What an entity does while an ability has hold of its body: it takes no step of its own, though some abilities let
    /// it come round to a cast.
    fn carried_goal(&self, entity: Entity) -> Option<Goal> {
        if self.is_supernova_passenger(entity) {
            return Some(
                self.supernova_pending_cast(entity)
                    .and_then(|pending| self.cast_spot(entity, pending))
                    .map_or(Goal::Stand, Goal::Face),
            );
        }
        if self.bex_allows_cast_facing(entity) {
            return Some(self.cast_aim(entity).map_or(Goal::Stand, Goal::Face));
        }
        if self.is_phoenix_diving(entity)
            || self.is_searing_swooping(entity)
            || self.is_phoenix_sun_raying(entity)
            || self.pangolier_owns_movement(entity)
            || self.kez_owns_movement(entity)
            || self.bex_owns_movement(entity)
        {
            return Some(Goal::Stand);
        }
        if self.is_sleight_of_fisting(entity) {
            return Some(self.cast_aim(entity).map_or(Goal::Stand, Goal::Face));
        }
        let held = self.armageddon_owns_movement(entity)
            || self.is_swallowed(entity)
            || self.is_charging_of_darkness(entity)
            || self.is_infesting(entity)
            || self.is_skewering(entity)
            || self.is_ball_lightning_active(entity)
            || self.is_life_breaking(entity)
            || self.is_fire_remnant_dashing(entity)
            || self.blocks_normal_walk_dawnbreaker(entity)
            || self.is_onslaught_active(entity)
            || self.gazed_by_sinister_gaze(entity)
            || self.pulled_by_aether_remnant(entity)
            || self.is_timber_chaining(entity)
            || self.is_hoodwink_sharpshooting(entity);
        held.then_some(Goal::Stand)
    }

    /// What an entity that is not stunned does when something other than its orders decides: the cart it rides in, a
    /// fear, a mesmerizing wheel, a taunt, a duel, or the druid a bear fetches for.
    fn compelled_goal(&self, entity: Entity) -> Option<Goal> {
        let walk_or_face = |pos, reach| {
            if self.walk_held_rooted(entity) {
                Goal::Face(pos)
            } else {
                Goal::Walk(pos, reach)
            }
        };
        if self.is_cart_passenger(entity) {
            // It rides, and only comes round to what it attacks or casts at.
            return self
                .walk_before_standing_order(entity)
                .or(Some(Goal::Stand));
        }
        if self.feared(entity) {
            if let Some(fountain) = self.terrorize_flee_pos(entity) {
                return Some(Goal::Walk(fountain, Fixed::ZERO));
            }
            if let Some(spot) = self.dead_shot_flee_pos(entity) {
                return Some(Goal::FleeTo(spot));
            }
            return Some(self.flees_from(entity).map_or(Goal::Stand, Goal::Flee));
        }
        if let Some(pos) = self.mesmerized_destination(entity) {
            return Some(walk_or_face(pos, rules::units(24)));
        }
        if let Some(taunter) = self
            .taunted_by(entity)
            .or_else(|| self.duel_opponent(entity))
        {
            return Some(self.pos(taunter).map_or(Goal::Stand, |pos| {
                walk_or_face(pos, self.attack_reach(entity, taunter, pos))
            }));
        }
        self.fetch_destination(entity)
            .map(|pos| walk_or_face(pos, rules::units(150)))
    }

    fn walk_held_stunned(&self, entity: Entity) -> bool {
        self.held_cannot_walk(entity)
            || self
                .walk_hold_on_expiry
                .binary_search_by_key(&entity, |&(e, _)| e)
                .is_ok_and(|idx| self.walk_hold_on_expiry[idx].1)
    }

    fn walk_held_rooted(&self, entity: Entity) -> bool {
        self.rooted(entity)
            || self
                .walk_hold_on_expiry
                .binary_search_by_key(&entity, |&(e, _)| e)
                .is_ok()
    }

    fn ordinary_walk_goal(&self, entity: Entity) -> Goal {
        if self.is_channelling(entity)
            && self
                .channel_policy(entity)
                .is_none_or(|policy| policy.move_speed_pct == 0)
        {
            // A channel goes on coming round to the unit or point it was aimed at.
            return self
                .acting_on(entity)
                .flatten()
                .and_then(|on| self.pos(on))
                .or_else(|| self.acting_aim(entity))
                .map_or(Goal::Stand, Goal::Face);
        }
        if self.disarmed(entity) && self.neutral.get(entity).is_some() {
            return Goal::Stand;
        }
        if let Some(goal) = self.walk_before_standing_order(entity) {
            return goal;
        }
        let holding = matches!(
            self.orders.get(entity).map(|o| o.current),
            Some(UnitOrder::Hold)
        );
        match self.closing_on(entity) {
            // Holding, it comes round to what it is set on but never leaves
            // the spot it was left on.
            Some((at, _)) if holding => Goal::Face(at),
            Some((at, reach)) => Goal::Walk(at, reach),
            None => match self.orders.get(entity).map(|o| o.current) {
                Some(UnitOrder::Direction { by }) => self
                    .pos(entity)
                    .map_or(Goal::Stand, |from| Goal::Straight(ahead_along(from, by))),
                Some(order) => destination(&order).map_or_else(
                    || self.finish_turn_goal(entity),
                    |dest| Goal::Walk(dest, Fixed::ZERO),
                ),
                None => Goal::Stand,
            },
        }
    }

    fn walk_before_standing_order(&self, entity: Entity) -> Option<Goal> {
        let set_on = || self.target_of(entity).and_then(|on| self.pos(on));
        if self.walk_held_rooted(entity) {
            // A root stops the walk, not the turn: a cast it was ordered to
            // make comes first between actions, as it would unrooted.
            return Some(
                self.cast_aim(entity)
                    .or_else(set_on)
                    .or_else(|| self.rooted_order_aim(entity))
                    .map_or(Goal::Stand, Goal::Face),
            );
        }
        if self
            .channel_policy(entity)
            .is_none_or(|policy| policy.move_speed_pct == 0)
            && let Some(face) = self.acting_on(entity)
        {
            return Some(
                face.and_then(|on| self.pos(on))
                    .or_else(|| self.acting_aim(entity))
                    .map_or(Goal::Stand, Goal::Face),
            );
        }
        if let Some(forced) = self.little_friend(entity) {
            return Some(self.little_friend_goal(entity, forced));
        }
        if let Some(pending) = self.pending_cast(entity)
            && let Some(aim) = self.cast_spot(entity, pending)
        {
            let reach = self.cast_reach(entity, pending);
            if self.ignores_cast_angle(entity, pending) && !self.cast_out_of_reach(entity) {
                return Some(Goal::Stand);
            }
            // An aim in reach is faced before the cast begins, so a cast
            // with no reach of its own comes round to it as well.
            return Some(if reach > 0 {
                Goal::Walk(aim, rules::units(reach))
            } else {
                Goal::Face(aim)
            });
        }
        None
    }

    fn rooted_order_aim(&self, entity: Entity) -> Option<Vec2> {
        match self.orders.get(entity)?.current {
            UnitOrder::Move { pos } | UnitOrder::AttackMove { pos } => Some(pos),
            UnitOrder::Direction { by } => self.pos(entity).map(|from| ahead_along(from, by)),
            _ => None,
        }
    }

    fn little_friend_goal(&self, creep: Entity, forced: crate::game::LittleFriendOrder) -> Goal {
        if self.may_attack_on_order(creep, forced.target) {
            self.pos(forced.target).map_or(Goal::Stand, |at| {
                Goal::Walk(at, self.attack_reach(creep, forced.target, at))
            })
        } else {
            forced
                .last_seen
                .map_or(Goal::Stand, |at| Goal::Walk(at, Fixed::ZERO))
        }
    }

    /// Whether an entity is walking this tick: its walk is not over
    /// ([`World::walk_unfinished`]) and it took its last step. A body that
    /// is not is stationary, and every walker's short pather lays its way
    /// round it (Liquipedia, *Pathfinding*): one that could not take its last
    /// step, pressed against others or the ground, stands there as much as
    /// one told to.
    pub fn walking(&self, entity: Entity) -> bool {
        self.walk_unfinished(entity)
            && self
                .motion
                .get(entity)
                .is_none_or(|motion| motion.stalled == 0)
    }

    /// Whether an entity with its walk ahead of it stood this tick coming
    /// round onto its way (Liquipedia, *Turn Rate*), neither stepping nor
    /// stopped by anything it walked into since its last step.
    pub fn turning_on_the_spot(&self, entity: Entity) -> bool {
        self.walk_unfinished(entity)
            && self
                .motion
                .get(entity)
                .is_some_and(|motion| motion.delta == Vec2::ZERO && motion.stalled == 0)
    }

    /// Whether an entity's orders still walk it somewhere it has not got to:
    /// its goal is a walk it has neither finished, by reaching the spot, nor
    /// ended, by its route coming as near as it gets. A walker held up for
    /// now still has its walk ahead of it.
    pub fn walk_unfinished(&self, entity: Entity) -> bool {
        let Some(from) = self.pos(entity) else {
            return false;
        };
        match self.walk_goal(entity, self.abilities_move_bodies()) {
            Goal::Flee(_) | Goal::Straight(_) | Goal::FleeTo(_) => true,
            Goal::Stand | Goal::Face(_) | Goal::Turn(_) => false,
            Goal::Walk(dest, arrive) => {
                from != dest
                    && !(arrive > Fixed::ZERO && from.within(dest, arrive))
                    && !self
                        .route
                        .get(entity)
                        .is_some_and(|route| route.done && route.goal == Some(dest))
            }
        }
    }

    /// What an entity mid-action comes round to, when an action roots it:
    /// what a swing was begun against, while it is being begun; what it is
    /// set on now, while it recovers; what a cast is aimed at, if a unit.
    fn acting_on(&self, entity: Entity) -> Option<Option<Entity>> {
        match self.action.get(entity).map(|action| action.state) {
            Some(ActionState::Attack { target, .. })
                if self.static_link_target(entity) == Some(target) =>
            {
                None
            }
            Some(ActionState::Attack {
                target,
                phase: ActionPhase::Before { .. },
            }) => Some(
                (self.little_friend(entity).is_none() || self.can_see_of(entity, target))
                    .then_some(target),
            ),
            Some(ActionState::Attack { .. }) => Some(self.target_of(entity)),
            Some(ActionState::CastAbility { target, .. } | ActionState::UseItem { target, .. }) => {
                Some(match target {
                    Target::Unit(target) | Target::VectorUnit { unit: target, .. } => {
                        self.of_wire(target).filter(|&on| {
                            self.team
                                .get(entity)
                                .copied()
                                .is_none_or(|side| self.seen_as_the_walk_began(side, on))
                        })
                    }
                    _ => None,
                })
            }
            Some(ActionState::Ready) | None => None,
        }
    }

    /// The point a cast under way was aimed at, which its caster goes on coming round to through
    /// the cast point and the channel: Dota's server turns a hook's caster on to the point the
    /// hook is thrown at, and a reader of a Town Portal Scroll on to where it carries him
    /// (Dota 7.42a build 6997).
    fn acting_aim(&self, entity: Entity) -> Option<Vec2> {
        let pending = match self.action.get(entity)?.state {
            ActionState::CastAbility { slot, target, .. } => PendingCast::Ability { slot, target },
            ActionState::UseItem { slot, target, .. } => PendingCast::Item { slot, target },
            ActionState::Ready | ActionState::Attack { .. } => return None,
        };
        if self.ignores_cast_angle(entity, pending) {
            return None;
        }
        match pending.target() {
            // A scroll read at no point goes on facing the fountain it carries to.
            Target::Pos(_) | Target::Vector { .. } | Target::None => {
                self.cast_spot(entity, pending)
            }
            Target::Unit(_) | Target::VectorUnit { .. } => None,
        }
    }

    /// Where the one an entity is set on stands, and how near it comes to
    /// it: to its reach for something it may strike, until the bodies touch
    /// for something it follows on an order.
    ///
    /// Orders are tended on the tick's sight, and what the chaser is set on
    /// may slip out of it before the next walk (a blink, a teleport, fading
    /// away): the chaser then closes on where its side last saw it, never on
    /// where it went.
    fn closing_on(&self, entity: Entity) -> Option<(Vec2, Fixed)> {
        let ordered_at = match self.orders.get(entity).map(|o| o.current) {
            Some(UnitOrder::Attack { target, last_seen }) => Some((target, last_seen, false)),
            Some(UnitOrder::Follow { target, last_seen }) => Some((target, last_seen, true)),
            _ => None,
        };
        let chosen = self
            .target_of(entity)
            .filter(|on| self.alive(*on) || self.rune.contains(*on));
        let ordered = ordered_at.filter(|(on, _, _)| self.alive(*on) || self.rune.contains(*on));
        let (on, reach) =
            match (chosen, ordered) {
                (Some(on), _) => (on, None),
                (None, Some((on, _, true))) => (
                    on,
                    Some(self.touching_distance(entity, on).max(
                        rules::units(FOLLOW_RANGE) + self.collision(entity) + self.collision(on),
                    )),
                ),
                // An attack order given after this tick's targeting (one a forced motion's landing
                // gives) closes to attack reach, as targeting will set it on that unit.
                (None, Some((on, _, false)))
                    if self.can_attack(entity) && self.may_attack_on_order(entity, on) =>
                {
                    (on, None)
                }
                // A visible enemy that cannot currently be attacked (ethereal, cycloned,
                // invulnerable) keeps attack reach as its stop distance so an attacker already
                // in range stands still rather than walking into touching distance, while an
                // attacker out of range still closes in to attack reach.
                (None, Some((on, _, false)))
                    if self.foes(entity, on)
                        && !self.may_attack_on_order(entity, on)
                        && self
                            .team
                            .get(entity)
                            .copied()
                            .is_none_or(|side| self.seen_as_the_walk_began(side, on)) =>
                {
                    (on, None)
                }
                (None, Some((on, _, false))) => (on, Some(self.touching_distance(entity, on))),
                (None, None) => return None,
            };
        // Its mark is closed on where it stands only while its side sees it: a creep keeps the
        // prey it has lost sight of, and then it makes for the spot it last saw it at.
        let at = match self.team.get(entity).copied() {
            Some(side) if !self.seen_as_the_walk_began(side, on) => ordered
                .filter(|&(target, _, _)| target == on)
                .map(|(_, at, _)| at)
                .or_else(|| self.seen_at_last_pass(side, on))?,
            _ => self.pos(on)?,
        };
        Some((
            at,
            reach.unwrap_or_else(|| self.attack_reach(entity, on, at)),
        ))
    }

    /// How near an attacker's centre has to come to that of a target at `at` to strike it: its
    /// attack range (including melee ward bonus) and both bound radii from where it stands, and
    /// [`engine_constants::ATTACK_APPROACH_INSET`] nearer once it has to walk in.
    fn attack_reach(&self, attacker: Entity, target: Entity, at: Vec2) -> Fixed {
        if self.has_pike_unlimited_range(attacker, target) {
            return rules::units(25_000);
        }
        let range = self.attack_range_against(attacker, target);
        let hulls = self.hulls(attacker, target);
        let strikes_from_here = self.pos(attacker).is_some_and(|from| {
            from.within(at, range + hulls) && !self.walking_in_on(attacker, from, target, at)
        });
        if strikes_from_here {
            range + hulls
        } else {
            range + (hulls - rules::units(engine_constants::ATTACK_APPROACH_INSET)).max(Fixed::ZERO)
        }
    }

    /// Whether an attacker is on its way to a target at `at`: its last step went there, and the
    /// target is not walking off from it.
    fn walking_in_on(&self, attacker: Entity, from: Vec2, target: Entity, at: Vec2) -> bool {
        let stepping = self
            .motion
            .get(attacker)
            .is_some_and(|motion| motion.still <= 1 && motion.stalled == 0);
        let bound_for_it = || {
            self.route
                .get(attacker)
                .and_then(|route| route.goal)
                .is_some_and(|goal| goal.within(at, rules::units(rules::REPATH_DRIFT)))
        };
        let walks_off = || {
            self.motion
                .get(target)
                .is_some_and(|motion| dotaoss_core::away(motion.delta, at - from))
        };
        stepping && bound_for_it() && !walks_off()
    }

    /// Whether an attacker near enough to strike `on` is still walking in on it.
    pub fn still_closing_in(&self, attacker: Entity, on: Entity) -> bool {
        self.pos(attacker)
            .zip(self.pos(on))
            .is_some_and(|(from, at)| !from.within(at, self.attack_reach(attacker, on, at)))
    }

    /// How near two bodies' centres are when the bodies touch: a hair
    /// further apart than the hulls themselves, so what stops here is not
    /// overlapping and is not eased away again by [`World::push_apart_after_walk`].
    fn touching_distance(&self, one: Entity, other: Entity) -> Fixed {
        self.collision(one) + self.collision(other) + rules::units(rules::STEER_MARGIN)
    }

    /// An entity's collision size; zero for one without a body.
    pub fn collision(&self, entity: Entity) -> Fixed {
        self.hull.get(entity).map_or(Fixed::ZERO, |h| h.collision)
    }

    /// Stands this tick: whatever stretch of walk it had planned is
    /// forgotten, so nobody plans round where it was going to be.
    fn stand(&mut self, entity: Entity) {
        if let Some(plan) = self.plan.get_mut(entity) {
            plan.clear();
        }
    }

    fn facing_locked(&self, entity: Entity) -> bool {
        self.is_bulwark_active(entity)
            || self.is_bristleback_scepter_active(entity)
            || self.is_kez_parrying(entity)
    }

    fn turn_entity_towards(&mut self, entity: Entity, wanted: Angle, rate: u16) -> Angle {
        let Some(from) = self.transform.get(entity).map(|t| t.facing) else {
            return wanted;
        };
        let vel = self.motion.get(entity).map_or(0, |m| m.angular_vel);
        let (facing, next_vel) = turn_step_curve(from, wanted, rate, vel);
        if let Some(transform) = self.transform.get_mut(entity) {
            transform.facing = facing;
        }
        if let Some(motion) = self.motion.get_mut(entity) {
            motion.angular_vel = next_vel;
        }
        let turning_to = (facing != wanted).then_some(Turn {
            heading: wanted,
            left_at: facing,
        });
        if let Some(orders) = self.orders.get_mut(entity)
            && orders.turning_to != turning_to
        {
            orders.turning_to = turning_to;
        }
        facing
    }

    /// Comes round towards a spot without leaving the one it stands on.
    fn turn_to(&mut self, entity: Entity, dest: Vec2) {
        let casting = self.pending_cast(entity).is_some()
            || matches!(
                self.action.get(entity).map(|a| a.state),
                Some(ActionState::CastAbility { .. } | ActionState::UseItem { .. })
            );
        if self.is_bristleback_scepter_active(entity)
            || self.is_kez_parrying(entity)
            || (self.is_bulwark_active(entity) && !casting)
        {
            return;
        }
        let (Some(from), Some(rate)) = (
            self.pos(entity),
            self.stats.get(entity).map(|stats| stats.turn_rate),
        ) else {
            return;
        };
        if from == dest {
            return;
        }
        self.turn_entity_towards(entity, facing_towards(from, dest), rate);
    }

    /// Forgets the way an entity was walking: what put it somewhere else
    /// calls this, and the walk is laid again from where it now stands.
    pub fn forget_walk(&mut self, entity: Entity) {
        if let Some(route) = self.route.get_mut(entity) {
            route.corners.clear();
            route.round.clear();
            route.goal = None;
            route.end = Vec2::ZERO;
            route.done = false;
            route.reach = Fixed::ZERO;
        }
        if let Some(plan) = self.plan.get_mut(entity) {
            plan.clear();
        }
        if let Some(motion) = self.motion.get_mut(entity) {
            motion.trace = None;
        }
    }

    /// Walks one entity towards a spot until it stands within a reach of
    /// it, one tick's worth, as Dota walks every ground unit (Liquipedia,
    /// *Pathfinding*): the long pather's route keeps it round the ground and
    /// the trees, the short pather's plan along it round the stationary
    /// bodies about it, and a body that moves is met where it is
    /// ([`World::collide`]).
    ///
    /// Standing near enough already, it only comes round to face the spot.
    /// What flies goes straight.
    fn walk_toward(
        &mut self,
        entity: Entity,
        dest: Vec2,
        arrive: Fixed,
        scratch: &mut LocalScratch,
    ) {
        let Some((from, step)) = self.walking_pace(entity, dest, arrive) else {
            return;
        };
        let collision = self.collision(entity);
        let (aim, last) = self.lay_route(entity, from, dest, arrive, collision, &[]);
        if self.route.get(entity).is_some_and(|route| route.done) {
            self.turn_to(entity, dest);
            self.stand(entity);
            return;
        }
        let end_in_reach = arrive > Fixed::ZERO
            && self
                .route
                .get(entity)
                .is_some_and(|route| route.end != dest && route.end.within(dest, arrive));
        let mut leg = Leg {
            entity,
            from,
            dest,
            arrive,
            step,
            collision,
            // A walk that ends within a reach of its destination is judged
            // against the destination itself when the route stops outside reach
            // (e.g. a tower's footprint), or against the in-reach stop when
            // range-goal pathfinding already landed inside `arrive` (e.g. a
            // cliff edge).
            aim: if last && arrive > Fixed::ZERO && !end_in_reach {
                dest
            } else {
                aim
            },
            last,
            end_in_reach,
            before_relay: None,
        };
        let goal = self
            .route
            .get(entity)
            .and_then(|route| route.goal)
            .unwrap_or(dest);
        if self.tracing(&leg) {
            self.trace_on(&leg);
            return;
        }
        let stalled = self.motion.get(entity).map_or(0, |motion| motion.stalled);
        // A plan is walked from where it was laid: a body put somewhere
        // else since, by a hook or a slide along a body, has no plan.
        if (plan_stale(self.plan.get(entity), from, step, goal, stalled, self.tick)
            || self.wait_over(entity))
            && self.relay_plan(&mut leg, goal, scratch)
        {
            return;
        }
        self.follow_plan(&leg);
    }

    /// Walks one entity a step straight at a spot, with no route and no plan,
    /// as Dota's directional move does: the ground and the bodies in the step
    /// stop it ([`World::collide`]) and it walks on as soon as they let it.
    /// What flies goes straight too.
    fn walk_straight(&mut self, entity: Entity, dest: Vec2) {
        let Some((from, step)) = self.walking_pace(entity, dest, Fixed::ZERO) else {
            return;
        };
        let collision = self.collision(entity);
        let leg = Leg {
            entity,
            from,
            dest,
            arrive: Fixed::ZERO,
            step,
            collision,
            aim: dest,
            last: true,
            end_in_reach: false,
            before_relay: None,
        };
        if !self.collide(&leg, dest) {
            if let Some(plan) = self.plan.get_mut(entity) {
                plan.clear();
            }
            self.stall(entity, dest);
        }
    }

    /// Begins turning `entity` towards `spot` using its own turn curve without stepping.
    pub fn turn_towards_spot(&mut self, entity: Entity, spot: Vec2) {
        if self.facing_locked(entity) {
            return;
        }
        let (Some(from), Some(rate)) = (
            self.pos(entity),
            self.stats.get(entity).map(|stats| stats.turn_rate),
        ) else {
            return;
        };
        if from != spot {
            let wanted = facing_towards(from, spot);
            self.turn_entity_towards(entity, wanted, rate);
        }
    }

    /// Walks straight along a fear ray while open, falling back to routed walking around blocking
    /// trees or terrain so feared units neither veer prematurely nor stall against obstacles.
    fn walk_straight_or_around(&mut self, entity: Entity, dest: Vec2, scratch: &mut LocalScratch) {
        let Some((from, step)) = self.walking_pace(entity, dest, Fixed::ZERO) else {
            return;
        };
        let collision = self.collision(entity);
        let leg = Leg {
            entity,
            from,
            dest,
            arrive: Fixed::ZERO,
            step,
            collision,
            aim: dest,
            last: true,
            end_in_reach: false,
            before_relay: None,
        };
        if !self.collide(&leg, dest) {
            self.walk_toward(entity, dest, Fixed::ZERO, scratch);
        }
    }

    /// A step a unit takes facing the way it walks, `heading`: it turns
    /// that way and sets off only once it faces within 11.5 degrees of it
    /// (Liquipedia, *Turn Rate*); under way it keeps walking while it comes
    /// round. The step lands on `to`: where it walks, or where a body it
    /// walks into leaves it, slid along that body's edge. A slide is the
    /// push of the bodies against each other, not a way the walker turns to:
    /// it keeps facing where it walks.
    pub fn step_heading(&mut self, entity: Entity, from: Vec2, heading: Vec2, to: Vec2) {
        if self.facing_locked(entity) {
            self.moved(entity, from, to);
            return;
        }
        let Some(rate) = self.stats.get(entity).map(|stats| stats.turn_rate) else {
            return;
        };
        let wanted = facing_towards(from, heading);
        let facing = self.turn_entity_towards(entity, wanted, rate);
        if facing_gap(facing, wanted) <= rules::MOVE_ANGLE_BRADS {
            self.moved(entity, from, to);
        }
    }

    /// A walker whose step a body cuts, or whose short pather finds no way
    /// through the bodies about it, walks on at `toward` into the body that
    /// blocks it: a moving body is no obstacle to the short pather, so the
    /// walker meets it, and its step keeps the part that runs along the
    /// body's edge ([`slide_along`]). A creep met head on is held; one met
    /// off centre slides past, the blocked creep that "will try to pass on
    /// your left/right side" (Gaming StackExchange q/65482). A body in front
    /// of the step ([`rules::UNIT_BLOCKED_COS_PERMILLE`]) blocks the walk,
    /// and the walker waits on it before its short pather lays its way round
    /// it ([`World::wait_on`]): a creep blocker stopping in front of a creep
    /// holds it so long. Approximation: Dota does not document how a step
    /// against a unit resolves; the slide keeps the hold a creep block needs.
    ///
    /// A step met dead on runs along no edge, and the walker stands this
    /// tick. Standing, it is a stationary unit ([`World::walking`]), which
    /// the other's short pather lays its way round, and the other likewise
    /// for it: two walking into each other dead on do not push for good.
    /// Against one walking its way, or a body stepped in front of it, it is
    /// held while that body keeps it there.
    ///
    /// Answers whether it took a step or came round for one; it stands when
    /// the slide is cut too.
    fn collide(&mut self, leg: &Leg, toward: Vec2) -> bool {
        let (entity, from, collision) = (leg.entity, leg.from, leg.collision);
        let next = move_towards(from, toward, leg.step);
        // A body in front of the step blocks the walk, walking or standing:
        // the walker stands and waits on it, and only then slides along it
        // or lays its way round it ([`World::wait_on`]). One that waits on
        // the walker in turn is not waited on: neither would ever move.
        let hit = self.stood_in_the_way(entity, from, next, collision);
        if let Some((body, centre, _)) = hit
            && within_cone(
                from,
                next,
                centre,
                rules::UNIT_BLOCKED_LOOK_AHEAD_COS_PERMILLE,
            )
            && !self.waits_on(body, entity)
            && self.wait_on(entity, body)
        {
            return false;
        }
        let mut met = std::mem::take(&mut self.slide_scratch);
        let to = self.slide_step(leg, next, hit, &mut met);
        self.slide_scratch = met;
        let Some(to) = to.filter(|to| {
            *to != from
                && self
                    .walking_obstacles(entity, &[])
                    .clear(from, *to, collision)
        }) else {
            return false;
        };
        if let Some(plan) = self.plan.get_mut(entity) {
            plan.clear();
        }
        self.step_heading(entity, from, next, to);
        true
    }

    /// Slid along one body into another, the walker slides along that one too.
    /// If it meets a body it already slid along, it is wedged.
    fn slide_step(
        &self,
        leg: &Leg,
        mut step: Vec2,
        mut hit: Option<(Entity, Vec2, Fixed)>,
        met: &mut Vec<Entity>,
    ) -> Option<Vec2> {
        met.clear();
        while let Some((body, centre, reach)) = hit {
            if met.contains(&body) {
                return None;
            }
            met.push(body);
            step = slide_along(leg.from, step, centre, reach)?;
            hit = self.stood_in_the_way(leg.entity, leg.from, step, leg.collision);
        }
        Some(step)
    }

    /// The body a step would walk into, where it stood when the tick began,
    /// and the pairwise separation distance: the nearest to where the step
    /// begins of those the step ends inside and nearer their centre. Phased
    /// bodies are walked through.
    fn stood_in_the_way(
        &self,
        mover: Entity,
        from: Vec2,
        next: Vec2,
        mine: Fixed,
    ) -> Option<(Entity, Vec2, Fixed)> {
        let mut best: Option<(i64, Entity, Vec2, Fixed)> = None;
        self.bodies.near(next, mine, |body| {
            if body.entity == mover || self.phased(body.entity) {
                return;
            }
            let reach = self.pair_separation(mover, body);
            let least = reach.squared_raw();
            let ahead = next.distance_squared(body.at);
            let near = from.distance_squared(body.at);
            if ahead >= least || ahead >= near {
                return;
            }
            if best.is_none_or(|(had, _, _, _)| near < had) {
                best = Some((near, body.entity, body.at, reach));
            }
        });
        best.map(|(_, entity, at, reach)| (entity, at, reach))
    }

    /// Where a walker stands and how far it walks this tick, or nothing
    /// when it does not walk: near enough already, it comes round to face
    /// the spot; unable to move, it stands; flying, it goes straight.
    fn walking_pace(&mut self, entity: Entity, dest: Vec2, arrive: Fixed) -> Option<(Vec2, Fixed)> {
        let from = self.pos(entity)?;
        let stats = self.stats.get(entity).copied()?;
        if from == dest || (arrive > Fixed::ZERO && from.within(dest, arrive)) {
            if !self.acts_without_turning(entity) {
                self.turn_to(entity, dest);
            }
            self.stand(entity);
            return None;
        }
        let step = per_tick(self.channel_move_speed(entity, stats.move_speed));
        let step = self.soulbound_step(entity, from, dest, step);
        if step <= Fixed::ZERO {
            self.stand(entity);
            return None;
        }
        if self.pathing_flight(entity) {
            self.fly_toward(entity, dest, step);
            return None;
        }
        Some((from, step))
    }

    /// Lays a walker's plan afresh along its route, round the stationary
    /// bodies about it, and answers whether that settles its walk this tick.
    fn relay_plan(&mut self, leg: &mut Leg, goal: Vec2, scratch: &mut LocalScratch) -> bool {
        let (entity, now) = (leg.entity, self.tick);
        let mut stationary = std::mem::take(&mut self.extra_scratch);
        stationary.clear();
        self.stationary_about(leg, &mut stationary);
        let mut steps = self
            .plan
            .get_mut(entity)
            .map_or_else(Vec::new, |plan| std::mem::take(&mut plan.steps));
        let mut reached = self.lay_plan(leg, &stationary, scratch, &mut steps);
        if !reached && !stationary.is_empty() {
            reached = self.round_plan(leg, &stationary, scratch, &mut steps);
        }
        self.extra_scratch = stationary;
        let empty = steps.is_empty();
        self.plan.insert(
            entity,
            Plan {
                steps,
                from: now + 1,
                at: 0,
                goal,
                step: leg.step,
                laid: now,
                last: leg.last,
            },
        );
        if !empty {
            return false;
        }
        self.walk_nowhere(leg, reached);
        true
    }

    /// Short of the aim with stationary bodies about, the route is laid
    /// round them as if they were structures, so the short pather can trace
    /// what blocks the long route. If the new route gets no nearer the
    /// destination, the walker keeps its old one.
    fn round_plan(
        &mut self,
        leg: &mut Leg,
        stationary: &[(Vec2, Fixed)],
        scratch: &mut LocalScratch,
        steps: &mut Vec<Vec2>,
    ) -> bool {
        let mut before = std::mem::replace(&mut self.route_scratch, Route::none());
        let had_route = self.route.get(leg.entity).is_some_and(|route| {
            before.corners.clone_from(&route.corners);
            before.round.clone_from(&route.round);
            before.goal = route.goal;
            before.end = route.end;
            before.done = route.done;
            before.reach = route.reach;
            true
        });
        let (aim, last) = self.lay_route(
            leg.entity,
            leg.from,
            leg.dest,
            leg.arrive,
            leg.collision,
            stationary,
        );
        let route = self.route.get_mut(leg.entity).expect("route was just laid");
        let end_in_reach = leg.arrive > Fixed::ZERO
            && route.end != leg.dest
            && route.end.within(leg.dest, leg.arrive);
        let cur_dist_sq = steps
            .last()
            .copied()
            .unwrap_or(leg.from)
            .distance_squared(leg.dest);
        let route_end = route.end;
        let empty_route = route.corners.is_empty() && route_end == leg.from;
        let mut accepted = false;
        let reached = if empty_route {
            false
        } else {
            leg.try_relay(aim, last, end_in_reach);
            let mut round = std::mem::take(&mut self.plan_scratch);
            let reached = self.lay_plan(leg, stationary, scratch, &mut round);
            let improves = if self.owner.contains(leg.entity) {
                let round_dist_sq = round
                    .last()
                    .copied()
                    .unwrap_or(leg.from)
                    .distance_squared(leg.dest);
                if last {
                    round_dist_sq < cur_dist_sq
                } else {
                    route_end.distance_squared(leg.dest) < cur_dist_sq
                        && (reached || round.len() > steps.len())
                }
            } else {
                reached || round.len() > steps.len()
            };
            if improves {
                std::mem::swap(steps, &mut round);
                accepted = true;
            } else {
                leg.undo_relay();
            }
            self.plan_scratch = round;
            accepted && reached
        };
        if !accepted
            && had_route
            && let Some(route) = self.route.get_mut(leg.entity)
        {
            std::mem::swap(route, &mut before);
        }
        self.route_scratch = before;
        reached
    }

    /// A walker whose fresh plan takes it nowhere: standing on a spot of
    /// its route already, at the end of its walk, or blocked for now.
    fn walk_nowhere(&mut self, leg: &Leg, reached: bool) {
        let entity = leg.entity;
        if reached && !leg.last {
            // Standing on a spot of the route already: the next tick aims
            // past it.
            if let Some(route) = self.route.get_mut(entity)
                && route.corners.len() > 1
            {
                route.corners.remove(0);
            }
            self.turn_to(entity, leg.dest);
            return;
        }
        // Nothing gets it nearer. At the end of its route with nobody
        // walking into its way, close any final partial step up to the
        // stationary body separation boundary before ending the walk.
        let met = {
            let next = move_towards(leg.from, leg.aim, leg.step);
            self.stood_in_the_way(entity, leg.from, next, leg.collision)
                .is_some_and(|(_, centre, radius)| !self.bodies.stands_still(centre, radius))
        };
        if leg.last && !met {
            if let Some(to) = self.close_in_step(leg) {
                self.step_heading(entity, leg.from, leg.aim, to);
                return;
            }
            if let Some(route) = self.route.get_mut(entity) {
                route.done = true;
            }
            self.turn_to(entity, leg.dest);
            return;
        }
        // Short of the end of its route, shut in by the ground and the
        // stationary bodies about with nobody walking into its way, it
        // traces round them ([`World::trace_on`]).
        if met {
            self.walk_into(leg, leg.aim);
            return;
        }
        if self.collide(leg, leg.aim) || !self.waits_on_any(entity) && self.begin_trace(leg) {
            return;
        }
        if let Some(plan) = self.plan.get_mut(entity) {
            plan.clear();
        }
        self.stall(entity, leg.dest);
    }

    /// Final partial step straight toward `leg.aim` for a player-controlled unit when terrain is
    /// clear, stopping just outside pairwise separation (`bound + bound + 1` for hero–creep pairs).
    fn close_in_step(&self, leg: &Leg) -> Option<Vec2> {
        let entity = leg.entity;
        if !self.owner.contains(entity) {
            return None;
        }
        let next = move_towards(leg.from, leg.aim, leg.step);
        if next == leg.from {
            return None;
        }
        let ob = self.walking_obstacles(entity, &[]);
        if !ob.clear(leg.from, next, leg.collision) {
            return None;
        }
        let margin = Fixed::ONE;
        let clear = |at: Vec2| {
            ob.clear(leg.from, at, leg.collision)
                && self.body_gap_clear(entity, leg.from, at, leg.collision, margin)
        };
        let to = if clear(next) {
            next
        } else {
            let mut lo = 0i64;
            let mut hi = 1024i64;
            let mut best = leg.from;
            while lo < hi {
                let mid = (lo + hi + 1) / 2;
                let probe = Vec2 {
                    x: Fixed {
                        raw: (i64::from(leg.from.x.raw)
                            + (i64::from(next.x.raw) - i64::from(leg.from.x.raw)) * mid / 1024)
                            as i32,
                    },
                    y: Fixed {
                        raw: (i64::from(leg.from.y.raw)
                            + (i64::from(next.y.raw) - i64::from(leg.from.y.raw)) * mid / 1024)
                            as i32,
                    },
                };
                if clear(probe) {
                    best = probe;
                    lo = mid;
                } else {
                    hi = mid - 1;
                }
            }
            best
        };
        (to != leg.from && to.distance_squared(leg.dest) < leg.from.distance_squared(leg.dest))
            .then_some(to)
    }

    fn body_gap_clear(
        &self,
        mover: Entity,
        from: Vec2,
        next: Vec2,
        mine: Fixed,
        margin: Fixed,
    ) -> bool {
        let mut ok = true;
        self.bodies.near(next, mine + margin, |body| {
            if !ok || body.entity == mover || self.phased(body.entity) {
                return;
            }
            let reach = self.pair_separation(mover, body) + margin;
            let ahead = next.distance_squared(body.at);
            if ahead < reach.squared_raw() && ahead < from.distance_squared(body.at) {
                ok = false;
            }
        });
        ok
    }

    /// Whether a walker traces round what shuts it in this tick: it began
    /// to on its way to this destination and stands no nearer it yet than
    /// where it met the wall. Nearer, it leaves the wall and walks its
    /// route again (the leave rule of a wall tracer, Lumelsky and Stepanov's
    /// Bug2, 1987; Dota's short pather's own is not public).
    fn tracing(&mut self, leg: &Leg) -> bool {
        let Some(motion) = self.motion.get_mut(leg.entity) else {
            return false;
        };
        let Some(trace) = motion.trace else {
            return false;
        };
        let far = |at: Vec2| isqrt64(at.distance_squared(leg.dest));
        let nearer = far(leg.from) + i64::from(leg.step.raw) < far(trace.hit);
        if trace.goal != leg.dest || nearer {
            motion.trace = None;
            return false;
        }
        true
    }

    /// Whether a walker waits on a body that blocks it this tick.
    fn waits_on_any(&self, entity: Entity) -> bool {
        self.motion
            .get(entity)
            .and_then(|motion| motion.blocked)
            .is_some_and(|blocked| self.tick < blocked.until)
    }

    /// A walker shut in begins to trace round the wall, on the hand whose
    /// free step turns least off its aim (the right on a tie), and takes
    /// its first step. Answers whether it found a free step at all.
    fn begin_trace(&mut self, leg: &Leg) -> bool {
        let turns =
            |side: i8| (1..TRACE_HEADINGS).find(|&k| self.trace_heading(leg, side, k).is_some());
        let side = match (turns(1), turns(-1)) {
            (None, None) => return false,
            (Some(left), Some(right)) if left < right => 1,
            (Some(_), None) => 1,
            _ => -1,
        };
        if let Some(motion) = self.motion.get_mut(leg.entity) {
            motion.trace = Some(Trace {
                side,
                goal: leg.dest,
                hit: leg.from,
                left_hit: false,
            });
        }
        self.trace_on(leg);
        true
    }

    /// One step of a walker tracing round the wall that shuts it in, the
    /// short pather's wall-tracing (Liquipedia, *Pathfinding*): of the
    /// headings turned off its aim towards its tracing hand, the first that
    /// leaves the ground and every body clear, so the wall stays on its
    /// other hand. Come round to where it met the wall again, the wall
    /// goes all the way round its goal, and the walk is over as near as it
    /// got. With no free heading it stands this tick.
    fn trace_on(&mut self, leg: &Leg) {
        let entity = leg.entity;
        let Some(trace) = self.motion.get(entity).and_then(|motion| motion.trace) else {
            return;
        };
        let near_hit = leg
            .from
            .within(trace.hit, rules::units(rules::WAYPOINT_RADIUS));
        if trace.left_hit && near_hit {
            if let Some(motion) = self.motion.get_mut(entity) {
                motion.trace = None;
            }
            if let Some(route) = self.route.get_mut(entity) {
                route.done = true;
            }
            self.turn_to(entity, leg.dest);
            return;
        }
        if let Some(plan) = self.plan.get_mut(entity) {
            plan.clear();
        }
        let next = (0..TRACE_HEADINGS).find_map(|k| self.trace_heading(leg, trace.side, k));
        let Some(next) = next else {
            self.stall(entity, leg.dest);
            return;
        };
        if let Some(motion) = self.motion.get_mut(entity)
            && let Some(trace) = motion.trace.as_mut()
        {
            trace.left_hit |= !near_hit;
        }
        self.step_heading(entity, leg.from, next, next);
    }

    /// The step a tracing walker takes turned `k` sixteenths of a turn off
    /// its aim towards `side`, if the ground and every body leave it clear.
    fn trace_heading(&self, leg: &Leg, side: i8, k: u16) -> Option<Vec2> {
        let aim = facing_towards(leg.from, leg.aim);
        let turn = (k * TRACE_TURN_BRADS).wrapping_mul(if side > 0 { 1 } else { u16::MAX });
        let heading = Angle {
            brads: aim.brads.wrapping_add(turn),
        };
        let next = point_ahead(leg.from, heading, leg.step);
        (self
            .walking_obstacles(leg.entity, &[])
            .clear(leg.from, next, leg.collision)
            && self
                .stood_in_the_way(leg.entity, leg.from, next, leg.collision)
                .is_none())
        .then_some(next)
    }

    /// Takes the next step of a walker's plan, unless it turns onto the
    /// next stretch, or a body stands in the step: a body moving, which the
    /// short pather does not plan round, is met ([`World::collide`]).
    fn follow_plan(&mut self, leg: &Leg) {
        let (entity, from) = (leg.entity, leg.from);
        let Some(target) = self
            .plan
            .get(entity)
            .and_then(|plan| plan.steps.get(plan.at).copied())
        else {
            self.walk_into(leg, leg.aim);
            return;
        };
        if target == from {
            // A tick stood turning onto the next stretch.
            let upcoming = self.plan.get(entity).and_then(|plan| {
                plan.steps[plan.at..]
                    .iter()
                    .find(|spot| **spot != from)
                    .copied()
            });
            self.turn_to(entity, upcoming.unwrap_or(leg.dest));
            if let Some(plan) = self.plan.get_mut(entity) {
                plan.at += 1;
            }
            return;
        }
        if !self.phased(entity) && self.body_in_the_way(entity, from, target).is_some() {
            self.walk_into(leg, target);
            return;
        }
        self.take_step(entity, from, target);
        if let Some(plan) = self.plan.get_mut(entity) {
            plan.at += 1;
        }
    }

    /// A walker that walks into what is in its way, at `toward`: as far as
    /// the body it meets lets it ([`World::collide`]), else it stands this
    /// tick wanting to move.
    fn walk_into(&mut self, leg: &Leg, toward: Vec2) {
        if !self.collide(leg, toward) {
            if let Some(plan) = self.plan.get_mut(leg.entity) {
                plan.clear();
            }
            self.stall(leg.entity, leg.dest);
        }
    }

    /// Lays the next stretch of a walk: the plan from where the walker
    /// stands to its aim, round the ground and the `stationary` bodies.
    /// Answers the plan and whether it gets to the aim.
    fn lay_plan(
        &self,
        leg: &Leg,
        stationary: &[(Vec2, Fixed)],
        scratch: &mut LocalScratch,
        steps: &mut Vec<Vec2>,
    ) -> bool {
        let _profile = self.scope(Phase::LocalPlan);
        let ob = self.walking_obstacles(leg.entity, stationary);
        let ask = LocalAsk {
            from: leg.from,
            facing: self.facing_of(leg.entity),
            goal: leg.aim,
            arrive: leg.aim_arrive(),
            radius: leg.collision,
            step: leg.step,
            turn_rate: self
                .stats
                .get(leg.entity)
                .map_or(0, |stats| stats.turn_rate),
        };
        let _search_profile = self.scope(Phase::LocalSearch);
        plan_local_into(&ob, &ask, scratch, steps)
    }

    /// The stationary bodies within a walker's plan's reach, where they
    /// stand, as circles its short pather lays its way round: a body that
    /// is not walking ([`World::walking`]) and can move at all (what never
    /// moves is ground already). A walker that is phased walks through all
    /// of them, and a phased body is walked through. A body that stands
    /// stays where it is, so one beyond what the plan's horizon and the
    /// walker's own room reach cannot touch the plan.
    fn stationary_about(&self, leg: &Leg, out: &mut Vec<(Vec2, Fixed)>) {
        if self.phased(leg.entity) {
            return;
        }
        let reach = Fixed {
            raw: leg
                .step
                .raw
                .saturating_mul(rules::LOCAL_HORIZON_TICKS as i32),
        } + plan_radius(leg.collision);
        let blocked = self
            .motion
            .get(leg.entity)
            .and_then(|motion| motion.blocked);
        self.bodies.near(leg.from, reach, |body| {
            if body.entity == leg.entity
                || body.radius == Fixed::ZERO
                || (body.fixed
                    && self
                        .kind
                        .get(body.entity)
                        .is_some_and(|kind| dotaoss_core::kind_def(*kind).structure))
                || self.phased(body.entity)
                || self.owns_power_cog(leg.entity, body.entity)
            {
                return;
            }
            if !body.fixed && !body.stationary {
                return;
            }
            // The standing body it waits on, ahead on its way, is laid round
            // once the wait is over; one beside its way at once.
            if let Some(blocked) = blocked
                && blocked.by == body.entity
                && self.tick < blocked.until
                && within_cone(
                    leg.from,
                    leg.aim,
                    body.at,
                    rules::UNIT_BLOCKED_LOOK_AHEAD_COS_PERMILLE,
                )
            {
                return;
            }
            let effective =
                (self.pair_separation(leg.entity, body) - leg.collision).max(Fixed::ZERO);
            out.push((body.at, effective));
        });
    }

    /// Keeps an entity's route to a destination: laid afresh when the
    /// destination is new or has drifted, its last leg swung onto a
    /// destination that moved a little, its corners dropped as they are
    /// passed, and laid again from where the entity stands when the way
    /// to its next corner is shut.
    ///
    /// A route laid round stationary bodies (`extra`) keeps them in mind
    /// while they stand ([`Route::round`]): its corners are passed and its
    /// aim taken round them too, as the short pather keeps tracing a wall
    /// until its way is free. One that walks off is forgotten and the route
    /// laid again without it; a new destination forgets them all, the long
    /// pather knowing no units.
    ///
    /// Answers the spot the entity walks at next: as far along the route as
    /// [`rules::LOCAL_REACH`] and a straight line from where it stands
    /// allow, and whether that spot is the route's end.
    fn lay_route(
        &mut self,
        entity: Entity,
        from: Vec2,
        dest: Vec2,
        arrive: Fixed,
        collision: Fixed,
        extra: &[(Vec2, Fixed)],
    ) -> (Vec2, bool) {
        let _profile = self.scope(Phase::Route);
        let room = plan_radius(collision);
        let mut route = self
            .route
            .get_mut(entity)
            .map_or_else(Route::none, |route| std::mem::replace(route, Route::none()));
        let mut round = std::mem::take(&mut route.round);
        let left = self.update_route_circles(&mut round, extra);
        // Separate field borrows keep the planner independently mutable.
        let ground = Obstacles {
            field: if self.stats.get(entity).is_some_and(|s| s.tree_walking) {
                &self.tree_clearance
            } else {
                &self.clearance
            },
            extra: &[],
            base_blockers: self.walking_base_blockers(entity),
            team: self.team.get(entity).copied().unwrap_or(Team::Neutral),
            fissures: &self.fissures,
            skip_fissure_of: None,
        };
        let kept = keeps_route(
            &Obstacles {
                extra: &round,
                ..ground
            },
            &mut route,
            from,
            dest,
            arrive,
            room,
        );
        if !kept {
            round.clear();
        }
        let ob = Obstacles {
            extra: &round,
            ..ground
        };
        let fresh = !kept || left || !extra.is_empty();
        if fresh {
            let _path_profile = self.scope(Phase::PathQuery);
            relay(
                &mut self.planner,
                &mut route,
                &ob,
                from,
                dest,
                arrive,
                collision,
            );
        }
        pass_corners(&ob, &mut route, from, collision);
        // A push can leave the walker with no straight way back to its route.
        if !fresh
            && let Some(first) = route.corners.first().copied()
            && !ob.clear(from, first, collision)
        {
            {
                let _path_profile = self.scope(Phase::PathQuery);
                relay(
                    &mut self.planner,
                    &mut route,
                    &ob,
                    from,
                    dest,
                    arrive,
                    collision,
                );
            }
            pass_corners(&ob, &mut route, from, collision);
        }
        let aim = next_aim(&ob, &mut route, from, dest, arrive, collision);
        route.round = round;
        self.route.insert(entity, route);
        aim
    }

    fn update_route_circles(
        &self,
        round: &mut Vec<(Vec2, Fixed)>,
        extra: &[(Vec2, Fixed)],
    ) -> bool {
        let traced = round.len();
        round.retain(|&(at, radius)| self.bodies.stands_still(at, radius));
        let left = round.len() < traced;
        for circle in extra {
            if !round.contains(circle) {
                round.push(*circle);
            }
        }
        left
    }

    /// Takes a step: the body moves and comes round towards the way it
    /// went.
    fn take_step(&mut self, entity: Entity, from: Vec2, to: Vec2) {
        // A free step ends a wait on a body that blocked the walk.
        if let Some(motion) = self.motion.get_mut(entity) {
            motion.blocked = None;
        }
        let rate = self.stats.get(entity).map_or(0, |stats| stats.turn_rate);
        if !self.facing_locked(entity) {
            self.turn_entity_towards(entity, facing_towards(from, to), rate);
        }
        self.moved(entity, from, to);
    }

    pub fn moved(&mut self, entity: Entity, from: Vec2, to: Vec2) {
        if let Some(transform) = self.transform.get_mut(entity) {
            transform.step_to(to);
        }
        if let Some(motion) = self.motion.get_mut(entity) {
            motion.delta = to - from;
            motion.still = 0;
            motion.stalled = 0;
        }
    }

    /// A walker blocked by `body` waits on it, and answers whether it still
    /// waits this tick: the first wait when the block
    /// is new, the next once its way round that body was laid and the body
    /// cut it again, and the last every time after
    /// ([`rules::UNIT_BLOCKED_WAIT_TICKS`]). A free step ends the wait
    /// ([`World::take_step`]).
    fn wait_on(&mut self, entity: Entity, body: Entity) -> bool {
        let now = self.tick;
        let laid = self.plan.get(entity).map(|plan| plan.laid);
        let Some(motion) = self.motion.get_mut(entity) else {
            return false;
        };
        let wait = |tier: u8| rules::UNIT_BLOCKED_WAIT_TICKS[usize::from(tier)];
        motion.blocked = Some(match motion.blocked {
            Some(blocked)
                if blocked.by == body && laid.is_some_and(|laid| laid >= blocked.until) =>
            {
                let tier = (blocked.tier + 1).min(2);
                Blocked {
                    by: body,
                    until: now + wait(tier),
                    tier,
                }
            }
            Some(blocked) if blocked.by == body => blocked,
            _ => Blocked {
                by: body,
                until: now + wait(0),
                tier: 0,
            },
        });
        motion.blocked.is_some_and(|blocked| now < blocked.until)
    }

    /// Whether `entity` waits on `body` this tick.
    fn waits_on(&self, entity: Entity, body: Entity) -> bool {
        self.motion
            .get(entity)
            .and_then(|motion| motion.blocked)
            .is_some_and(|blocked| blocked.by == body && self.tick < blocked.until)
    }

    /// Whether a walker's wait on the body that blocks it is over and it has
    /// laid no way round that body since.
    fn wait_over(&self, entity: Entity) -> bool {
        let laid = self.plan.get(entity).map(|plan| plan.laid);
        self.motion
            .get(entity)
            .and_then(|motion| motion.blocked)
            .is_some_and(|blocked| {
                self.tick >= blocked.until && laid.is_none_or(|laid| laid < blocked.until)
            })
    }

    /// A tick stood wanting to move and unable to.
    fn stall(&mut self, entity: Entity, dest: Vec2) {
        self.turn_to(entity, dest);
        if let Some(motion) = self.motion.get_mut(entity) {
            motion.stalled = motion.stalled.saturating_add(1);
        }
    }

    /// What flies goes straight: closed ground and bodies are nothing to
    /// it, except map-edge flight blockers (`dota.gnv` `0x04`). It turns first,
    /// like everything else.
    fn fly_toward(&mut self, entity: Entity, dest: Vec2, step: Fixed) {
        let (Some(at), Some(rate)) = (
            self.transform.get(entity).copied(),
            self.stats.get(entity).map(|stats| stats.turn_rate),
        ) else {
            return;
        };
        let from = at.pos;
        let can_move = if self.facing_locked(entity) {
            true
        } else {
            let wanted = facing_towards(from, dest);
            let facing = self.turn_entity_towards(entity, wanted, rate);
            facing_gap(facing, wanted) <= rules::MOVE_ANGLE_BRADS
        };
        if !can_move {
            return;
        }
        let step_allowed = |candidate: Vec2| -> bool {
            if !self.ground.blocks_flight(candidate) {
                return true;
            }
            if !self.ground.blocks_flight(from) {
                return false;
            }
            // Already inside a flight-blocked edge cell: only allow escaping back toward map center.
            let center = Vec2::from_ints(rules::MAP_SIZE / 2, rules::MAP_SIZE / 2);
            candidate.distance_squared(center) < from.distance_squared(center)
        };
        let resolve_flight_step = |raw: Vec2| -> Option<Vec2> {
            let next = clamp_to_map(raw);
            if step_allowed(next) {
                return Some(next);
            }
            // Slide along map-edge flight blockers when one axis remains free.
            let slide_x = Vec2 {
                x: next.x,
                y: from.y,
            };
            if slide_x != from && step_allowed(slide_x) {
                return Some(slide_x);
            }
            let slide_y = Vec2 {
                x: from.x,
                y: next.y,
            };
            if slide_y != from && step_allowed(slide_y) {
                return Some(slide_y);
            }
            None
        };
        if let Some(next) = resolve_flight_step(move_towards(from, dest, step)) {
            self.moved(entity, from, next);
        }
    }

    /// Runs one entity straight away from another, a step a tick.
    fn flee(&mut self, entity: Entity, from: Entity, scratch: &mut LocalScratch) {
        let (Some(here), Some(there)) = (self.pos(entity), self.pos(from)) else {
            return;
        };
        if here == there {
            return;
        }
        let away = clamp_to_map(point_along(
            here,
            here + (here - there),
            Fixed::from_int(rules::FLEE_LOOKAHEAD),
        ));
        self.walk_toward(entity, away, Fixed::ZERO, scratch);
    }
}

/// One walker's tick of walking along its route.
struct Leg {
    entity: Entity,
    from: Vec2,
    dest: Vec2,
    /// How near the destination is near enough.
    arrive: Fixed,
    /// How far it walks in a tick.
    step: Fixed,
    collision: Fixed,
    /// The spot it walks at next.
    aim: Vec2,
    /// Whether that spot is the route's end.
    last: bool,
    /// Whether the route's end stands within `arrive` of `dest`, short of `dest` itself.
    end_in_reach: bool,
    /// The aim, end, and in-reach state it had before a route laid round standing bodies
    /// was tried, while one is.
    before_relay: Option<(Vec2, bool, bool)>,
}

impl Leg {
    /// How near the aim is near enough: the destination's own reach at the
    /// route's end (or exact arrival when the end already sits within reach),
    /// a waypoint's short of it.
    fn aim_arrive(&self) -> Fixed {
        if self.last {
            if self.end_in_reach {
                Fixed::ZERO
            } else {
                self.arrive
            }
        } else {
            rules::units(rules::WAYPOINT_RADIUS)
        }
    }

    /// Tries the aim of a route laid afresh, keeping what it replaces.
    fn try_relay(&mut self, aim: Vec2, last: bool, end_in_reach: bool) {
        self.before_relay = Some((self.aim, self.last, self.end_in_reach));
        self.aim = if last && self.arrive > Fixed::ZERO && !end_in_reach {
            self.dest
        } else {
            aim
        };
        self.last = last;
        self.end_in_reach = end_in_reach;
    }

    /// Goes back to the aim a tried route replaced.
    fn undo_relay(&mut self) {
        if let Some((aim, last, end_in_reach)) = self.before_relay.take() {
            self.aim = aim;
            self.last = last;
            self.end_in_reach = end_in_reach;
        }
    }
}

/// Whether a route still serves a destination: as it is for the one it was
/// laid to, and with its last leg swung onto one that drifted a little when
/// that leg stays clear. Anything else asks for a route laid afresh.
pub fn keeps_route(
    ob: &Obstacles,
    route: &mut Route,
    from: Vec2,
    dest: Vec2,
    arrive: Fixed,
    room: Fixed,
) -> bool {
    let straight_to_goal = route.corners.is_empty() && route.goal == Some(route.end);
    if !straight_to_goal && route.reach != arrive {
        return false;
    }
    match route.goal {
        None => false,
        Some(goal) if goal == dest => true,
        Some(goal) if !goal.within(dest, rules::units(rules::REPATH_DRIFT)) => false,
        Some(goal) => {
            if arrive > Fixed::ZERO && route.end != goal {
                if route.end.within(dest, arrive) {
                    route.goal = Some(dest);
                    route.done = false;
                    return true;
                }
                let anchor = if route.corners.len() >= 2 {
                    route.corners[route.corners.len() - 2]
                } else {
                    from
                };
                let Some(stop) =
                    crate::game::path::straight_reach_stop(ob, anchor, dest, arrive, room)
                else {
                    return false;
                };
                let Some(last) = route.corners.last_mut() else {
                    return false;
                };
                *last = stop;
                route.end = stop;
                route.goal = Some(dest);
                route.done = false;
                return true;
            }
            let anchor = if route.corners.len() >= 2 {
                route.corners[route.corners.len() - 2]
            } else {
                from
            };
            if !ob.clear(anchor, dest, room) {
                return false;
            }
            if let Some(last) = route.corners.last_mut() {
                *last = dest;
            }
            route.end = dest;
            route.goal = Some(dest);
            route.done = false;
            true
        }
    }
}

/// The spot to walk at next along a route, and whether it is the route's
/// end.
///
/// Beside the end of a route that stops short of its goal, the last stretch
/// aims at the goal itself: the route keeps a margin the body does not.
fn next_aim(
    ob: &Obstacles,
    route: &mut Route,
    from: Vec2,
    dest: Vec2,
    arrive: Fixed,
    radius: Fixed,
) -> (Vec2, bool) {
    let end_in_reach = arrive > Fixed::ZERO && route.end != dest && route.end.within(dest, arrive);
    if !end_in_reach
        && route.corners.len() == 1
        && route.end != dest
        && from.within(route.end, rules::units(rules::WAYPOINT_RADIUS))
    {
        route.corners[0] = dest;
        route.end = dest;
    }
    let end = route.end;
    let points: &[Vec2] = if route.corners.is_empty() {
        std::slice::from_ref(&end)
    } else {
        &route.corners
    };
    visible_along(ob, from, points, rules::units(rules::LOCAL_REACH), radius)
}

/// Drops the corners of a route a body has passed: it stands beside one,
/// or beside or beyond it along the leg to the next with that next in a
/// straight line. What the body can walk is judged at its own size: the
/// route keeps a margin off everything, and a body pressed against a
/// tower may need to walk closer than that margin. The end is never dropped.
fn pass_corners(ob: &Obstacles, route: &mut Route, from: Vec2, collision: Fixed) {
    while route.corners.len() > 1 {
        let (here, next) = (route.corners[0], route.corners[1]);
        let beyond = {
            let ax = i64::from(from.x.raw) - i64::from(here.x.raw);
            let ay = i64::from(from.y.raw) - i64::from(here.y.raw);
            let lx = i64::from(next.x.raw) - i64::from(here.x.raw);
            let ly = i64::from(next.y.raw) - i64::from(here.y.raw);
            ax * lx + ay * ly > 0
        };
        let passed = from.within(here, rules::units(rules::WAYPOINT_RADIUS))
            || (beyond && ob.clear(from, next, collision));
        if !passed {
            break;
        }
        route.corners.remove(0);
    }
}

/// Lays a route afresh from a spot to a destination: no corners when the
/// destination is in a straight line, else the corners found. When `arrive > 0`,
/// any clear spot within `arrive` of `dest` ends the search immediately so a
/// hero on highground steps to the cliff edge instead of routing down the ramp.
fn relay(
    planner: &mut Planner,
    route: &mut Route,
    ob: &Obstacles,
    from: Vec2,
    dest: Vec2,
    arrive: Fixed,
    collision: Fixed,
) {
    route.goal = Some(dest);
    route.done = false;
    let room = plan_radius(collision);
    if ob.clear(from, dest, room) {
        route.corners.clear();
        route.end = dest;
        route.reach = Fixed::ZERO;
    } else if let Some(stop) = crate::game::path::straight_reach_stop(ob, from, dest, arrive, room)
    {
        route.corners.clear();
        route.corners.push(stop);
        route.end = stop;
        route.reach = arrive;
    } else {
        let budget = if ob.extra.is_empty() {
            rules::PATH_EXPANSIONS
        } else {
            rules::STALL_PATH_EXPANSIONS
        };
        planner.find_path_in_reach_into(
            ob,
            (from, dest),
            arrive,
            collision,
            budget,
            &mut route.corners,
        );
        route.end = route.corners.last().copied().unwrap_or(from);
        route.reach = if route.corners.is_empty() && route.end == dest {
            Fixed::ZERO
        } else {
            arrive
        };
    }
}

/// The spot a straight walk aims at from `from`: [`rules::FLEE_LOOKAHEAD`]
/// along the offset `by`, kept on the map.
fn ahead_along(from: Vec2, by: Vec2) -> Vec2 {
    let dx = i64::from(by.x.raw);
    let dy = i64::from(by.y.raw);
    let span = dotaoss_core::isqrt64(dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)));
    if span == 0 {
        return clamp_to_map(from);
    }
    let lookahead = i64::from(Fixed::from_int(rules::FLEE_LOOKAHEAD).raw);
    let step = |origin: Fixed, delta: i64| {
        let raw = i64::from(origin.raw) + delta * lookahead / span;
        Fixed {
            raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        }
    };
    clamp_to_map(Vec2 {
        x: step(from.x, dx),
        y: step(from.y, dy),
    })
}

/// Where an order sends an entity, if it sends it anywhere.
fn destination(order: &UnitOrder) -> Option<Vec2> {
    match order {
        UnitOrder::Move { pos } | UnitOrder::AttackMove { pos } => Some(*pos),
        UnitOrder::Patrol {
            from,
            to,
            returning,
        } => Some(if *returning { *from } else { *to }),
        UnitOrder::Idle
        | UnitOrder::Stand
        | UnitOrder::Hold
        | UnitOrder::Direction { .. }
        | UnitOrder::Attack { .. }
        | UnitOrder::Follow { .. } => None,
    }
}

/// Whether `at` lies within the cone round the way from `from` to `toward`
/// whose cosine, in thousandths, is `cos_permille`.
fn within_cone(from: Vec2, toward: Vec2, at: Vec2, cos_permille: i64) -> bool {
    // In 1/256 units: any two points' offsets fit 25 bits, so every product
    // below stays well inside i128.
    let offset = |a: Fixed, b: Fixed| (i128::from(a.raw) - i128::from(b.raw)) >> 8;
    let way = (offset(toward.x, from.x), offset(toward.y, from.y));
    let to = (offset(at.x, from.x), offset(at.y, from.y));
    let dot = way.0 * to.0 + way.1 * to.1;
    if dot <= 0 {
        return false;
    }
    let lengths = (way.0 * way.0 + way.1 * way.1) * (to.0 * to.0 + to.1 * to.1);
    let cos = i128::from(cos_permille);
    // dot / (|way| |to|) >= cos / 1000, both sides squared.
    dot * dot * 1_000_000 >= cos * cos * lengths
}

/// Whether the laid plan still leads where the route goes and has enough left.
/// A plan that was never laid is stale.
fn plan_stale(
    plan: Option<&Plan>,
    from: Vec2,
    step: Fixed,
    goal: Vec2,
    stalled: u32,
    now: u32,
) -> bool {
    // Stalled long, it asks for a plan less often.
    let pause = if stalled >= rules::STALL_BACKOFF_AFTER {
        rules::REPLAN_STALLED_TICKS
    } else {
        rules::REPLAN_MIN_TICKS
    };
    let Some(plan) = plan else {
        return true;
    };
    let astray = plan
        .steps
        .get(plan.at)
        .is_some_and(|next| !next.within(from, step + rules::units(rules::PLAN_STRAY)));
    let rested = now >= plan.laid + pause;
    astray
        || plan.step != step
        || !plan.goal.within(goal, rules::units(rules::PLAN_DRIFT))
        || (plan.steps.is_empty() && rested)
        || (!plan.stands() && !plan.steps.is_empty())
        || (plan.left() < rules::REPLAN_LEFT_TICKS as usize && !plan.last && rested)
}

/// The spot to walk at next along a polyline from a position: as far along
/// it as a reach allows, and no further than a straight line from the
/// position stays clear, with whether that spot is the polyline's end.
///
/// The first point itself when not even it is in a straight line: the walk
/// has to work its way there.
fn visible_along(
    ob: &Obstacles,
    from: Vec2,
    points: &[Vec2],
    reach: Fixed,
    room: Fixed,
) -> (Vec2, bool) {
    let mut at = from;
    let mut left = i64::from(reach.raw);
    let mut best: Option<(Vec2, bool)> = None;
    for (i, &point) in points.iter().enumerate() {
        let leg = isqrt64(at.distance_squared(point));
        if leg > left {
            let spot = point_along(at, point, Fixed { raw: left as i32 });
            if ob.clear(from, spot, room) {
                return (spot, false);
            }
            break;
        }
        if !ob.clear(from, point, room) {
            break;
        }
        best = Some((point, i + 1 == points.len()));
        left -= leg;
        at = point;
    }
    best.unwrap_or((points[0], points.len() == 1))
}

/// Where a step from one spot to another ends against a circle it would
/// enter: the part of the step that runs across the line to the circle's
/// centre, set back onto the circle's edge. Nothing when no part does,
/// which is a step straight at the centre.
fn slide_along(from: Vec2, next: Vec2, centre: Vec2, reach: Fixed) -> Option<Vec2> {
    let (sx, sy) = (
        i128::from(next.x.raw) - i128::from(from.x.raw),
        i128::from(next.y.raw) - i128::from(from.y.raw),
    );
    let (nx, ny) = (
        i128::from(from.x.raw) - i128::from(centre.x.raw),
        i128::from(from.y.raw) - i128::from(centre.y.raw),
    );
    let norm = nx * nx + ny * ny;
    if norm == 0 {
        return None;
    }
    let inward = (sx * nx + sy * ny).min(0);
    let (tx, ty) = (sx - nx * inward / norm, sy - ny * inward / norm);
    if tx == 0 && ty == 0 {
        return None;
    }
    // Off the centre by the tangent stretch, then out to the edge.
    let (ox, oy) = (nx + tx, ny + ty);
    let off = i128::from(isqrt64(i64::try_from(ox * ox + oy * oy).ok()?));
    let edge = i128::from(reach.raw) + 4;
    let (ox, oy) = if off < edge && off > 0 {
        (ox * edge / off, oy * edge / off)
    } else {
        (ox, oy)
    };
    Some(Vec2 {
        x: Fixed {
            raw: i32::try_from(i128::from(centre.x.raw) + ox).ok()?,
        },
        y: Fixed {
            raw: i32::try_from(i128::from(centre.y.raw) + oy).ok()?,
        },
    })
}

/// What an entity's state has it do with its body this tick.
enum Goal {
    /// Run from this entity.
    Flee(Entity),
    /// Stand where it is.
    Stand,
    /// Stand and come round to a spot.
    Face(Vec2),
    /// Stand and come round to a heading.
    Turn(Angle),
    /// Walk to a spot until within a reach of it.
    Walk(Vec2, Fixed),
    /// Walk straight at a spot, round nothing, for as long as it is ahead.
    Straight(Vec2),
    /// Walk straight along a fear ray while open, routing around obstacles if blocked.
    FleeTo(Vec2),
}

impl Goal {
    /// The same goal for a body that cannot step: it comes round to where it would have walked.
    fn in_place(self) -> Self {
        match self {
            Self::Walk(dest, _) | Self::Straight(dest) | Self::FleeTo(dest) => Self::Face(dest),
            Self::Flee(_) => Self::Stand,
            Self::Stand | Self::Face(_) | Self::Turn(_) => self,
        }
    }
}
