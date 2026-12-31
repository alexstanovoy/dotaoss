//! Grips and airborne movement share the ordinary push owner and the normal damage queue.
use super::spell::Cast;
use crate::game::{
    ActionState, AreaQuery, CastOrigin, Entity, FollowControl, Hit, HitEffect, Landing, Leaping,
    MotionEnd, Obstacles, Pierce, Push, PushKind, PushPhase, RelocateOutcome, RelocateSpec, World,
    wire_id,
};
use dotaoss_core::{Act, Grab, NeutralAbility, Spell, State, point_ahead, rules, ticks_of_ms};
use dotaoss_proto::{DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};

impl World {
    pub fn rooted_or_leashed(&self, unit: Entity) -> bool {
        self.rooted(unit) || self.leashed(unit)
    }

    /// Validates a landing before committing any movement, disjoint, or tree destruction.
    pub fn relocate_unit(
        &mut self,
        unit: Entity,
        dest: Vec2,
        spec: RelocateSpec,
    ) -> RelocateOutcome {
        self.relocate_with_tree_source(unit, dest, spec, unit)
    }

    fn relocate_with_tree_source(
        &mut self,
        unit: Entity,
        dest: Vec2,
        spec: RelocateSpec,
        tree_source: Entity,
    ) -> RelocateOutcome {
        self.mark_changed();
        let Some(from) = self.pos(unit).filter(|_| self.alive(unit)) else {
            return RelocateOutcome::Blocked;
        };
        let seen_before = self.who_sees_actor_action(unit);
        if (spec.blocked_by_root_or_leash && self.rooted_or_leashed(unit))
            || (spec.respect_forced_move_immune && self.forced_move_immune(unit))
        {
            return RelocateOutcome::Blocked;
        }
        let aim = dotaoss_core::clamp_to_map(dest);
        let aim = if spec.clamp_to_walls {
            self.clamp_forced_step_for(unit, from, aim, spec.skip_fissure)
        } else {
            aim
        };
        let landing = if spec.clamp_to_walls {
            self.settle_landing_where(unit, aim, |spot| {
                self.forced_path_clear(unit, from, spot, spec.skip_fissure)
            })
        } else {
            self.settle_landing_for(unit, aim)
        };
        if !landing.cleared
            || (spec.clamp_to_walls
                && !self.forced_path_clear(unit, from, landing.at, spec.skip_fissure))
        {
            return RelocateOutcome::Blocked;
        }
        self.commit_relocation(unit, landing.at, spec);
        if spec.destroy_trees_radius > 0 {
            self.fell_trees_along(
                landing.at,
                landing.at,
                spec.destroy_trees_radius,
                tree_source,
            );
        }
        if from != landing.at {
            self.lay_bodies();
            self.refresh_sight();
            if !spec.ends_motion {
                self.tell_jump(unit, from, seen_before, spec.cause);
            }
        }
        RelocateOutcome::Landed(landing.at)
    }

    fn commit_relocation(&mut self, unit: Entity, at: Vec2, spec: RelocateSpec) {
        if spec.cancels_motion {
            self.cancel_displaced_motion_inner(unit, false, true);
        }
        if spec.interrupt_channel {
            if self.is_channelling(unit) {
                self.cancel_action(unit);
            }
            self.break_teleport(unit);
        }
        if spec.disjoint {
            self.disjoint(unit);
        }
        let moved = self.pos(unit) != Some(at);
        if moved {
            self.end_finished_move(unit);
        }
        self.move_pushed_unit(unit, at);
        if spec.order == dotaoss_core::OrderAfter::Stop {
            self.clear_displaced_orders(unit);
        }
        if moved {
            if let Some(motion) = self.motion.get_mut(unit) {
                motion.delta = Vec2::ZERO;
            }
            if !spec.clamp_to_walls {
                self.release_from_arenas(unit, at);
                self.release_from_kinetic_fields(unit, at);
            }
        }
    }

    /// A move order is over once its spot is reached: what carries the unit off that spot
    /// afterwards does not send it back there.
    fn end_finished_move(&mut self, unit: Entity) {
        if let Some(crate::game::UnitOrder::Move { pos }) = self.orders.get(unit).map(|o| o.current)
            && self.walked_to(unit, pos)
            && let Some(orders) = self.orders.get_mut(unit)
        {
            orders.current = crate::game::UnitOrder::Stand;
        }
    }

    /// Each unit vacates the other one's destination in the same relocation.
    pub fn swap_positions(&mut self, caster: Entity, target: Entity, tree_radius: i32) -> bool {
        let Some((from, to)) = self.pos(caster).zip(self.pos(target)) else {
            return false;
        };
        let spec = RelocateSpec {
            interrupt_channel: true,
            cause: dotaoss_proto::RelocationCause::Swap,
            cancels_motion: true,
            order: dotaoss_core::OrderAfter::Stop,
            ..RelocateSpec::default()
        };
        let seen_before = [caster, target].map(|unit| self.who_sees_actor_action(unit));
        for at in [from, to] {
            self.fell_trees_along(at, at, tree_radius, caster);
        }
        self.commit_relocation(caster, to, spec);
        self.commit_relocation(target, from, spec);
        self.lay_bodies();
        self.refresh_sight();
        self.tell_jump(caster, from, seen_before[0], spec.cause);
        self.tell_jump(target, to, seen_before[1], spec.cause);
        true
    }

    /// Whether `unit` is inside Chronosphere, Duel, or Black Hole, which Force Staff,
    /// Hurricane Pike and Geomagnetic Grip will not move it out of (build 6997 tooltips).
    pub fn locked_in_place(&self, unit: Entity) -> bool {
        self.in_duel(unit)
            || self.has_effect(unit, EffectId::CHRONOSPHERE_FREEZE)
            || self.has_effect(unit, EffectId::ENIGMA_BLACK_HOLE)
    }

    pub fn forced_move_immune(&self, unit: Entity) -> bool {
        self.stats
            .get(unit)
            .is_some_and(|stats| stats.forced_move_immune)
    }

    /// Fast check for whether any forced motion (vertical push, horizontal push, or Meat Hook)
    /// is currently active on `unit`.
    #[inline]
    pub fn has_forced_motion(&self, unit: Entity) -> bool {
        (!self.push.is_empty() && self.push.contains(unit))
            || (!self.horizontal_push.is_empty() && self.horizontal_push.contains(unit))
            || self.held_by_hook(unit)
    }

    /// Whether `unit` is under a forced motion that started strictly after `since_tick` (or a
    /// Meat Hook drag), used so a pre-existing push does not override a newer Toss.
    #[inline]
    pub fn has_newer_forced_motion(&self, unit: Entity, since_tick: u32) -> bool {
        self.push.get(unit).is_some_and(|p| p.began > since_tick)
            || self
                .horizontal_push
                .get(unit)
                .is_some_and(|p| p.began > since_tick)
            || self.held_by_hook(unit)
    }

    /// The states the forced motions moving a unit hold it in ([`Push::states`]), both the one
    /// that carries it and one that runs beside it on the other axis, plus a Meat Hook drag.
    #[inline]
    pub fn motion_states(&self, unit: Entity) -> State {
        if self.push.is_empty()
            && self.horizontal_push.is_empty()
            && self.hook.is_empty()
            && self.snapfire.hops.is_empty()
        {
            return State::NONE;
        }
        let mut held = State::NONE;
        if !self.push.is_empty()
            && let Some(push) = self.push.get(unit)
        {
            held |= push.states();
        }
        if !self.horizontal_push.is_empty()
            && let Some(push) = self.horizontal_push.get(unit)
        {
            held |= push.states();
        }
        if self.held_by_hook(unit) || self.is_cookie_hopping(unit) {
            held |= State::PHASED;
        }
        held
    }

    pub fn can_carry_ally(&self, caster: Entity, ally: Entity) -> bool {
        !self.in_duel(ally) && self.can_carry_dueling_ally(caster, ally)
    }

    /// As [`can_carry_ally`](Self::can_carry_ally), for what takes an ally out of a Duel too.
    pub fn can_carry_dueling_ally(&self, caster: Entity, ally: Entity) -> bool {
        self.alive(ally)
            && self.team.get(ally) == self.team.get(caster)
            && !self.is_out_of_world(ally)
            && !self.is_swallowed(ally)
            && !self.is_infesting(ally)
            && !self.is_cart_passenger(ally)
    }

    /// Effective knockback/forced-movement resistance in basis points for `on` pushed by `source`.
    pub fn knockback_resist_bp(&self, source: Entity, on: Entity) -> i32 {
        let enemy = self.team.get(source) != self.team.get(on);
        self.stats
            .get(on)
            .map_or(0, |s| s.knockback_resist_bp(enemy))
    }

    /// Scales an integer forced-movement distance by `on`'s knockback resistance against `source`.
    pub fn scale_knockback_distance(&self, source: Entity, on: Entity, distance: i32) -> i32 {
        let resist = self.knockback_resist_bp(source, on);
        (i64::from(distance) * i64::from((rules::NOMINAL_BP - resist).max(0))
            / i64::from(rules::NOMINAL_BP)) as i32
    }

    /// Nullifier's continuous-dispel forced-movement distance reduction percent (`0..=100`) on `on`.
    pub fn nullifier_force_reduction_pct(&self, on: Entity) -> i32 {
        let Some(mods) = self.modifiers.get(on) else {
            return 0;
        };
        let mut best = 0;
        for held in mods.active() {
            if let dotaoss_core::ModifierKind::ItemBuff { item, index, .. } = held.kind
                && let Some(def) = dotaoss_core::item_def(item)
                && let Some(template) = def.modifiers.get(usize::from(index))
                && template.continuous_dispel
                && !self.blocks_instant_effect(on, template.pierces_immunity)
            {
                best = best.max(def.value_int("knockback_reduction").clamp(0, 100));
            }
        }
        best
    }

    /// Scales an allied (or self) forced-movement distance by Nullifier's reduction on `on`.
    pub fn scale_allied_forced_distance(&self, source: Entity, on: Entity, distance: i32) -> i32 {
        if self.team.get(source) != self.team.get(on) {
            return distance;
        }
        let cut = self.nullifier_force_reduction_pct(on);
        (i64::from(distance) * i64::from((100 - cut).clamp(0, 100)) / 100) as i32
    }

    /// Whether `unit` is lifted by a cyclone/tornado or banished out of world, interrupting
    /// horizontal ability dashes such as Viper Nose Dive and Mirana Leap.
    pub fn motion_interrupted_by_cyclone(&self, unit: Entity) -> bool {
        self.is_out_of_world(unit)
            || self
                .working_modifiers(unit)
                .any(|held| dotaoss_core::lifts_as_cyclone(held.kind.effect_id()))
    }

    /// Pushes `victim` radially away from `from` over `duration_ticks`, routing knockback
    /// resistance once through [`Self::start_forced_motion`].
    pub fn push_unit_away(
        &mut self,
        source: Entity,
        victim: Entity,
        ability: dotaoss_proto::AbilityId,
        from: Vec2,
        distance: i32,
        duration_ticks: u32,
    ) {
        if distance <= 0
            || duration_ticks == 0
            || self.stats.get(victim).is_some_and(|s| s.forced_move_immune)
        {
            return;
        }
        self.interrupt_marci_motion(victim);
        let Some(vpos) = self.pos(victim) else {
            return;
        };
        let facing = if vpos == from {
            self.facing_of(source)
        } else {
            dotaoss_core::facing_towards(from, vpos)
        };
        let aim = dotaoss_core::clamp_to_map(point_ahead(vpos, facing, rules::units(distance)));
        let speed = rules::units(
            (i64::from(distance) * i64::from(rules::TICKS_PER_SECOND) / i64::from(duration_ticks))
                .max(1) as i32,
        );
        let mut push = self
            .push_from(source, Inflictor::Ability(ability), [vpos, aim], speed)
            .with_clock(self.tick, duration_ticks);
        if ability != dotaoss_proto::AbilityId::POWER_COGS {
            push.kind = PushKind::Displace;
        }
        self.start_forced_motion(victim, push);
    }

    pub fn clamp_forced_step(&self, unit: Entity, from: Vec2, to: Vec2) -> Vec2 {
        self.clamp_forced_step_for(unit, from, to, false)
    }

    /// Returns the combined two-axis [`dotaoss_core::ForcedMotion`] view currently active on `unit`.
    pub fn forced_motion_of(&self, unit: Entity) -> dotaoss_core::ForcedMotion {
        let mut motion = self
            .push
            .get(unit)
            .map_or_else(dotaoss_core::ForcedMotion::empty, |push| {
                push.to_forced_motion()
            });
        if let Some(horiz) = self.horizontal_push.get(unit)
            && let Some(plane) = horiz.to_forced_motion().plane
        {
            motion.set_plane(plane);
        }
        motion
    }

    /// Advances `unit` one tick from `from` along any of the seven [`dotaoss_core::Path`] shapes.
    pub fn step_along(&self, unit: Entity, from: Vec2, along: dotaoss_core::Along) -> Vec2 {
        use dotaoss_core::Path;
        let now = dotaoss_proto::Tick::new(self.tick);
        match along.path {
            Path::Line { aim } => {
                if along.speed > Fixed::ZERO {
                    dotaoss_core::clamp_to_map(dotaoss_core::move_towards(
                        from,
                        aim,
                        dotaoss_core::per_tick(along.speed),
                    ))
                } else {
                    let rem = along.lasts.count();
                    if rem <= 1 {
                        return dotaoss_core::clamp_to_map(aim);
                    }
                    let dist = dotaoss_core::isqrt64((aim - from).length_squared());
                    let step_raw = (dist / i64::from(rem)).max(0) as i32;
                    if step_raw <= 0 {
                        dotaoss_core::clamp_to_map(aim)
                    } else {
                        dotaoss_core::clamp_to_map(dotaoss_core::move_towards(
                            from,
                            aim,
                            Fixed { raw: step_raw },
                        ))
                    }
                }
            }
            Path::Arc { .. } => along.arc_step(from, now),
            Path::Follow { anchor, gap } => {
                let Some(to) = self.of_wire(anchor).and_then(|entity| self.pos(entity)) else {
                    return from;
                };
                let end = dotaoss_core::move_towards(to, from, gap);
                dotaoss_core::move_towards(from, end, dotaoss_core::per_tick(along.speed))
            }
            Path::Chase { target } => {
                let Some(to) = self.of_wire(target).and_then(|entity| self.pos(entity)) else {
                    return from;
                };
                if along.speed > Fixed::ZERO {
                    dotaoss_core::move_towards(from, to, dotaoss_core::per_tick(along.speed))
                } else {
                    from
                }
            }
            Path::Carried { by, offset } => {
                let Some(carrier_pos) = self.of_wire(by).and_then(|entity| self.pos(entity)) else {
                    return from;
                };
                dotaoss_core::clamp_to_map(carrier_pos + offset)
            }
            Path::Steered { desired, turn_rate } => {
                let step = dotaoss_core::per_tick(along.speed);
                if step <= Fixed::ZERO {
                    return from;
                }
                let current = self.facing_of(unit);
                let goal = desired
                    .or_else(|| self.steered_order_heading(unit, from))
                    .unwrap_or(current);
                let heading = dotaoss_core::turn_towards(current, goal, turn_rate.brads);
                dotaoss_core::clamp_to_map(point_ahead(from, heading, step))
            }
            Path::Orbit { .. } => along.orbit_at(now),
        }
    }

    pub fn steered_order_heading(&self, unit: Entity, from: Vec2) -> Option<dotaoss_proto::Angle> {
        use crate::game::UnitOrder;
        let spot = match self.orders.get(unit)?.current {
            UnitOrder::Move { pos } | UnitOrder::AttackMove { pos } => Some(pos),
            UnitOrder::Direction { by } => Some(from + by),
            UnitOrder::Attack { target, last_seen } => self.pos(target).or(Some(last_seen)),
            _ => None,
        }?;
        (spot != from).then(|| dotaoss_core::facing_towards(from, spot))
    }

    pub fn clamp_forced_step_for(
        &self,
        unit: Entity,
        from: Vec2,
        to: Vec2,
        skip_fissure: bool,
    ) -> Vec2 {
        clamp_step(from, to, |at| {
            self.forced_path_clear(unit, from, at, skip_fissure)
        })
    }

    fn forced_path_clear(&self, unit: Entity, from: Vec2, to: Vec2, skip_fissure: bool) -> bool {
        let body = self.landing_body(unit);
        if body.pathing_flight {
            return true;
        }
        let walls = Obstacles {
            field: &self.clearance,
            extra: &[],
            base_blockers: self.walking_base_blockers(unit),
            team: body.team,
            fissures: &self.fissures,
            skip_fissure_of: None,
        };
        walls.map_clear(from, to, body.radius)
            && (skip_fissure || walls.fissure_clear(from, to, body.radius))
            && self.forced_barriers_clear(unit, body.team, from, to)
    }

    fn forced_barriers_clear(&self, unit: Entity, side: Team, from: Vec2, to: Vec2) -> bool {
        if self.blocks_instant_effect(unit, false) {
            return true;
        }
        let stays_on_side = |center: Vec2, radius: Fixed| {
            if from.within(center, radius) {
                to.within(center, radius)
            } else {
                dotaoss_core::segment_distance_squared(center, from, to) > radius.squared_raw()
            }
        };
        let opposing = |team, formation| team != side && formation == 0;
        self.mars
            .arenas
            .iter()
            .filter(|wall| opposing(wall.team, wall.formation_left))
            .all(|wall| stays_on_side(wall.center, wall.radius))
            && self
                .disruptor
                .fields
                .iter()
                .filter(|wall| opposing(wall.team, wall.formation_left))
                .all(|wall| stays_on_side(wall.center, wall.radius))
            && self
                .disruptor
                .fences
                .iter()
                .filter(|wall| opposing(wall.team, wall.formation_left))
                .all(|wall| {
                    crate::game::segment_segment_distance_squared(from, to, wall.a, wall.b)
                        >= wall.half_thickness.squared_raw()
                })
    }

    /// Whether `push` would be admitted by [`Self::start_forced_motion`] on `on`.
    pub fn can_start_forced_motion(&self, on: Entity, push: &Push) -> bool {
        if !self.alive(on) || self.held_by_hook(on) || self.is_out_of_world(on) {
            return false;
        }
        if let PushPhase::Follow { control, .. } = push.phase
            && self.follow_interrupted(on, control)
        {
            return false;
        }
        if !push.policy(on).moves_the_immovable && self.forced_move_immune(on) {
            return false;
        }
        let Some(existing) = self.push.get(on).copied() else {
            return true;
        };
        if existing.is_orthogonal_to(*push) {
            if push.is_horizontal_only() {
                return self
                    .horizontal_push
                    .get(on)
                    .copied()
                    .is_none_or(|h| push.priority() >= h.priority());
            }
            return true;
        }
        push.priority() >= existing.priority()
    }

    fn follow_interrupted(&self, on: Entity, rule: FollowControl) -> bool {
        match rule {
            FollowControl::RootOrLeash => self.rooted_or_leashed(on),
            FollowControl::HardInterrupt => dotaoss_core::control::ActionControl {
                held: self.controlled(on, dotaoss_core::Control::Stun),
                ..self.action_control(on)
            }
            .interrupts_channel(),
        }
    }

    pub fn start_body_follow(
        &mut self,
        on: Entity,
        anchor: Entity,
        ability: dotaoss_proto::AbilityId,
        speed: Fixed,
        gap: Fixed,
        control: FollowControl,
    ) -> bool {
        let Some((from, aim)) = self.pos(on).zip(self.pos(anchor)) else {
            return false;
        };
        let mut push = self.push_from(on, Inflictor::Ability(ability), [from, aim], speed);
        push.phase = PushPhase::Follow {
            anchor,
            gap,
            control,
        };
        self.start_forced_motion(on, push)
    }

    pub fn body_follows(&self, on: Entity, ability: dotaoss_proto::AbilityId) -> bool {
        self.push.get(on).is_some_and(|push| {
            push.inflictor == Inflictor::Ability(ability)
                && matches!(push.phase, PushPhase::Follow { .. })
        })
    }

    pub fn stop_body_follow(&mut self, on: Entity, ability: dotaoss_proto::AbilityId) {
        if self.body_follows(on, ability) {
            self.push.remove(on);
        }
    }

    pub fn tick_body_follow(&mut self, on: Entity, at: Vec2, mut push: Push) {
        let PushPhase::Follow {
            anchor,
            gap,
            control,
        } = push.phase
        else {
            return;
        };
        let Some(to) = self.pos(anchor).filter(|_| self.alive(anchor)) else {
            self.push.remove(on);
            return;
        };
        if self.is_out_of_world(on) || self.held_by_hook(on) || self.follow_interrupted(on, control)
        {
            self.push.remove(on);
            return;
        }
        let end = dotaoss_core::move_towards(to, at, gap);
        let along = dotaoss_core::Along::new(
            dotaoss_core::Path::Follow {
                anchor: wire_id(anchor),
                gap,
            },
            dotaoss_proto::Tick::new(push.began),
            dotaoss_proto::Ticks::new(push.lasts),
            push.speed,
        );
        let next = self.step_along(on, at, along);
        self.move_pushed_unit(on, next);
        if next == end {
            self.finish_push_position(on, next);
        } else {
            push.aim = end;
            self.push.insert(on, push);
        }
    }

    fn scale_push_knockback(&self, on: Entity, push: &mut Push) {
        let enemy = self.team.get(push.source) != self.team.get(on);
        let regular_motion = !matches!(
            push.phase,
            PushPhase::Grip { .. } | PushPhase::ReboundDash { .. }
        ) && !push.is_marci_motion();
        let scales_resist =
            regular_motion && (enemy || matches!(push.inflictor, Inflictor::Item(_)));
        let resist = if scales_resist {
            self.knockback_resist_bp(push.source, on)
        } else {
            0
        };
        let allied_ability_nullifier_cut = if regular_motion
            && !enemy
            && push.source != on
            && matches!(push.inflictor, Inflictor::Ability(_))
        {
            self.nullifier_force_reduction_pct(on)
        } else {
            0
        };
        if resist == 0 && allied_ability_nullifier_cut == 0 {
            return;
        }
        let origin = match push.phase {
            PushPhase::Arc { from, .. } => from,
            _ => self.pos(on).unwrap_or(push.clear),
        };
        let nom = i64::from(rules::NOMINAL_BP);
        let keep_resist = i64::from((rules::NOMINAL_BP - resist).max(0));
        let keep_nullifier = i64::from((100 - allied_ability_nullifier_cut).clamp(0, 100));
        let dx = i64::from(push.aim.x.raw) - i64::from(origin.x.raw);
        let dy = i64::from(push.aim.y.raw) - i64::from(origin.y.raw);
        push.aim = dotaoss_core::clamp_to_map(Vec2 {
            x: Fixed {
                raw: (i64::from(origin.x.raw) + dx * keep_resist / nom * keep_nullifier / 100)
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            },
            y: Fixed {
                raw: (i64::from(origin.y.raw) + dy * keep_resist / nom * keep_nullifier / 100)
                    .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
            },
        });
        if push.lasts > 0 && push.speed.raw > 0 {
            push.speed = Fixed {
                raw: (i64::from(push.speed.raw) * keep_resist / nom * keep_nullifier / 100)
                    .clamp(1, i64::from(i32::MAX)) as i32,
            };
        }
    }

    /// Starts forced movement through one checked priority gate: orthogonal horizontal and
    /// vertical controllers run concurrently; same-axis controllers use priority + newest-wins.
    pub fn start_forced_motion(&mut self, on: Entity, mut push: Push) -> bool {
        if !self.can_start_forced_motion(on, &push) {
            return false;
        }
        self.end_finished_move(on);
        self.scale_push_knockback(on, &mut push);
        if let Some(existing) = self.push.get(on).copied() {
            if existing.is_orthogonal_to(push) {
                if push.kind == PushKind::Carry && self.is_channelling(on) {
                    self.cancel_action(on);
                }
                if push.is_vertical() {
                    self.horizontal_push.insert(on, existing);
                    self.push.insert(on, push);
                } else {
                    self.horizontal_push.insert(on, push);
                }
                self.forget_walk(on);
                return true;
            }
            if self.replace_flight_plane_with_pull(on, existing, push) {
                return true;
            }
        }
        let preserved = self.cancel_displaced_motion_inner(on, false, true);
        if !self.landing_clear(on, push.clear)
            && let Some(clear) = preserved
        {
            push.clear = clear;
        }
        if push.kind == PushKind::Carry && self.is_channelling(on) {
            self.cancel_action(on);
        }
        self.push.insert(on, push);
        self.forget_walk(on);
        true
    }

    fn replace_flight_plane_with_pull(&mut self, on: Entity, existing: Push, push: Push) -> bool {
        let (
            Inflictor::Ability(ability),
            PushPhase::Arc {
                height,
                started,
                duration,
                landing,
                ..
            },
        ) = (existing.inflictor, existing.phase)
        else {
            return false;
        };
        if !push.is_horizontal_only() || height <= 0 {
            return false;
        }
        let Some(row) = dotaoss_core::flight_row(ability) else {
            return false;
        };
        if row.when_pulled != dotaoss_core::WhenPulled::KeepsHeight {
            return false;
        }
        let cur = self.pos(on).unwrap_or(existing.clear);
        let mut kept = existing;
        kept.aim = cur;
        kept.clear = cur;
        kept.phase = PushPhase::Arc {
            from: cur,
            started,
            duration,
            height,
            tree_radius: 0,
            landing: (row.impact != dotaoss_core::PulledImpact::Lost)
                .then_some(landing)
                .flatten(),
        };
        if push.kind == PushKind::Carry && self.is_channelling(on) {
            self.cancel_action(on);
        }
        self.push.insert(on, kept);
        self.horizontal_push.insert(on, push);
        self.forget_walk(on);
        true
    }

    pub fn push_from(
        &self,
        source: Entity,
        inflictor: Inflictor,
        [from, aim]: [Vec2; 2],
        speed: Fixed,
    ) -> Push {
        Push {
            source,
            inflictor,
            team: self.team.get(source).copied().unwrap_or(Team::Neutral),
            aim,
            speed,
            clear: from,
            effect: match inflictor {
                Inflictor::Ability(id) => dotaoss_core::neutral_push_effect(id),
                _ => None,
            },
            kind: PushKind::Carry,
            phase: PushPhase::Ground,
            began: self.tick,
            lasts: 0,
            landing_tree_radius: 0,
        }
    }

    /// A timed horizontal displacement with an optional effect at the resolved landing.
    pub fn start_linear_push_to(
        &mut self,
        source: Entity,
        on: Entity,
        inflictor: Inflictor,
        aim: Vec2,
        duration: u32,
        landing: Option<Landing>,
    ) -> bool {
        let Some(from) = self.pos(on) else {
            return false;
        };
        let (tree_radius, breaks_leash, effect) = match inflictor {
            Inflictor::Item(item) => {
                let def = dotaoss_core::item_def(item);
                let effect = match def.map(|d| d.effect) {
                    Some(dotaoss_core::UseSpec::ForcePush(
                        dotaoss_core::ForceKind::Force { .. }
                        | dotaoss_core::ForceKind::Pike { .. },
                    )) => Some(dotaoss_proto::EffectId::FORCE_STAFF_ACTIVE),
                    Some(dotaoss_core::UseSpec::ForcePush(dotaoss_core::ForceKind::Harpoon {
                        ..
                    })) => Some(dotaoss_proto::EffectId::HARPOON_PULL),
                    _ => None,
                };
                (
                    self.hull
                        .get(on)
                        .map_or(rules::HERO_COLLISION, |hull| hull.collision.to_int()),
                    def.is_some_and(|def| def.effect.breaks_leash()),
                    effect,
                )
            }
            _ => (0, false, None),
        };
        let mut push = self
            .push_from(
                source,
                inflictor,
                [from, dotaoss_core::clamp_to_map(aim)],
                Fixed::ZERO,
            )
            .in_arc(self.tick, duration, 0, tree_radius, landing);
        push.effect = effect;
        push.kind = PushKind::Displace;
        if !self.start_forced_motion(on, push) {
            return false;
        }
        if breaks_leash
            && self.remove_modifiers_where(on, crate::game::RemovalReason::Removed, |held| {
                matches!(held.kind, dotaoss_core::ModifierKind::PounceLeash { .. })
            }) > 0
        {
            self.ensure_stats(on);
        }
        true
    }

    pub fn push_linear_away(
        &mut self,
        source: Entity,
        target: Entity,
        ability: dotaoss_proto::AbilityId,
        from: Vec2,
        distance: Fixed,
        duration: u32,
    ) {
        if distance <= Fixed::ZERO || duration == 0 {
            return;
        }
        let Some(at) = self.pos(target) else {
            return;
        };
        let facing = if at == from {
            self.facing_of(source)
        } else {
            dotaoss_core::facing_towards(from, at)
        };
        let to = point_ahead(at, facing, distance);
        let to = clamp_step(at, to, |end| {
            self.body_in_the_way(target, at, end).is_none()
        });
        self.start_linear_push_to(
            source,
            target,
            Inflictor::Ability(ability),
            to,
            duration,
            None,
        );
    }

    /// Cleans up owner state when an active forced motion, leap, pounce, clone hop, grapple,
    /// or grab is cancelled, settling terrain placement when no replacement motion takes over.
    pub fn cancel_displaced_motion(&mut self, on: Entity) {
        self.cancel_displaced_motion_inner(on, true, true);
    }

    /// Hands off any active forced motion or grapple pull to a hide, banish, passenger, or
    /// hook owner, preserving its clear-ground fallback for deferred landing settlement.
    pub fn handoff_forced_motion_to_owner(&mut self, on: Entity) {
        let had_motion = self.push.contains(on)
            || self.horizontal_push.contains(on)
            || self
                .motion_assist
                .grapple_pulls
                .iter()
                .any(|pull| pull.owner == on)
            || self.kez.grapples.iter().any(|grapple| grapple.owner == on)
            || self.viper.dives.iter().any(|dive| dive.owner == on)
            || self.mirana.leaps.iter().any(|leap| leap.unit == on);
        self.end_finished_move(on);
        let preserved = self.cancel_displaced_motion_inner(on, false, false);
        if had_motion && self.alive(on) {
            self.record_pending_landing(on, self.pathing_capabilities(on), 0, preserved);
        }
    }

    fn cancel_displaced_motion_inner(
        &mut self,
        on: Entity,
        settle: bool,
        cancel_hero_leaps: bool,
    ) -> Option<Vec2> {
        let had_grapple = self
            .motion_assist
            .grapple_pulls
            .iter()
            .any(|pull| pull.owner == on)
            || self.kez.grapples.iter().any(|grapple| grapple.owner == on);
        let existing = self.push.remove(on);
        let existing_h = self.horizontal_push.remove(on);
        let preserved = existing
            .or(existing_h)
            .map(|push| push.clear)
            .filter(|&spot| self.landing_clear(on, spot));
        if let Some(existing) = existing {
            if existing.inflictor == Inflictor::Ability(dotaoss_proto::AbilityId::POWER_COGS) {
                self.clear_cog_push(on);
            }
            if matches!(existing.phase, PushPhase::Grip { .. }) {
                self.cancel_action(existing.source);
            }
            self.monkey_king.leaps.retain(|leap| leap.unit != on);
        }
        self.kez.grapples.retain(|grapple| grapple.owner != on);
        self.motion_assist
            .grapple_pulls
            .retain(|pull| pull.owner != on);
        if self.modifiers.get(on).is_some_and(|mods| {
            mods.active()
                .any(|held| matches!(held.kind, dotaoss_core::ModifierKind::Pounce { .. }))
        }) {
            self.remove_stat_modifiers_where(on, crate::game::RemovalReason::Removed, |held| {
                matches!(held.kind, dotaoss_core::ModifierKind::Pounce { .. })
            });
        }
        self.crystal_maiden.clone_hops.retain(|hop| hop.unit != on);
        let had_hero_motion = self.cancel_displaced_hero_motion(on, cancel_hero_leaps);
        if settle
            && (existing.is_some() || existing_h.is_some() || had_grapple || had_hero_motion)
            && let Some(at) = self.pos(on)
        {
            self.settle_displaced_landing(on, at, preserved);
        }
        preserved
    }

    fn cancel_displaced_hero_motion(&mut self, on: Entity, cancel_hero_leaps: bool) -> bool {
        let had_nose_dive = self.viper.dives.iter().any(|dive| dive.owner == on);
        if had_nose_dive {
            self.viper.dives.retain(|dive| dive.owner != on);
            self.take_modifier(on, dotaoss_core::ModifierKind::ViperNoseDive, Some(on));
        }
        let had_mirana_leap = self.mirana.leaps.iter().any(|leap| leap.unit == on);
        if had_mirana_leap {
            self.mirana.leaps.retain(|leap| leap.unit != on);
            self.remove_stat_effect(
                on,
                crate::game::RemovalReason::Removed,
                EffectId::MIRANA_LEAP,
            );
        }
        if !cancel_hero_leaps {
            return had_nose_dive || had_mirana_leap;
        }
        let had_blast_off = self.techies.blast_offs.iter().any(|l| l.caster == on);
        if had_blast_off {
            self.techies.blast_offs.retain(|l| l.caster != on);
            self.remove_stat_effect(
                on,
                crate::game::RemovalReason::Removed,
                EffectId::BLAST_OFF_LEAP,
            );
        }
        for toss in self
            .tiny
            .tosses
            .iter_mut()
            .filter(|flight| flight.grabbed == on && !flight.cargo_dead)
        {
            toss.horizontal_overridden = true;
        }
        let had_shield_crash = self.pangolier.hops.iter().any(|hop| hop.caster == on);
        if had_shield_crash {
            self.pangolier.hops.retain(|hop| hop.caster != on);
            self.remove_stat_effect(
                on,
                crate::game::RemovalReason::Removed,
                EffectId::SHIELD_CRASH_JUMP,
            );
        }
        let had_vacuum = self.cancel_displaced_vacuum(on);
        had_nose_dive || had_mirana_leap || had_blast_off || had_shield_crash || had_vacuum
    }

    fn cancel_displaced_vacuum(&mut self, on: Entity) -> bool {
        let mut vacuum_dmg = None;
        let had_vacuum = self.dark_seer.pulls.iter().any(|pull| pull.victim == on);
        if had_vacuum {
            self.dark_seer.pulls.retain(|pull| {
                if pull.victim == on {
                    if pull.damage > 0 {
                        vacuum_dmg = Some((pull.owner, pull.damage));
                    }
                    false
                } else {
                    true
                }
            });
            self.remove_stat_effect(
                on,
                crate::game::RemovalReason::Removed,
                EffectId::DARK_SEER_VACUUM,
            );
            if let Some((owner, damage)) = vacuum_dmg
                && self.alive(on)
            {
                self.push_hit(
                    Some(owner),
                    on,
                    damage,
                    DamageKind::Magical,
                    Some(Inflictor::Ability(dotaoss_proto::AbilityId::VACUUM)),
                );
            }
        }
        had_vacuum
    }

    pub fn start_ability_motion(
        &mut self,
        on: Entity,
        caster: Entity,
        ability: dotaoss_proto::AbilityId,
        aim: Vec2,
        duration: u32,
        height: i32,
    ) -> bool {
        let Some(from) = self.pos(on) else {
            return false;
        };
        let push = self
            .push_from(
                caster,
                Inflictor::Ability(ability),
                [from, dotaoss_core::clamp_to_map(aim)],
                Fixed::ZERO,
            )
            .in_arc(self.tick, duration, height, 0, None);
        self.start_forced_motion(on, push)
    }

    pub fn start_grab(&mut self, cast: Cast, spec: &Grab, target: Target) -> bool {
        let Some(on) = self
            .foe_aimed_at(cast, target)
            .filter(|u| self.is_hero(*u) && !self.wears_illusion(*u))
        else {
            return false;
        };
        let Some(at) = self.pos(on) else {
            return false;
        };
        let combo = self.journey(cast.caster).map_or(0, |(_, _, throws)| throws);
        let push = Push {
            effect: Some(spec.grabbed_effect),
            phase: PushPhase::Grip {
                started: self.tick,
                level: cast.level,
                contacted: false,
                combo,
            },
            ..self.push_from(
                cast.caster,
                Inflictor::Ability(cast.ability.id()),
                [at, at],
                Fixed::ZERO,
            )
        };
        self.start_forced_motion(on, push)
    }
    pub fn grab_channel_holds(
        &self,
        caster: Entity,
        ability: NeutralAbility,
        target: Target,
    ) -> bool {
        let Some(on) = self.unit_aimed_at(target) else {
            return false;
        };
        self.push.get(on).is_some_and(|push| {
            push.source == caster
                && push.inflictor == Inflictor::Ability(ability.id())
                && push.carries()
        })
    }
    pub fn end_grab_channel(&mut self, caster: Entity, ability: NeutralAbility, target: Target) {
        let Some(on) = self.unit_aimed_at(target) else {
            return;
        };
        let ours = self.push.get(on).is_some_and(|p| {
            p.source == caster
                && p.inflictor == Inflictor::Ability(ability.id())
                && matches!(p.phase, PushPhase::Grip { .. })
        });
        if ours {
            self.push.remove(on);
            self.forget_walk(on);
        }
    }
    pub fn tick_grip(&mut self, on: Entity, mut push: Push) {
        let PushPhase::Grip {
            started,
            level,
            mut contacted,
            combo,
        } = push.phase
        else {
            return;
        };
        let Inflictor::Ability(id) = push.inflictor else {
            self.push.remove(on);
            return;
        };
        let Some(ability) = NeutralAbility::of(id) else {
            self.push.remove(on);
            return;
        };
        let Spell::Cast {
            act: Act::Grab(spec),
            ..
        } = *ability.spell()
        else {
            self.push.remove(on);
            return;
        };
        let source = push.source;
        let owns = self.action.get(source).is_some_and(|action| {
            matches!(
                action.state,
                ActionState::CastAbility {
                    slot,
                    target: Target::Unit(victim),
                    phase: crate::game::ActionPhase::During { .. },
                } if victim == wire_id(on) && self.ability_in(source, slot) == id
            )
        });
        let interrupted = (!ability.entry().def.cast_while_stunned
            && self.channel_interrupted(source))
            || self.silenced(source);
        if !self.alive(push.source) || !owns || interrupted {
            self.push.remove(on);
            self.forget_walk(on);
            return;
        }
        let age = self.tick.saturating_sub(started);
        if !contacted && age >= spec.contact_after {
            self.journey_contact(push.source, on, spec.contact_ability, false);
            contacted = true;
        }
        if age >= spec.duration {
            self.launch_grab(on, push, ability, level, combo, spec);
        } else {
            push.phase = PushPhase::Grip {
                started,
                level,
                contacted,
                combo,
            };
            self.push.insert(on, push);
        }
    }
    fn launch_grab(
        &mut self,
        on: Entity,
        mut push: Push,
        _ability: NeutralAbility,
        level: u8,
        combo: u8,
        spec: &Grab,
    ) {
        let (Some(at), Some(source)) = (self.pos(on), self.transform.get(push.source)) else {
            self.push.remove(on);
            return;
        };
        push.aim =
            dotaoss_core::clamp_to_map(point_ahead(at, source.facing, rules::units(spec.distance)));
        push.effect = Some(spec.thrown_effect);
        let damage = (i64::from(spec.damage) + i64::from(spec.damage_per_throw) * i64::from(combo))
            .clamp(0, i32::MAX.into()) as i32;
        let landing = Landing {
            damage,
            health_growth: Some(spec.health_growth),
            level,
            kind: DamageKind::Pure,
            stun: spec.stun,
            origin: self.running_cast_origin(Some(push.source)),
            leap: None,
            area_radius: 0,
        };
        push.phase = PushPhase::Arc {
            from: at,
            started: self.tick,
            duration: spec.flight,
            height: spec.height,
            tree_radius: 0,
            landing: Some(landing),
        };
        self.note_journey_throw(push.source);
        self.push.insert(on, push);
    }
    pub fn tick_arc(&mut self, on: Entity, mut push: Push) {
        let PushPhase::Arc {
            from,
            started,
            duration,
            landing,
            ..
        } = push.phase
        else {
            return;
        };
        let mk_leap = self.mk_leap_motion(on, push);
        if self.motion_cut_short(on, push) {
            self.push.remove(on);
            if mk_leap {
                self.finish_mk_leap(on, self.pos(on).unwrap_or(from), true);
            } else if let Some(at) = self.pos(on) {
                self.settle_displaced_landing(on, at, Some(push.clear));
            }
            self.forget_walk(on);
            return;
        }
        assert!(duration > 0);
        let age = self.tick.saturating_sub(started).min(duration);
        let before = self.pos(on).unwrap_or(from);
        let along = dotaoss_core::Along::new(
            dotaoss_core::Path::Arc {
                from,
                aim: push.aim,
            },
            dotaoss_proto::Tick::new(started),
            dotaoss_proto::Ticks::new(duration),
            push.speed,
        );
        let aim = self.step_along(on, before, along);
        let next = self.clear_push_step(on, before, aim, &mut push);
        if age == duration {
            self.push.insert(on, push);
            self.finish_arc(on, push, next, landing, mk_leap);
        } else {
            self.move_pushed_unit(on, next);
            self.push.insert(on, push);
        }
    }

    fn motion_cut_short(&self, on: Entity, push: Push) -> bool {
        let end = push.policy(on).ended_by;
        let captured = || self.held_by_hook(on) || self.is_out_of_world(on) || self.is_cycloned(on);
        let disabled = || self.controlled(on, dotaoss_core::Control::Stun) || self.hexed(on);
        if (end >= MotionEnd::Capture && captured()) || (end >= MotionEnd::Disable && disabled()) {
            return true;
        }
        if push.source == on
            && let Inflictor::Ability(ability) = push.inflictor
            && let Some(row) = dotaoss_core::flight_row(ability)
        {
            let ended = row.ended_by;
            return (ended.contains(State::STUNNED)
                && self.controlled(on, dotaoss_core::Control::Stun))
                || (ended.contains(State::HEXED) && self.hexed(on))
                || (ended.contains(State::ROOTED) && self.rooted(on))
                || (ended.contains(State::LEASHED) && self.leashed(on))
                || (ended.contains(State::TAUNTED) && (self.taunted(on) || self.in_duel(on)));
        }
        false
    }

    /// Advances an orthogonal horizontal motion controller running alongside a vertical arc.
    pub fn tick_horizontal_push(&mut self, on: Entity) {
        let Some(mut push) = self.horizontal_push.get(on).copied() else {
            return;
        };
        let Some(before) = self.pos(on).filter(|_| self.alive(on)) else {
            self.horizontal_push.remove(on);
            return;
        };
        let (next, done) = match push.phase {
            PushPhase::Arc {
                from,
                started,
                duration,
                ..
            } => {
                let duration = duration.max(1);
                let age = self.tick.saturating_sub(started).min(duration);
                let along = dotaoss_core::Along::new(
                    dotaoss_core::Path::Arc {
                        from,
                        aim: push.aim,
                    },
                    dotaoss_proto::Tick::new(started),
                    dotaoss_proto::Ticks::new(duration),
                    push.speed,
                );
                (self.step_along(on, before, along), age == duration)
            }
            PushPhase::Ground => {
                let step = dotaoss_core::move_towards(
                    before,
                    push.aim,
                    dotaoss_core::per_tick(push.speed),
                );
                let expired = push.lasts > 0 && self.tick.saturating_sub(push.began) >= push.lasts;
                (step, expired || step == before || step == push.aim)
            }
            PushPhase::Chase { .. } | PushPhase::Steered { .. } | PushPhase::Orbit { .. } => {
                let Some((step, finished)) = self.advance_along_phase(on, before, push) else {
                    self.horizontal_push.remove(on);
                    return;
                };
                (step, finished)
            }
            _ => {
                self.horizontal_push.remove(on);
                return;
            }
        };
        let next = self.clear_push_step(on, before, next, &mut push);
        self.move_pushed_unit(on, next);
        if done {
            self.finish_horizontal_push(on, push, next);
        } else {
            self.horizontal_push.insert(on, push);
        }
    }

    fn finish_horizontal_push(&mut self, on: Entity, push: Push, at: Vec2) {
        self.horizontal_push.remove(on);
        if let Inflictor::Item(item) = push.inflictor {
            self.end_item_motion(on, push.source, item);
        }
        if !self.push.contains(on) {
            self.settle_displaced_landing(on, at, Some(push.clear));
        }
        if let PushPhase::Arc {
            landing: Some(landing),
            ..
        } = push.phase
            && landing.area_radius > 0
        {
            self.land_forced(on, push, landing);
        }
    }

    fn clear_push_step(&mut self, on: Entity, from: Vec2, aim: Vec2, push: &mut Push) -> Vec2 {
        let next = if push.kind == PushKind::Displace {
            self.clamp_forced_step_for(on, from, aim, push.crosses_fissure())
        } else {
            aim
        };
        if let PushPhase::Arc { tree_radius, .. } = push.phase
            && tree_radius > 0
        {
            self.fell_trees_along(from, next, tree_radius, push.source);
        }
        if self.landing_clear(on, next) {
            push.clear = next;
        }
        next
    }

    fn finish_arc(
        &mut self,
        on: Entity,
        push: Push,
        next: Vec2,
        landing: Option<Landing>,
        mk_leap: bool,
    ) {
        if mk_leap {
            self.push.remove(on);
            self.finish_mk_leap(on, next, false);
            self.forget_walk(on);
            return;
        }
        let to = self.finish_push_position(on, next);
        if push.is_marci_motion() {
            if let Some(landing) = landing {
                self.land_marci_motion(on, push, to, landing);
            }
            return;
        }
        self.forget_walk(on);
        if push.effect == Some(dotaoss_proto::EffectId::BUNNY_HOP)
            && let Err(at) = self.landing_hold.binary_search(&on)
        {
            self.landing_hold.insert(at, on);
        }
        if let Some(Landing {
            leap: Some(leap), ..
        }) = landing
        {
            self.land_leap(on, leap);
        } else if let Some(landing) = landing {
            if landing.area_radius == 0
                && let Err(at) = self.landing_hold.binary_search(&on)
            {
                self.landing_hold.insert(at, on);
            }
            debug_assert!(self.landing_hold.is_sorted());
            self.land_forced(on, push, landing);
        }
    }

    pub fn move_pushed_unit(&mut self, on: Entity, next: Vec2) {
        if let Some(at) = self.transform.get_mut(on) {
            at.step_to(next);
        }
        self.note_forced_step(on);
        self.forget_walk(on);
    }

    /// Records that a forced motion moved `unit` this tick, so that no body eases it apart from
    /// the bodies it came to before the tick is out: the motion, and not a shove after its last
    /// step, decides where it ends.
    pub fn note_forced_step(&mut self, unit: Entity) {
        if let Err(at) = self.forced_steps.binary_search(&unit) {
            self.forced_steps.insert(at, unit);
        }
    }

    /// Sets down a unit its push has carried to `aim`, then does what the push does where it ends.
    pub fn finish_push_position(&mut self, on: Entity, aim: Vec2) -> Vec2 {
        let push = self.push.get(on).copied();
        let landed = self.set_down_pushed_unit(on, aim);
        if let Some(Push {
            source,
            inflictor: Inflictor::Item(item),
            ..
        }) = push
        {
            self.end_item_motion(on, source, item);
        }
        landed
    }

    fn set_down_pushed_unit(&mut self, on: Entity, aim: Vec2) -> Vec2 {
        let push = self.push.remove(on);
        if let Some(horiz) = self.horizontal_push.remove(on) {
            self.move_pushed_unit(on, aim);
            self.push.insert(on, horiz);
            return aim;
        }
        let displace = push.is_some_and(|push| push.kind == PushKind::Displace);
        let skip_fissure = push.is_some_and(Push::crosses_fissure);
        let destroy_trees_radius = push.map_or(0, |push| match push.phase {
            PushPhase::Arc { tree_radius, .. } => tree_radius.max(push.landing_tree_radius),
            _ => push.landing_tree_radius,
        });
        let spec = RelocateSpec {
            respect_forced_move_immune: displace,
            destroy_trees_radius,
            clamp_to_walls: displace,
            skip_fissure,
            ends_motion: true,
            ..Default::default()
        };
        let source = push.map_or(on, |push| push.source);
        // Short of a wall, and so of the trees behind it.
        let aim = match self.pos(on) {
            Some(from) if displace => {
                self.clamp_forced_step_for(on, from, dotaoss_core::clamp_to_map(aim), skip_fissure)
            }
            _ => aim,
        };
        // A push ends among trees by felling those its unit's hull touches; only then is the unit
        // set clear of whatever else is there (Dota 7.42a build 7029: knockbacks and Force Staff).
        if !(displace && self.forced_move_immune(on)) && !self.pathing_flight(on) {
            self.fell_trees_under(aim, self.area_bound(on), source);
        }
        if let Some(landed) = self
            .relocate_with_tree_source(on, aim, spec, source)
            .landing()
            .or_else(|| {
                self.relocate_with_tree_source(on, push?.clear, spec, source)
                    .landing()
            })
        {
            return landed;
        }
        let at = self.pos(on).expect("pushed unit has a position");
        if !(displace && self.forced_move_immune(on)) {
            self.settle_displaced_landing(on, at, push.map(|p| p.clear));
        }
        self.pos(on).expect("pushed unit has a position")
    }

    /// Sends a caster leaping forward along its facing, as far as its spell reaches in the time the
    /// speed and acceleration give; it lands with the spell's slam and then leaps `leaps_left`
    /// times more.
    pub fn start_leap(
        &mut self,
        caster: Entity,
        ability: NeutralAbility,
        level: u8,
        leaps_left: u8,
    ) -> bool {
        let Spell::Cast {
            act:
                Act::Leap {
                    distance,
                    speed,
                    acceleration,
                    ..
                },
            ..
        } = *ability.spell()
        else {
            return false;
        };
        let (Some(from), Some(_)) = (self.transform.get(caster).copied(), self.team.get(caster))
        else {
            return false;
        };
        if self.push.contains(caster) {
            return false;
        }
        let aim =
            dotaoss_core::clamp_to_map(point_ahead(from.pos, from.facing, rules::units(distance)));
        let landing = Landing {
            damage: 0,
            health_growth: None,
            level,
            kind: DamageKind::Magical,
            stun: 0,
            origin: CastOrigin::Primary,
            leap: Some(Leaping {
                ability: ability.id(),
                level,
                leaps_left,
            }),
            area_radius: 0,
        };
        let mut push = self
            .push_from(
                caster,
                Inflictor::Ability(ability.id()),
                [from.pos, aim],
                Fixed::ZERO,
            )
            .in_arc(
                self.tick,
                ticks_of_ms(leap_ms(distance, speed, acceleration)),
                dotaoss_core::OGRE_SEAL_FLOP_FORCED_HEIGHT,
                0,
                Some(landing),
            );
        push.effect = Some(dotaoss_proto::EffectId::OGRE_SEAL_FLOP);
        self.start_forced_motion(caster, push)
    }

    /// Lands a leaping caster: every foe within the spell's radius takes its damage and slow, and
    /// the caster leaps on while it has leaps left.
    fn land_leap(&mut self, caster: Entity, leap: Leaping) {
        if leap.ability == dotaoss_proto::AbilityId::ENCHANT_TOTEM {
            self.land_enchant_totem(caster);
            return;
        }
        let Some(ability) = NeutralAbility::of(leap.ability) else {
            return;
        };
        let Spell::Cast {
            act:
                Act::Leap {
                    radius,
                    damage,
                    slow_ms,
                    ..
                },
            ..
        } = *ability.spell()
        else {
            return;
        };
        let Some(at) = self.pos(caster) else {
            return;
        };
        let cast = super::spell::Cast {
            caster,
            ability,
            level: leap.level,
        };
        let reach = self.ability_reach(
            caster,
            cast.ability.id(),
            self.devour_ability_radius(caster, cast.inflictor(), radius),
        );
        for foe in self.foes_within(caster, at, reach) {
            if !self.spell_reaches(ability.id(), foe) {
                continue;
            }
            self.wear(cast, foe, slow_ms, 0);
            self.push_hit(
                Some(caster),
                foe,
                damage,
                DamageKind::Magical,
                cast.inflictor(),
            );
        }
        if leap.leaps_left > 0 {
            self.start_leap(caster, ability, leap.level, leap.leaps_left - 1);
        }
    }

    fn land_forced(&mut self, on: Entity, push: Push, landing: Landing) {
        if let Some(at) = self.pos(on) {
            self.events.push(crate::game::Event::Fact {
                kind: dotaoss_proto::EventKind::Landed {
                    missile: None,
                    inflictor: push.inflictor,
                    caster: Some(wire_id(push.source)),
                    at,
                },
                visible_to: self.who_sees_spot(at, push.team),
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(push.source)),
            });
        }
        let hp = self.health.get(on).map_or(0, |h| h.hp.to_int());
        let pct = landing.health_growth.map_or(0, |g| {
            g.amount(0, landing.level, self.clock(), self.schedule())
        });
        let damage = (i64::from(landing.damage)
            + i64::from(hp) * i64::from(pct) / i64::from(rules::NOMINAL_BP))
        .clamp(0, i32::MAX.into()) as i32;
        let hit = Hit {
            effect: if landing.stun > 0 {
                HitEffect::Stun {
                    ticks: landing.stun,
                }
            } else {
                HitEffect::None
            },
            ..Hit::spell_damage(
                Some(push.source),
                dotaoss_core::Credit::from_inflictor(push.inflictor),
                on,
                damage,
                landing.kind,
            )
            .with_origin(landing.origin)
            .with_pierces_immunity(landing.kind == DamageKind::Pure || landing.area_radius > 0)
        };
        if landing.area_radius == 0 {
            self.hits.push_back(hit);
        } else if let Some(at) = self.pos(on) {
            self.on_land_aoe(at, push.team, landing.area_radius, hit);
        }
    }

    fn on_land_aoe(&mut self, at: Vec2, team: Team, radius: i32, hit: Hit) {
        let query = AreaQuery::enemies(team, at, rules::units(radius), Pierce::Bkb);
        for target in self
            .area_targets(query)
            .into_iter()
            .filter(|&unit| unit != hit.target)
        {
            self.hits.push_back(Hit { target, ..hit });
        }
    }

    /// Projects active hero dashes, leaps, and vertical knockups that run outside `self.push`.
    pub fn hero_forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        self.hero_dash_forced_view(entity)
            .or_else(|| self.hero_leap_forced_view(entity))
            .or_else(|| self.hero_flight_forced_view(entity))
            .or_else(|| self.knockup_forced_view(entity))
            .or_else(|| self.dawnbreaker_forced_view(entity))
    }

    fn dawnbreaker_forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        use dotaoss_proto::{AbilityId, ForcedPhase, ForcedView};
        if let Some(guardian) = self
            .dawnbreaker
            .guardians
            .iter()
            .find(|g| g.owner == entity && g.airborne && g.airtime_left > 0)
        {
            let total = i64::from(guardian.airtime_total.max(1));
            let elapsed = i64::from(
                guardian
                    .airtime_total
                    .saturating_sub(guardian.airtime_left)
                    .max(1),
            )
            .min(total);
            return Some(airborne_view(
                AbilityId::SOLAR_GUARDIAN,
                parabolic_height(dotaoss_core::SOLAR_GUARDIAN_FORCED_HEIGHT, elapsed, total),
            ));
        }
        if self
            .dawnbreaker
            .hammers
            .iter()
            .any(|h| h.owner == entity && h.phase == crate::game::HammerPhase::Converging)
        {
            return Some(ForcedView {
                phase: ForcedPhase::Pushed,
                height: Fixed::ZERO,
                inflictor: Some(Inflictor::Ability(AbilityId::CONVERGE)),
            });
        }
        None
    }

    fn hero_dash_forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        use dotaoss_proto::{AbilityId, ForcedPhase, ForcedView};
        if self
            .morphling
            .waveforms
            .iter()
            .any(|wave| wave.owner == entity && wave.steps_left > 0)
        {
            return Some(ForcedView {
                phase: ForcedPhase::Pushed,
                height: Fixed::ZERO,
                inflictor: Some(Inflictor::Ability(AbilityId::WAVEFORM)),
            });
        }
        if let Some(hop) = self
            .crystal_maiden
            .clone_hops
            .iter()
            .find(|h| h.unit == entity && h.step_done < h.total_ticks)
        {
            let (ability, peak) = if self.has_effect(entity, EffectId::ZEUS_HEAVENLY_JUMP) {
                (
                    AbilityId::HEAVENLY_JUMP,
                    dotaoss_core::HEAVENLY_JUMP_FORCED_HEIGHT,
                )
            } else {
                (AbilityId::CRYSTAL_CLONE, 0)
            };
            let span = i64::from(hop.total_ticks.max(1));
            let age = i64::from(hop.step_done.max(1)).min(span);
            let rem = (span - age).max(1);
            return Some(airborne_view(
                ability,
                parabolic_height_parts(peak, age, rem, span),
            ));
        }
        if self.magnataur.skewers.iter().any(|skewer| {
            skewer.distance_left > Fixed::ZERO
                && (skewer.owner == entity || skewer.passengers.contains(&entity))
        }) {
            return Some(ForcedView {
                phase: ForcedPhase::Pushed,
                height: Fixed::ZERO,
                inflictor: Some(Inflictor::Ability(AbilityId::SKEWER)),
            });
        }
        if let Some(toss) = self
            .magnataur
            .horn_tosses
            .iter()
            .find(|toss| toss.target == entity && toss.elapsed < toss.total_ticks)
            && self
                .working_modifiers(entity)
                .any(|held| held.effect_id() == EffectId::MAGNATAUR_HORN_TOSS)
        {
            return Some(airborne_view(
                AbilityId::HORN_TOSS,
                parabolic_height(
                    dotaoss_core::HORN_TOSS_FORCED_HEIGHT,
                    i64::from(toss.elapsed.max(1)),
                    i64::from(toss.total_ticks.max(1)),
                ),
            ));
        }
        self.toss_forced_view(entity)
    }

    fn toss_forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        use dotaoss_proto::AbilityId;
        if let Some(toss) = self
            .tiny
            .tosses
            .iter()
            .find(|toss| toss.grabbed == entity && !toss.cargo_dead && self.alive(entity))
            && self
                .working_modifiers(entity)
                .any(|held| held.effect_id() == EffectId::TINY_TOSS)
        {
            let dur = u32::from(toss.duration_ticks).max(1);
            let age = self.tick.saturating_sub(toss.started_tick).min(dur).max(1);
            return Some(airborne_view(
                AbilityId::TINY_TOSS,
                parabolic_height(
                    dotaoss_core::TINY_TOSS_FORCED_HEIGHT,
                    i64::from(age),
                    i64::from(dur),
                ),
            ));
        }
        None
    }

    fn hero_leap_forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        use dotaoss_proto::AbilityId;
        if let Some(leap) = self
            .mirana
            .leaps
            .iter()
            .find(|leap| leap.unit == entity && leap.distance_left > Fixed::ZERO)
        {
            let lvl = usize::from(
                self.carried_level(entity, AbilityId::LEAP)
                    .saturating_sub(1),
            );
            let base = rules::units(
                dotaoss_core::heroes::mirana::data::MIRANA_LEAP_V
                    .leap_distance
                    .at(lvl)
                    .int()
                    .max(1),
            );
            let total = i64::from(base.raw)
                .max(i64::from(leap.distance_left.raw))
                .max(1);
            let rem = i64::from(leap.distance_left.raw).min(total);
            let done = (total - rem).max(1);
            return Some(airborne_view(
                AbilityId::LEAP,
                parabolic_height_parts(
                    dotaoss_core::MIRANA_LEAP_FORCED_HEIGHT,
                    done,
                    rem.max(1),
                    total,
                ),
            ));
        }
        if let Some(leap) = self
            .techies
            .blast_offs
            .iter()
            .find(|leap| leap.caster == entity && leap.done_ticks < leap.total_ticks)
        {
            return Some(airborne_view(
                AbilityId::BLAST_OFF,
                parabolic_height(
                    dotaoss_core::BLAST_OFF_FORCED_HEIGHT,
                    i64::from(leap.done_ticks.max(1)),
                    i64::from(leap.total_ticks.max(1)),
                ),
            ));
        }
        if let Some(hop) = self
            .pangolier
            .hops
            .iter()
            .find(|hop| hop.caster == entity && hop.elapsed < hop.total)
        {
            let peak = if self.is_pangolier_rolling(entity) {
                dotaoss_core::SHIELD_CRASH_BALL_FORCED_HEIGHT
            } else {
                dotaoss_core::SHIELD_CRASH_FORCED_HEIGHT
            };
            return Some(airborne_view(
                AbilityId::SHIELD_CRASH,
                parabolic_height(
                    peak,
                    i64::from(hop.elapsed.max(1)),
                    i64::from(hop.total.max(1)),
                ),
            ));
        }
        None
    }

    /// Whether `entity` is currently airborne from a vertical knockup modifier (Earth Spike,
    /// Ravage, Torrent, Impale, or Walrus Punch).
    pub fn is_airborne_knocked_up(&self, entity: Entity) -> bool {
        self.working_modifiers(entity).any(|held| {
            self.timed_knockup_view(held).is_some() || self.vertical_knockup_view(held).is_some()
        })
    }

    fn hero_flight_forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        use dotaoss_proto::AbilityId;
        if let Some(dive) = self.viper.dives.iter().find(|dive| dive.owner == entity)
            && let Some(cur) = self.pos(entity)
            && cur != dive.target
        {
            let total = dotaoss_core::isqrt64((dive.target - dive.origin).length_squared()).max(1);
            let rem = dotaoss_core::isqrt64((dive.target - cur).length_squared()).min(total);
            let max_raw =
                i128::from(dotaoss_core::NOSE_DIVE_FORCED_HEIGHT) * i128::from(Fixed::ONE.raw);
            let raw = (max_raw * i128::from(rem) / i128::from(total))
                .clamp(i128::from(Fixed::ONE.raw), max_raw) as i32;
            return Some(airborne_view(AbilityId::NOSE_DIVE, Fixed { raw }));
        }
        if let Some(hop) = self
            .snapfire
            .hops
            .iter()
            .find(|hop| hop.jumper == entity && hop.elapsed_ticks < hop.total_ticks)
        {
            return Some(airborne_view(
                AbilityId::FIRESNAP_COOKIE,
                parabolic_height(
                    dotaoss_core::FIRESNAP_COOKIE_FORCED_HEIGHT,
                    i64::from(hop.elapsed_ticks.max(1)),
                    i64::from(hop.total_ticks.max(1)),
                ),
            ));
        }
        if let Some(glob) = self
            .snapfire
            .globs
            .iter()
            .find(|glob| glob.passenger == Some(entity) && glob.ticks_left > 0)
        {
            let total = glob.ticks_total.max(glob.ticks_left).max(1);
            let elapsed = total.saturating_sub(glob.ticks_left).max(1);
            return Some(airborne_view(
                AbilityId::SPIT_CREEP,
                parabolic_height(
                    dotaoss_core::SPIT_CREEP_FORCED_HEIGHT,
                    i64::from(elapsed),
                    i64::from(total),
                ),
            ));
        }
        None
    }

    fn knockup_forced_view(&self, entity: Entity) -> Option<dotaoss_proto::ForcedView> {
        for held in self.working_modifiers(entity) {
            if let Some(view) = self
                .timed_knockup_view(held)
                .or_else(|| self.vertical_knockup_view(held))
                .or_else(|| self.display_knockup_view(entity, held))
            {
                return Some(view);
            }
        }
        None
    }

    fn timed_knockup_view(
        &self,
        held: &crate::game::Modifier,
    ) -> Option<dotaoss_proto::ForcedView> {
        use dotaoss_proto::AbilityId;
        let (ability, air_ticks, peak, land_at) = match held.kind {
            dotaoss_core::ModifierKind::EarthSpikeStun { land_at, .. } => (
                AbilityId::EARTH_SPIKE,
                rules::EARTH_SPIKE_AIR_TIME_TICKS,
                dotaoss_core::IMPALE_FORCED_HEIGHT,
                land_at,
            ),
            dotaoss_core::ModifierKind::RavageStun { land_at, .. } => (
                AbilityId::RAVAGE,
                rules::RAVAGE_AIR_TIME_TICKS,
                dotaoss_core::RAVAGE_FORCED_HEIGHT,
                land_at,
            ),
            _ => return None,
        };
        if self.tick >= land_at {
            return None;
        }
        let total = i64::from(air_ticks.max(1));
        let rem = i64::from(land_at - self.tick).min(total);
        let elapsed = (total - rem).max(1);
        Some(airborne_view(
            ability,
            parabolic_height(peak, elapsed, total),
        ))
    }

    fn vertical_knockup_view(
        &self,
        held: &crate::game::Modifier,
    ) -> Option<dotaoss_proto::ForcedView> {
        use dotaoss_proto::AbilityId;
        let total = held.ticks_total.unwrap_or(0);
        let left = held.ticks_left.unwrap_or(0).min(total);
        if total == 0 || left == 0 {
            return None;
        }
        let elapsed = total.saturating_sub(left);
        let (ability, peak, span) = match held.effect_id() {
            EffectId::TORRENT_STUN => (
                AbilityId::TORRENT,
                dotaoss_core::TORRENT_FORCED_HEIGHT,
                total,
            ),
            EffectId::NYX_IMPALE => (
                AbilityId::NYX_IMPALE,
                dotaoss_core::IMPALE_FORCED_HEIGHT,
                rules::EARTH_SPIKE_AIR_TIME_TICKS.max(1),
            ),
            EffectId::TUSK_WALRUS_PUNCH_AIR => (
                AbilityId::WALRUS_PUNCH,
                dotaoss_core::WALRUS_PUNCH_FORCED_HEIGHT,
                total,
            ),
            _ => return None,
        };
        (elapsed < span).then(|| {
            airborne_view(
                ability,
                parabolic_height(peak, i64::from(elapsed.max(1)), i64::from(span)),
            )
        })
    }

    fn display_knockup_view(
        &self,
        entity: Entity,
        held: &crate::game::Modifier,
    ) -> Option<dotaoss_proto::ForcedView> {
        use dotaoss_proto::AbilityId;
        let total = held.ticks_total.unwrap_or(0);
        let left = held.ticks_left.unwrap_or(0).min(total);
        if total == 0 || left == 0 {
            return None;
        }
        let elapsed = total.saturating_sub(left);
        match held.effect_id() {
            EffectId::TELEKINESIS if self.rubick.lifts.iter().any(|lift| lift.target == entity) => {
                Some(airborne_view(
                    AbilityId::TELEKINESIS,
                    Fixed::from_int(dotaoss_core::TELEKINESIS_FORCED_HEIGHT),
                ))
            }
            EffectId::BURROWSTRIKE_STUN => {
                let span = ticks_of_ms(
                    dotaoss_core::heroes::sand_king::data::SANDKING_BURROWSTRIKE_V
                        .burrow_anim_time
                        .first()
                        .0,
                )
                .max(1);
                (elapsed < span).then(|| {
                    airborne_view(
                        AbilityId::BURROWSTRIKE,
                        parabolic_height(
                            dotaoss_core::BURROWSTRIKE_FORCED_HEIGHT,
                            i64::from(elapsed.max(1)),
                            i64::from(span),
                        ),
                    )
                })
            }
            _ => None,
        }
    }
}

fn airborne_view(ability: dotaoss_proto::AbilityId, height: Fixed) -> dotaoss_proto::ForcedView {
    dotaoss_proto::ForcedView {
        phase: dotaoss_proto::ForcedPhase::Airborne,
        height,
        inflictor: Some(Inflictor::Ability(ability)),
    }
}

fn parabolic_height(peak_units: i32, elapsed: i64, total: i64) -> Fixed {
    let age = elapsed.clamp(0, total);
    parabolic_height_parts(peak_units, age, total - age, total)
}

fn parabolic_height_parts(peak_units: i32, age: i64, rem: i64, total: i64) -> Fixed {
    if peak_units <= 0 || total <= 0 {
        return Fixed::ZERO;
    }
    let span = i128::from(total);
    let max_raw = i128::from(peak_units) * i128::from(Fixed::ONE.raw);
    let raw = (4 * max_raw * i128::from(age.max(0)) * i128::from(rem.max(0)) / (span * span))
        .clamp(0, max_raw) as i32;
    Fixed { raw }
}

fn clamp_step(from: Vec2, to: Vec2, clear: impl Fn(Vec2) -> bool) -> Vec2 {
    if clear(to) {
        return to;
    }
    let (mut low, mut high) = (0, Fixed::ONE.raw);
    let interpolate = |raw| Vec2 {
        x: from.x + (to.x - from.x) * Fixed { raw },
        y: from.y + (to.y - from.y) * Fixed { raw },
    };
    for _ in 0..Fixed::FRAC_BITS {
        let middle = (low + high) / 2;
        if clear(interpolate(middle)) {
            low = middle;
        } else {
            high = middle;
        }
    }
    interpolate(low)
}

/// How long a leap of `distance` takes, in milliseconds, starting at `speed` and speeding up by
/// `acceleration` each second: the time `t` with `distance = speed * t + acceleration * t^2 / 2`.
fn leap_ms(distance: i32, speed: i32, acceleration: i32) -> i32 {
    assert!(distance > 0 && speed > 0 && acceleration > 0);
    let (distance, speed, acceleration) = (
        i64::from(distance),
        i64::from(speed),
        i64::from(acceleration),
    );
    // sqrt(speed^2 + 2 * acceleration * distance), in thousandths.
    let root = (speed * speed + 2 * acceleration * distance)
        .saturating_mul(1_000_000)
        .isqrt();
    ((root - speed * 1000) / acceleration) as i32
}

impl World {
    fn advance_along_phase(&mut self, on: Entity, at: Vec2, push: Push) -> Option<(Vec2, bool)> {
        let along = push.to_forced_motion().plane?;
        if let PushPhase::Chase { target } = push.phase
            && (!self.alive(target) || self.pos(target).is_none())
        {
            return Some((at, true));
        }
        let next = self.step_along(on, at, along);
        if let PushPhase::Steered { desired, turn_rate } = push.phase {
            let current = self.facing_of(on);
            let goal = desired
                .or_else(|| self.steered_order_heading(on, at))
                .unwrap_or(current);
            if let Some(tr) = self.transform.get_mut(on) {
                tr.facing = dotaoss_core::turn_towards(current, goal, turn_rate.brads);
            }
        }
        let done = if let PushPhase::Chase { target } = push.phase {
            let arrived = self.pos(target).is_none_or(|goal| next == goal);
            if push.lasts == 0 {
                arrived
            } else {
                arrived || along.finished(dotaoss_proto::Tick::new(self.tick))
            }
        } else {
            along.finished(dotaoss_proto::Tick::new(self.tick))
        };
        Some((next, done))
    }

    /// Advances stored [`PushPhase::Chase`], [`PushPhase::Steered`], or [`PushPhase::Orbit`]
    /// pushes via [`Self::step_along`], honoring their stored `began`/`lasts` clock.
    pub fn tick_along_push(&mut self, on: Entity, at: Vec2, mut push: Push) {
        let Some((next, done)) = self.advance_along_phase(on, at, push) else {
            self.push.remove(on);
            return;
        };
        let next = if push.kind == PushKind::Displace {
            self.clamp_forced_step(on, at, next)
        } else {
            next
        };
        if self.landing_clear(on, next) {
            push.clear = next;
        }
        self.push.insert(on, push);
        if done {
            self.finish_push_position(on, next);
        } else {
            self.move_pushed_unit(on, next);
        }
    }
}

#[cfg(test)]
mod motion_seam_tests {
    use dotaoss_core::{Along, Path};
    use dotaoss_proto::{
        AbilityId, Angle, Fixed, HeroId, Inflictor, SlotId, Team, Tick, Ticks, Vec2,
    };

    use crate::game::{PushKind, UnitOrder, World, wire_id};

    fn test_world() -> World {
        World::new(&crate::game::systems::kit_calls::STUB_KITS)
    }

    #[test]
    fn forced_motion_of_combines_vertical_and_horizontal_axes_concurrently_with_stored_clocks() {
        let mut world = test_world();
        world.tick = 42;
        let hero = world.spawn_hero(
            Team::Radiant,
            Vec2::from_ints(1000, 1000),
            SlotId::of::<0>(),
            HeroId::SLARK,
        );
        world.health.insert(
            hero,
            crate::game::Health {
                hp: Fixed::from_int(1000),
            },
        );
        let vert = world
            .push_from(
                hero,
                Inflictor::Ability(AbilityId::POUNCE),
                [Vec2::from_ints(1000, 1000), Vec2::from_ints(1000, 1000)],
                Fixed::ZERO,
            )
            .in_arc(world.tick, 18, 164, 0, None);
        assert!(world.start_forced_motion(hero, vert));
        let mut horiz = world
            .push_from(
                hero,
                Inflictor::Ability(AbilityId::VACUUM),
                [Vec2::from_ints(1000, 1000), Vec2::from_ints(1000, 1300)],
                Fixed::from_int(600),
            )
            .with_clock(42, 15);
        horiz.kind = PushKind::Displace;
        assert!(world.start_forced_motion(hero, horiz));

        // Advancing world.tick must NOT reset stored began/lasts clocks on ForcedMotion!
        world.tick = 51;
        let motion = world.forced_motion_of(hero);
        assert!(motion.has_plane() && motion.has_height());
        let plane = motion.plane.expect("plane");
        assert_eq!(plane.began, Tick::new(42));
        assert_eq!(plane.lasts, Ticks::new(15));
        assert_eq!(plane.elapsed(Tick::new(world.tick)), 9);
        assert_eq!(
            plane.path,
            Path::Line {
                aim: Vec2::from_ints(1000, 1300)
            }
        );

        let height = motion.height.expect("height");
        assert_eq!(height.speed, Fixed::ZERO);
        assert_eq!(height.began, Tick::new(42));
        assert_eq!(height.lasts, Ticks::new(18));
        assert_eq!(
            height.path,
            Path::Arc {
                from: Vec2::from_ints(1000, 1000),
                aim: Vec2::from_ints(1000, 1000),
            }
        );
        // Real 3D Pounce Arc with speed == 0 moves along its arc through step_along and is NOT
        // orthogonal to a horizontal displacement controller.
        let pounce = world
            .push_from(
                hero,
                Inflictor::Ability(AbilityId::POUNCE),
                [Vec2::from_ints(1000, 1000), Vec2::from_ints(1400, 1000)],
                Fixed::ZERO,
            )
            .in_arc(42, 18, 164, 0, None);
        assert!(!pounce.is_orthogonal_to(horiz));
        let pounce_arc = pounce.to_forced_motion().height.expect("pounce arc");
        let stepped = world.step_along(hero, Vec2::from_ints(1000, 1000), pounce_arc);
        assert!(
            stepped.x > Fixed::from_int(1020),
            "Arc step_along must move a real speed=0 Pounce push, got {stepped:?}"
        );
    }

    #[test]
    fn step_along_supports_all_seven_paths_honoring_turn_rate_and_orbit_and_stored_phases() {
        let mut world = test_world();
        let hero = world.spawn_hero(
            Team::Radiant,
            Vec2::from_ints(0, 0),
            SlotId::of::<0>(),
            HeroId::AXE,
        );
        let anchor = world.spawn_hero(
            Team::Dire,
            Vec2::from_ints(300, 0),
            SlotId::of::<5>(),
            HeroId::LICH,
        );
        let now = Tick::new(world.tick);

        // 1. Line (speed-based and timed)
        let line = Along::new(
            Path::Line {
                aim: Vec2::from_ints(300, 0),
            },
            now,
            Ticks::ZERO,
            Fixed::from_int(600),
        );
        assert_eq!(
            world.step_along(hero, Vec2::from_ints(0, 0), line),
            Vec2::from_ints(20, 0)
        );
        let timed_line = Along::new(
            Path::Line {
                aim: Vec2::from_ints(300, 0),
            },
            now,
            Ticks::new(10),
            Fixed::ZERO,
        );
        assert_eq!(
            world.step_along(hero, Vec2::from_ints(0, 0), timed_line),
            Vec2::from_ints(30, 0)
        );

        // 2. Arc driven directly through step_along (speed == 0, clock-driven)
        let arc = Along::new(
            Path::Arc {
                from: Vec2::from_ints(0, 0),
                aim: Vec2::from_ints(300, 0),
            },
            now,
            Ticks::new(10),
            Fixed::ZERO,
        );
        world.tick = 5;
        assert_eq!(
            world.step_along(hero, Vec2::from_ints(120, 0), arc),
            Vec2::from_ints(150, 0)
        );

        // 3. Follow
        let follow = Along::new(
            Path::Follow {
                anchor: wire_id(anchor),
                gap: Fixed::from_int(100),
            },
            now,
            Ticks::ZERO,
            Fixed::from_int(900),
        );
        assert_eq!(
            world.step_along(hero, Vec2::from_ints(0, 0), follow),
            Vec2::from_ints(30, 0)
        );

        // 4. Chase
        let chase = Along::new(
            Path::Chase {
                target: wire_id(anchor),
            },
            now,
            Ticks::ZERO,
            Fixed::from_int(300),
        );
        assert_eq!(
            world.step_along(hero, Vec2::from_ints(0, 0), chase),
            Vec2::from_ints(10, 0)
        );

        // 5. Carried
        let carried = Along::new(
            Path::Carried {
                by: wire_id(anchor),
                offset: Vec2::from_ints(-150, 0),
            },
            now,
            Ticks::ZERO,
            Fixed::ZERO,
        );
        assert_eq!(
            world.step_along(hero, Vec2::from_ints(0, 0), carried),
            Vec2::from_ints(150, 0)
        );

        // 6. Steered honors non-zero turn_rate (both explicit desired angle and active order)
        if let Some(tr) = world.transform.get_mut(hero) {
            tr.facing = Angle { brads: 0 };
        }
        let steered_straight = Along::new(
            Path::Steered {
                desired: Some(Angle { brads: 16_384 }),
                turn_rate: Angle { brads: 0 },
            },
            now,
            Ticks::ZERO,
            Fixed::from_int(300),
        );
        let steered_turned = Along::new(
            Path::Steered {
                desired: Some(Angle { brads: 16_384 }),
                turn_rate: Angle { brads: 8_192 },
            },
            now,
            Ticks::ZERO,
            Fixed::from_int(300),
        );
        let p_straight = world.step_along(hero, Vec2::from_ints(0, 0), steered_straight);
        let p_turned = world.step_along(hero, Vec2::from_ints(0, 0), steered_turned);
        assert_ne!(
            p_straight, p_turned,
            "Steered must honor non-zero turn_rate"
        );
        assert_eq!(p_straight.y, Fixed::ZERO);
        assert!(p_turned.y > Fixed::from_int(5));

        world.set_order(
            hero,
            UnitOrder::Move {
                pos: Vec2::from_ints(0, 500),
            },
        );
        let steered_order = Along::new(
            Path::Steered {
                desired: None,
                turn_rate: Angle { brads: 16_384 },
            },
            now,
            Ticks::ZERO,
            Fixed::from_int(300),
        );
        let p_order = world.step_along(hero, Vec2::from_ints(0, 0), steered_order);
        assert!(p_order.y > Fixed::from_int(8));

        // 7. Orbit (elliptical Phoenix dive & circular orbit) directly via step_along
        world.tick = 30;
        let dive = Along::new(
            Path::Orbit {
                origin: Vec2::from_ints(0, 0),
                axis: Vec2::from_ints(1000, 0),
                perp: Vec2::from_ints(0, 500),
            },
            Tick::new(0),
            Ticks::new(60),
            Fixed::ZERO,
        );
        assert_eq!(
            world.step_along(hero, Vec2::from_ints(0, 0), dive),
            Vec2::from_ints(1000, 0)
        );
        world.tick = 10;
        let circle = Along::new(
            Path::circular_orbit(Vec2::from_ints(1000, 1000), Vec2::from_ints(1100, 1000)),
            Tick::new(0),
            Ticks::new(40),
            Fixed::ZERO,
        );
        assert_eq!(
            world.step_along(hero, Vec2::from_ints(1100, 1000), circle),
            Vec2::from_ints(1000, 1100)
        );

        // Stored Chase / Steered / Orbit phases round-trip through Push & forced_motion_of
        let chase_push = world
            .push_from(
                anchor,
                Inflictor::Ability(AbilityId::SINISTER_GAZE),
                [Vec2::from_ints(0, 0), Vec2::from_ints(300, 0)],
                Fixed::from_int(300),
            )
            .chasing(anchor, 10, 30);
        assert!(matches!(
            chase_push.to_forced_motion().plane,
            Some(Along {
                path: Path::Chase { .. },
                began,
                lasts,
                ..
            }) if began == Tick::new(10) && lasts == Ticks::new(30)
        ));
        let steered_push = world
            .push_from(
                hero,
                Inflictor::Ability(AbilityId::JETPACK),
                [Vec2::from_ints(0, 0), Vec2::from_ints(0, 0)],
                Fixed::from_int(300),
            )
            .steered(Some(Angle { brads: 8_192 }), Angle { brads: 4_096 }, 12, 60);
        assert!(matches!(
            steered_push.to_forced_motion().plane,
            Some(Along {
                path: Path::Steered { desired: Some(_), turn_rate },
                began,
                lasts,
                ..
            }) if turn_rate == Angle { brads: 4_096 } && began == Tick::new(12) && lasts == Ticks::new(60)
        ));
        let orbit_push = world
            .push_from(
                hero,
                Inflictor::Ability(AbilityId::ICARUS_DIVE),
                [Vec2::from_ints(0, 0), Vec2::from_ints(1000, 0)],
                Fixed::ZERO,
            )
            .orbiting(
                Vec2::from_ints(0, 0),
                Vec2::from_ints(1000, 0),
                Vec2::from_ints(0, 500),
                20,
                60,
            );
        assert!(matches!(
            orbit_push.to_forced_motion().plane,
            Some(Along {
                path: Path::Orbit { .. },
                began,
                lasts,
                ..
            }) if began == Tick::new(20) && lasts == Ticks::new(60)
        ));

        // Orthogonal Chase runs concurrently in horizontal_push alongside a purely vertical arc
        let vertical_leap = world
            .push_from(
                hero,
                Inflictor::Ability(AbilityId::POUNCE),
                [Vec2::from_ints(0, 0), Vec2::from_ints(0, 0)],
                Fixed::ZERO,
            )
            .in_arc(0, 20, 164, 0, None);
        let concurrent_chase = world
            .push_from(
                anchor,
                Inflictor::Ability(AbilityId::SINISTER_GAZE),
                [Vec2::from_ints(0, 0), Vec2::from_ints(300, 0)],
                Fixed::from_int(300),
            )
            .chasing(anchor, 0, 0);
        assert!(concurrent_chase.is_horizontal_only());
        assert!(vertical_leap.is_orthogonal_to(concurrent_chase));
        world.tick = 1;
        world.health.get_mut(hero).unwrap().hp = Fixed::from_int(600);
        world.health.get_mut(anchor).unwrap().hp = Fixed::from_int(600);
        world.transform.get_mut(hero).unwrap().pos = Vec2::from_ints(0, 0);
        world.transform.get_mut(anchor).unwrap().pos = Vec2::from_ints(20, 0);
        world.push.insert(hero, vertical_leap);
        assert!(world.start_forced_motion(hero, concurrent_chase));
        assert!(
            world.push.contains(hero) && world.horizontal_push.contains(hero),
            "Chase must join vertical leap in horizontal_push rather than cancelling it"
        );
        world.tick_horizontal_push(hero);
        assert!(
            world.pos(hero).unwrap().x > Fixed::ZERO,
            "horizontal_push must advance Chase"
        );
        // Untimed Chase finishes on arrival
        world.tick_horizontal_push(hero);
        assert!(
            !world.horizontal_push.contains(hero),
            "untimed Chase must end once it arrives at target"
        );
        // Untimed Chase finishes immediately when target dies
        let mut dead_chase = concurrent_chase;
        dead_chase.lasts = 0;
        world.transform.get_mut(hero).unwrap().pos = Vec2::from_ints(0, 0);
        world.transform.get_mut(anchor).unwrap().pos = Vec2::from_ints(500, 0);
        world.health.get_mut(anchor).unwrap().hp = Fixed::ZERO;
        world.horizontal_push.insert(hero, dead_chase);
        world.tick_horizontal_push(hero);
        assert!(
            !world.horizontal_push.contains(hero),
            "untimed Chase must end when target dies"
        );
    }
}
