//! Shared homing spell projectile system (`TrackingProjectile`).

use dotaoss_core::{facing_towards, isqrt64, move_towards, per_tick, rules};
use dotaoss_proto::{
    AbilityId, Angle, EventKind, Fixed, FlightEnd, Inflictor, SceneAudience, Team, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    Event, EventVisibility, PointSpell, TrackingPayload, TrackingProjectile, World, wire_id,
};

impl World {
    pub fn launch_linear_flight(
        &mut self,
        owner: Entity,
        ability: AbilityId,
        from: Vec2,
        facing: Angle,
        team: Team,
        speed: Fixed,
    ) -> Entity {
        let missile = self.spawn_placed(from, facing, team);
        self.linear_flight
            .insert(missile, crate::game::LinearFlight { owner, ability });
        self.tell_flight_launch(
            missile,
            owner,
            None,
            Some(Inflictor::Ability(ability)),
            speed,
        );
        missile
    }

    pub fn move_linear_flight(&mut self, missile: Entity, at: Vec2) {
        if let Some(transform) = self.transform.get_mut(missile) {
            transform.step_to(at);
        }
    }

    pub fn finish_linear_flight(
        &mut self,
        missile: Entity,
        at: Vec2,
        target: Option<Entity>,
        reason: FlightEnd,
    ) {
        if self.linear_flight.remove(missile).is_some() {
            self.tell_flight_end(missile, at, target, reason);
            self.discard(missile);
        }
    }

    pub fn tell_flight_launch(
        &mut self,
        missile: Entity,
        owner: Entity,
        target: Option<Entity>,
        inflictor: Option<Inflictor>,
        speed: Fixed,
    ) {
        let (Some(at), Some(&team)) =
            (self.transform.get(missile).copied(), self.team.get(missile))
        else {
            return;
        };
        let visible_to = self.flight_visible_to(missile, at.pos, team);
        let source_told_to = self.scene_actor_audience(owner);
        let audience = self.flight_audience(visible_to, source_told_to, target);
        self.events.push(Event::Fact {
            kind: EventKind::ProjectileLaunched {
                missile: wire_id(missile),
                team,
                source: Some(Box::new(wire_id(owner))),
                target: target.map(|unit| Box::new(wire_id(unit))),
                inflictor,
                from: at.pos,
                facing: at.facing,
                speed,
                audience: Some(audience),
            },
            visible_to,
            gold_hidden_from: None,
            source_told_to,
        });
    }

    pub fn tell_flight_end(
        &mut self,
        missile: Entity,
        at: Vec2,
        target: Option<Entity>,
        reason: FlightEnd,
    ) {
        let Some(&team) = self.team.get(missile) else {
            return;
        };
        let visible_to = self.flight_visible_to(missile, at, team);
        self.tell_resolved_flight(missile, team, at, target, reason, visible_to);
    }

    pub fn tell_resolved_attack_flight(
        &mut self,
        missile: Entity,
        team: Team,
        at: Vec2,
        target: Option<Entity>,
        reason: FlightEnd,
    ) {
        let visible_to = self.who_sees_spot(at, team);
        self.tell_resolved_flight(missile, team, at, target, reason, visible_to);
    }

    fn tell_resolved_flight(
        &mut self,
        missile: Entity,
        team: Team,
        at: Vec2,
        target: Option<Entity>,
        reason: FlightEnd,
        visible_to: EventVisibility,
    ) {
        let audience = self.flight_audience(visible_to, EventVisibility::Everyone, target);
        self.events.push(Event::Fact {
            kind: EventKind::ProjectileEnded {
                missile: wire_id(missile),
                team,
                at,
                target: target.map(wire_id),
                reason,
                audience: Some(audience),
            },
            visible_to,
            gold_hidden_from: None,
            source_told_to: EventVisibility::Everyone,
        });
    }

    fn flight_visible_to(&self, missile: Entity, at: Vec2, side: Team) -> EventVisibility {
        let spatial = self.who_sees_spot(at, side);
        let told = |viewer| {
            spatial.tells(viewer)
                && self.tracking.get(missile).is_none_or(|shot| {
                    !shot.payload.hides_fogged_target() || self.carried(Some(viewer), shot.target)
                })
        };
        EventVisibility::of(told(Team::Radiant), told(Team::Dire))
    }

    fn flight_audience(
        &self,
        visible_to: EventVisibility,
        source_told_to: EventVisibility,
        target: Option<Entity>,
    ) -> SceneAudience {
        SceneAudience {
            event: visible_to.seen_by(),
            point: visible_to.seen_by(),
            source: source_told_to.seen_by(),
            target: target
                .map_or(EventVisibility::Nobody, |unit| {
                    self.scene_actor_audience(unit)
                })
                .seen_by(),
            level: EventVisibility::Nobody.seen_by(),
        }
    }

    /// Spawns a homing [`TrackingProjectile`] at `from` belonging to `side`.
    pub fn spawn_tracking_projectile(
        &mut self,
        from: Vec2,
        side: Team,
        proj: TrackingProjectile,
    ) -> Entity {
        let missile = self.register_tracking_projectile(from, side, proj);
        self.fly_launch_step(missile, proj);
        missile
    }

    /// Spawns a bounced homing [`TrackingProjectile`] at `from`, advancing it only by the
    /// carried sub-tick remainder `carry_parts` (out of `TICK_PARTS`) rather than a full step.
    pub fn spawn_bounced_tracking_projectile(
        &mut self,
        from: Vec2,
        side: Team,
        proj: TrackingProjectile,
        carry_parts: u32,
    ) -> Entity {
        let missile = self.register_tracking_projectile(from, side, proj);
        if carry_parts > 0
            && let Some(transform) = self.transform.get_mut(missile)
        {
            let full = per_tick(rules::units(proj.speed));
            let parts = crate::game::systems::windrunner::TICK_PARTS as i64;
            let partial = Fixed {
                raw: ((i64::from(full.raw) * i64::from(carry_parts)) / parts) as i32,
            };
            if partial > Fixed::ZERO {
                transform.step_to(move_towards(transform.pos, proj.last_pos, partial));
            }
        }
        missile
    }

    fn register_tracking_projectile(
        &mut self,
        from: Vec2,
        side: Team,
        proj: TrackingProjectile,
    ) -> Entity {
        if let Some((cap, _)) = proj.payload.flight_capacity() {
            self.reserve_tracking_slot(proj.payload.inflictor(), cap);
        }
        let missile = self.spawn_placed(from, facing_towards(from, proj.last_pos), side);
        let origin = self.running_cast_origin(Some(proj.owner));
        if origin != crate::game::CastOrigin::Primary {
            self.tracking_cast_origin.insert(missile, origin);
        }
        if matches!(
            proj.payload,
            TrackingPayload::SpellHit {
                ability: dotaoss_proto::AbilityId::ENSNARE,
                ..
            }
        ) {
            self.naga_siren.nets.push((proj.owner, missile));
        }
        self.tracking.insert(missile, proj);
        self.carry_running_cast(missile);
        missile
    }

    /// A homing missile flies from the tick it is launched in. One launched before the walk still
    /// has this tick's flight ahead of it; one launched since makes its first step here. Point
    /// linear projectiles (`TrackingPayload::Point`) and neutral spell missiles
    /// (`TrackingPayload::Neutral`) take their first step on the following tick, matching
    /// [`GroundWave`].
    fn fly_launch_step(&mut self, missile: Entity, proj: TrackingProjectile) {
        if matches!(
            proj.payload,
            TrackingPayload::Point { .. } | TrackingPayload::Neutral { .. }
        ) {
            return;
        }
        if self.bodies.walked_at == Some(self.tick)
            && let Some(transform) = self.transform.get_mut(missile)
        {
            let step = per_tick(rules::units(proj.speed));
            transform.step_to(move_towards(transform.pos, proj.last_pos, step));
        }
    }

    /// Whether a missile at `at` strikes: on the edge of a standing unit it flies at, and on the
    /// very spot of anything else.
    fn missile_arrival_edge(&self, proj: &TrackingProjectile) -> Fixed {
        if proj.payload.targets_unit() && self.alive(proj.target) {
            self.area_bound(proj.target)
        } else {
            Fixed::ZERO
        }
    }

    fn missile_arrives(&self, proj: &TrackingProjectile, at: Vec2) -> bool {
        at.within(proj.last_pos, self.missile_arrival_edge(proj))
    }

    fn reserve_tracking_slot(&mut self, cause: Inflictor, cap: usize) {
        let flights = self.tracking.iter().filter_map(|(id, missile)| {
            (missile.payload.inflictor() == cause)
                .then(|| {
                    missile
                        .payload
                        .flight_capacity()
                        .map(|(_, launched)| (launched, id))
                })
                .flatten()
        });
        let (count, oldest) = flights.fold((0, None), |(count, oldest), flight| {
            (
                count + 1,
                Some(oldest.map_or(flight, |held| flight.min(held))),
            )
        });
        if count >= cap
            && let Some((_, oldest)) = oldest
        {
            if let Some(at) = self.pos(oldest) {
                self.tell_flight_end(oldest, at, None, FlightEnd::Expired);
            }
            self.discard(oldest);
        }
    }

    pub fn spawn_point_tracking(
        &mut self,
        owner: Entity,
        side: Team,
        (from, to): (Vec2, Vec2),
        speed: i32,
        spell: PointSpell,
    ) {
        self.spawn_tracking_projectile(
            from,
            side,
            TrackingProjectile {
                owner,
                target: owner,
                last_pos: to,
                speed,
                disjointable: false,
                payload: TrackingPayload::Point {
                    spell,
                    launched_at: self.tick,
                },
            },
        );
    }

    pub fn spawn_unit_tracking(
        &mut self,
        owner: Entity,
        target: Entity,
        speed: i32,
        payload: TrackingPayload,
    ) -> bool {
        let (Some(from), Some(last_pos), Some(&side)) =
            (self.pos(owner), self.pos(target), self.team.get(owner))
        else {
            return false;
        };
        self.spawn_tracking_projectile(
            from,
            side,
            TrackingProjectile {
                owner,
                target,
                last_pos,
                speed,
                disjointable: true,
                payload,
            },
        );
        true
    }

    /// Emits `EventKind::Landed` with fog/invis privacy: the caster's side (unless the missile
    /// hides fogged targets) and teams that can see `proj.target` receive the event, and
    /// `source_told_to` is gated by [`World::who_may_name`].
    pub fn emit_projectile_landed(&mut self, missile: Entity, proj: &TrackingProjectile, at: Vec2) {
        let party = if proj.payload.hides_fogged_target() {
            None
        } else {
            self.team.get(proj.owner).copied()
        };
        let visible_to = self.who_may_know(proj.target, party);
        if visible_to != EventVisibility::Nobody {
            self.events.push(Event::Fact {
                kind: EventKind::Landed {
                    inflictor: proj.payload.inflictor(),
                    caster: Some(wire_id(proj.owner)),
                    at,
                    missile: Some(wire_id(missile)),
                },
                visible_to,
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(proj.owner)),
            });
        }
    }

    pub fn emit_point_projectile_landed(
        &mut self,
        missile: Entity,
        inflictor: Inflictor,
        owner: Entity,
        at: Vec2,
        side: Team,
    ) {
        self.events.push(Event::Fact {
            kind: EventKind::Landed {
                inflictor,
                caster: Some(wire_id(owner)),
                at,
                missile: Some(wire_id(missile)),
            },
            visible_to: self.who_sees_spot(at, side),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(Some(owner)),
        });
    }

    pub fn emit_spot_landed(&mut self, inflictor: Inflictor, owner: Entity, at: Vec2) {
        let side = self
            .team
            .get(owner)
            .copied()
            .unwrap_or(dotaoss_proto::Team::Neutral);
        self.events.push(Event::Fact {
            kind: EventKind::Landed {
                inflictor,
                caster: Some(wire_id(owner)),
                at,
                missile: None,
            },
            visible_to: self.who_sees_spot(at, side),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(Some(owner)),
        });
    }

    /// Emits `EventKind::Landed` for a channeled AoE burst centered around `owner`: visible to
    /// the caster's side, any side seeing `owner` itself, or any side seeing the burst spot.
    pub fn emit_channel_spot_landed(&mut self, inflictor: Inflictor, owner: Entity, at: Vec2) {
        let side = self
            .team
            .get(owner)
            .copied()
            .unwrap_or(dotaoss_proto::Team::Neutral);
        let sees =
            |team| team == side || self.sees_now(team, owner) || self.can_see_point(team, at);
        self.events.push(Event::Fact {
            kind: EventKind::Landed {
                inflictor,
                caster: Some(wire_id(owner)),
                at,
                missile: None,
            },
            visible_to: EventVisibility::of(sees(Team::Radiant), sees(Team::Dire)),
            gold_hidden_from: None,
            source_told_to: self.who_may_name(Some(owner)),
        });
    }

    /// Phase entry point for advancing in-flight tracking spell projectiles.
    pub fn step_tracking_phase(&mut self) {
        self.disjoint_newly_hidden();
        self.tick_tracking_projectiles();
        self.tick_cast_instances();
    }

    /// Advances all in-flight [`TrackingProjectile`] entities by one tick.
    pub fn tick_tracking_projectiles(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(mut proj) = self.tracking.get(entity).copied() else {
                continue;
            };
            if proj.payload.targets_unit()
                && self.alive(proj.target)
                && let Some(pos) = self.pos(proj.target)
            {
                proj.last_pos = pos;
            }
            let step = per_tick(rules::units(proj.speed));
            let Some((before, next, facing)) = self.transform.get_mut(entity).map(|at| {
                let before = at.pos;
                let next = move_towards(at.pos, proj.last_pos, step);
                at.facing = facing_towards(at.pos, proj.last_pos);
                at.step_to(next);
                (before, next, at.facing)
            }) else {
                if let TrackingPayload::StormBolt {
                    carrying_sven: true,
                    ..
                } = proj.payload
                {
                    self.release_stormbolt_sven(proj.owner, proj.last_pos, None);
                }
                self.cleanup_tracking_missile(entity, proj);
                continue;
            };

            if let TrackingPayload::StormBolt {
                ref mut carrying_sven,
                ..
            } = proj.payload
                && *carrying_sven
            {
                if self.alive(proj.owner)
                    && self.is_stormbolt_hidden(proj.owner)
                    && self.has_scepter(proj.owner)
                {
                    if let Some(sven_t) = self.transform.get_mut(proj.owner) {
                        sven_t.step_to(next);
                        sven_t.facing = facing;
                    }
                } else {
                    if self.alive(proj.owner) && self.is_stormbolt_hidden(proj.owner) {
                        self.release_stormbolt_sven(proj.owner, next, None);
                    }
                    *carrying_sven = false;
                }
            }

            if matches!(proj.payload, TrackingPayload::ConcussiveGrenade { .. })
                && let Some(side) = self.team.get(entity).copied()
            {
                self.add_fow_viewer(side, next, rules::CONCUSSIVE_GRENADE_FOW_RADIUS, 1);
            }

            if self.missile_arrives(&proj, next) {
                let carry_parts = if matches!(
                    proj.payload,
                    TrackingPayload::SpellHit {
                        ability: AbilityId::CHAIN_FROST,
                        ..
                    }
                ) {
                    let parts = crate::game::systems::windrunner::TICK_PARTS;
                    let step_raw = u64::from(step.raw.max(1) as u32);
                    let edge_raw = u64::from(self.missile_arrival_edge(&proj).raw.max(0) as u32);
                    let dist_raw = isqrt64(before.distance_squared(proj.last_pos)).max(0) as u64;
                    let to_edge = dist_raw.saturating_sub(edge_raw);
                    let used = to_edge.min(step_raw).saturating_mul(parts) / step_raw;
                    parts.saturating_sub(used).min(parts - 1) as u32
                } else {
                    0
                };
                let target = proj
                    .payload
                    .targets_unit()
                    .then_some(proj.target)
                    .filter(|&unit| self.alive(unit));
                let reason = if !proj.payload.targets_unit() || target.is_some() {
                    FlightEnd::Impact
                } else {
                    FlightEnd::Expired
                };
                self.tell_flight_end(entity, next, target, reason);
                self.resolve_tracking_impact(entity, proj, carry_parts);
                self.cleanup_tracking_missile(entity, proj);
            } else {
                self.tracking.insert(entity, proj);
            }
        }
        self.recycle_entity_snapshot(entities);
        self.tick_chain_frost_lingers();
    }

    /// Disjoints all incoming disjointable projectiles targeting `unit`.
    pub fn disjoint_tracking_projectiles(&mut self, unit: Entity) {
        self.disjoint(unit);
    }

    /// Disjoints in-flight disjointable [`TrackingProjectile`]s targeting `unit`, returning the
    /// number of enemy spell projectiles dodged without invoking Puckish callbacks directly.
    /// When `undetected_only` is `true`, only projectiles whose source side cannot see `unit`
    /// are disjointed, and undetectable exemptions (such as Assassinate) remain in flight.
    pub fn disjoint_tracking_projectiles_for(
        &mut self,
        unit: Entity,
        undetected_only: bool,
    ) -> u32 {
        let my_team = self.team.get(unit).copied();
        let mut dodged_spells = 0u32;
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(proj) = self.tracking.get(entity).copied() else {
                continue;
            };
            if !proj.disjointable || proj.target != unit {
                continue;
            }
            if undetected_only {
                if matches!(proj.payload, TrackingPayload::Assassinate { .. }) {
                    continue;
                }
                let source_side = self
                    .team
                    .get(entity)
                    .copied()
                    .or_else(|| self.team.get(proj.owner).copied());
                if source_side.is_some_and(|side| self.target_visible_to_side(unit, side)) {
                    continue;
                }
            }
            if let Some(at) = self.pos(entity) {
                self.tell_flight_end(entity, at, Some(unit), FlightEnd::Disjointed);
            }
            if self.team.get(proj.owner).copied() != my_team {
                dodged_spells = dodged_spells.saturating_add(1);
            }
            if let TrackingPayload::StormBolt {
                carrying_sven: true,
                ..
            } = proj.payload
                && let Some(at) = self.pos(entity)
            {
                self.release_stormbolt_sven(proj.owner, at, None);
            }
            self.cleanup_tracking_missile(entity, proj);
        }
        self.recycle_entity_snapshot(entities);
        dodged_spells
    }

    fn cleanup_tracking_missile(&mut self, entity: Entity, proj: TrackingProjectile) {
        if let TrackingPayload::Assassinate { .. } = proj.payload {
            self.clear_assassinate_mark(proj.owner, proj.target);
        }
        if matches!(proj.payload, TrackingPayload::MoonGlaive) {
            self.moon_glaives
                .chains
                .retain(|chain| chain.missile != entity);
        }
        self.naga_siren
            .nets
            .retain(|&(_, missile)| missile != entity);
        self.tracking.remove(entity);
        self.discard(entity);
    }

    fn resolve_tracking_impact(
        &mut self,
        missile: Entity,
        proj: TrackingProjectile,
        carry_parts: u32,
    ) {
        let origin = self
            .tracking_cast_origin
            .get(missile)
            .copied()
            .unwrap_or_default();
        self.within_cast_of(proj.owner, proj.payload.inflictor(), origin, |world| {
            world.land_as_carried_cast(missile, |world| {
                world.dispatch_tracking_impact(missile, proj, carry_parts);
            });
        });
    }

    fn dispatch_tracking_impact(
        &mut self,
        missile: Entity,
        proj: TrackingProjectile,
        carry_parts: u32,
    ) {
        match proj.payload {
            TrackingPayload::Neutral { .. } => self.neutral_tracking_impact(missile, proj),
            TrackingPayload::GrapplingClaw { level, reflected } => {
                self.grappling_claw_impact(missile, proj, level, reflected)
            }
            TrackingPayload::StormBolt { .. } => self.storm_bolt_impact(missile, proj),
            TrackingPayload::QopDagger { .. } => self.qop_dagger_impact(missile, proj),
            TrackingPayload::ScreamBolt { .. } => self.scream_bolt_impact(missile, proj),
            TrackingPayload::ParalyzingCask { .. } => self.paralyzing_cask_impact(missile, proj),
            TrackingPayload::MaledictSpread { .. } => self.maledict_spread_impact(missile, proj),
            TrackingPayload::DeathWardShot { .. } => self.death_ward_shot_impact(missile, proj),
            TrackingPayload::ItemEffect { .. } => self.item_effect_impact(missile, proj),
            TrackingPayload::EchoSlam { .. } => self.echo_slam_impact(missile, proj),
            TrackingPayload::DeathPulse { .. } => self.death_pulse_impact(missile, proj),
            TrackingPayload::Assassinate { .. } => self.assassinate_impact(missile, proj),
            TrackingPayload::ConcussiveGrenade { .. } => {
                self.concussive_grenade_impact(missile, proj)
            }
            TrackingPayload::Gush { .. } => self.gush_impact(missile, proj),
            TrackingPayload::DeadInTheWater { .. } => self.dead_in_the_water_impact(missile, proj),
            TrackingPayload::ViperStrike { .. } => self.viper_strike_impact(missile, proj),
            TrackingPayload::SplinterBlast { .. } => {
                self.splinter_blast_primary_impact(missile, proj)
            }
            TrackingPayload::Spiderlings(payload) => {
                self.on_spawn_spiderlings_impact(missile, proj, payload);
            }
            TrackingPayload::WarpFlare(warp) => self.warp_flare_impact(missile, proj, warp),
            TrackingPayload::FortunesEnd(impact) => {
                self.impact_fortunes_end_projectile(missile, proj, impact)
            }
            TrackingPayload::SpellHit {
                ability: dotaoss_proto::AbilityId::STRONGMAN_TONIC,
                modifier: Some(buff),
                modifier_ticks,
                source_team,
                ..
            } => self.strongman_tonic_lands(proj, buff, modifier_ticks, source_team),
            TrackingPayload::SpellHit {
                ability: dotaoss_proto::AbilityId::CHAIN_FROST,
                ..
            } => self.chain_frost_impact(missile, proj, carry_parts),
            TrackingPayload::SpellHit { .. } => self.spell_hit_impact(missile, proj),
            TrackingPayload::Cookie { level, team, shard } => {
                self.land_cookie_projectile(missile, proj, usize::from(level), team, shard);
            }
            TrackingPayload::Shuriken(flight) => self.land_shuriken(missile, proj, flight),
            TrackingPayload::PlagueSpread => self.land_spread_plague(missile, proj),
            TrackingPayload::MoonGlaive => self.land_moon_glaive(missile, proj),
            TrackingPayload::Point { spell, .. } => {
                let Some(side) = self.team.get(missile).copied() else {
                    return;
                };
                self.emit_point_projectile_landed(
                    missile,
                    proj.payload.inflictor(),
                    proj.owner,
                    proj.last_pos,
                    side,
                );
                match spell {
                    PointSpell::Flamebreak { level } => {
                        self.explode_flamebreak(
                            proj.owner,
                            side,
                            proj.last_pos,
                            usize::from(level),
                        );
                    }
                    PointSpell::Silence { radius, duration } => {
                        self.land_death_prophet_silence(
                            proj.owner,
                            side,
                            proj.last_pos,
                            radius,
                            duration,
                        );
                    }
                }
            }
        }
    }

    fn strongman_tonic_lands(
        &mut self,
        projectile: TrackingProjectile,
        buff: dotaoss_core::DeltaModifier,
        duration: u32,
        side: dotaoss_proto::Team,
    ) {
        let on = projectile.target;
        if self.team.get(on) == Some(&side) && !self.is_spell_blocked(on, true) {
            self.lay_mod(
                on,
                buff,
                projectile.owner,
                dotaoss_proto::AbilityId::STRONGMAN_TONIC,
                duration,
            );
            self.track_strongman_tonic(projectile.owner, on, buff);
            self.ensure_stats(on);
        }
    }

    /// Spawns a generic [`TrackingPayload::SpellHit`] homing projectile from `caster` towards
    /// `target`.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_spell_projectile(
        &mut self,
        caster: Entity,
        target: Entity,
        ability: dotaoss_proto::AbilityId,
        speed: i32,
        disjointable: bool,
        damage: i32,
        damage_kind: dotaoss_proto::DamageKind,
        stun_ticks: u16,
        modifier: Option<dotaoss_core::DeltaModifier>,
        modifier_ticks: u32,
        aoe_radius: i32,
        pierces_bkb: bool,
        blockable: bool,
    ) -> Entity {
        let from = self.pos(caster).unwrap_or(Vec2::ZERO);
        let last_pos = self.pos(target).unwrap_or(from);
        let source_team = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let reflected = self.is_reflecting_cast();
        self.spawn_tracking_projectile(
            from,
            source_team,
            TrackingProjectile {
                owner: caster,
                target,
                last_pos,
                speed: speed.max(1),
                disjointable,
                payload: TrackingPayload::SpellHit {
                    ability,
                    damage,
                    damage_kind,
                    stun_ticks,
                    modifier,
                    modifier_ticks,
                    aoe_radius,
                    pierces_bkb,
                    blockable,
                    reflected,
                    source_team,
                    lance_summon: None,
                },
            },
        )
    }

    pub fn clear_ensnare_projectiles(&mut self, entity: Entity) {
        let mut nets = Vec::new();
        self.naga_siren.nets.retain(|&(owner, net)| {
            if owner == entity {
                nets.push(net);
            }
            owner != entity && net != entity
        });
        for net in nets {
            self.tracking.remove(net);
            self.discard(net);
        }
    }

    /// Sends a spell's missile back at its owner with the damage it carried, or, for a spell that
    /// scales with its caster, with what the one who sends it back makes of it.
    fn reflect_spell_hit(
        &mut self,
        missile: Entity,
        mut proj: TrackingProjectile,
        reflection: Option<super::spell_block::SpellReflection>,
    ) -> Option<Entity> {
        let reflection = reflection?;
        let mut fraction = self
            .tracking_damage_fraction
            .get(missile)
            .copied()
            .unwrap_or(0);
        if let TrackingPayload::SpellHit {
            ability: ability @ AbilityId::ARCANE_BOLT,
            ref mut damage,
            ..
        } = proj.payload
            && let Some(rank) = self.learned_rank(proj.owner, ability)
        {
            (*damage, fraction) = self.arcane_bolt_damage(proj.owner, rank, proj.target);
        }
        if let TrackingPayload::SpellHit {
            ability: AbilityId::ADAPTIVE_STRIKE,
            ref mut damage,
            ref mut stun_ticks,
            ..
        } = proj.payload
        {
            let rank = self
                .learned_rank(proj.owner, AbilityId::ADAPTIVE_STRIKE)
                .unwrap_or(0);
            let (dmg, stun, knockback, knockback_ticks) =
                self.adaptive_strike_values(proj.target, rank);
            *damage = dmg;
            fraction = 0;
            *stun_ticks = u16::try_from(stun.max(1)).unwrap_or(u16::MAX);
            if self.morphling.strikes.len() >= crate::game::MAX_ADAPTIVE_STRIKES {
                self.morphling.strikes.remove(0);
            }
            self.morphling.strikes.push(crate::game::AdaptiveStrike {
                owner: proj.target,
                target: proj.owner,
                land_in: 1,
                damage: *damage,
                stun_ticks: stun,
                knockback,
                knockback_ticks,
            });
        }
        let reflected = self.reflect_tracking_projectile(proj, Some(reflection))?;
        if fraction != 0 {
            self.tracking_damage_fraction.insert(reflected, fraction);
        }
        Some(reflected)
    }

    pub fn reflect_tracking_projectile(
        &mut self,
        proj: TrackingProjectile,
        reflection: Option<super::spell_block::SpellReflection>,
    ) -> Option<Entity> {
        let reflection = reflection?;
        let from = self.pos(proj.target).unwrap_or(proj.last_pos);
        let to = self.pos(proj.owner).unwrap_or(from);
        let mut payload = proj.payload;
        match &mut payload {
            TrackingPayload::SpellHit {
                source_team,
                reflected,
                ..
            }
            | TrackingPayload::SplinterBlast {
                source_team,
                reflected,
                ..
            } => {
                *source_team = reflection.side;
                *reflected = true;
            }
            _ => return None,
        }
        let missile = self.spawn_tracking_projectile(
            from,
            reflection.side,
            TrackingProjectile {
                owner: proj.target,
                target: proj.owner,
                last_pos: to,
                payload,
                ..proj
            },
        );
        if let Inflictor::Ability(ability) = payload.inflictor() {
            self.carry_reflected_cast(missile, proj.owner, proj.target, ability);
        }
        self.finish_spell_reflection(proj.owner, reflection);
        Some(missile)
    }

    /// Resolves a generic [`TrackingPayload::SpellHit`] projectile arriving at `proj.target`.
    pub fn spell_hit_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            ability,
            damage,
            damage_kind,
            stun_ticks,
            modifier,
            modifier_ticks,
            aoe_radius,
            pierces_bkb,
            blockable,
            reflected,
            source_team,
            lance_summon,
        } = proj.payload
        else {
            return;
        };
        if ability == dotaoss_proto::AbilityId::SHACKLESHOT {
            self.shackleshot_impact(missile, proj);
            return;
        }
        let with = Inflictor::Ability(ability);
        let damage_fraction = self
            .tracking_damage_fraction
            .get(missile)
            .copied()
            .unwrap_or(0);
        self.emit_projectile_landed(missile, &proj, proj.last_pos);
        self.on_skywrath_projectile_impact(proj.owner, ability, proj.last_pos);

        let excluded = if ability == dotaoss_proto::AbilityId::ENSNARE {
            self.ensnare_excludes_target(proj.target)
        } else {
            self.stats
                .get(proj.target)
                .is_some_and(|s| s.invulnerable || s.out_of_world)
        };
        if blockable && self.alive(proj.target) && !excluded {
            let shield = self.resolve_spell_shield(
                proj.owner,
                proj.target,
                source_team,
                projectile_reflect_policy(ability),
                reflected,
            );
            if let Some(reflected_missile) =
                self.reflect_spell_hit(missile, proj, shield.reflection)
                && ability == dotaoss_proto::AbilityId::DEAD_SHOT
            {
                self.copy_dead_shot_level(missile, reflected_missile);
            }
            if shield.blocked {
                if ability == dotaoss_proto::AbilityId::DEAD_SHOT {
                    let _ = self.take_dead_shot_aim(missile, proj.owner);
                }
                if ability == dotaoss_proto::AbilityId::MAGIC_MISSILE {
                    self.bounce_magic_missile(proj);
                }
                return;
            }
        }

        if !excluded
            && dotaoss_core::ability_def(ability)
                .is_some_and(|def| def.block == dotaoss_core::BlockTiming::Impact)
        {
            self.on_unit_spell_impact(proj.owner, proj.target, ability);
        }

        match ability {
            dotaoss_proto::AbilityId::STIFLING_DAGGER => self.stifling_dagger_impact(proj),
            dotaoss_proto::AbilityId::DEAD_SHOT => self.dead_shot_impact(missile, proj),
            dotaoss_proto::AbilityId::SPECTRAL_SLUG => self.spectral_slug_impact(proj),
            dotaoss_proto::AbilityId::BERSERK_POTION => self.berserk_potion_impact(proj),
            dotaoss_proto::AbilityId::LIQUID_COURAGE => self.liquid_courage_impact(proj),
            dotaoss_proto::AbilityId::CHAOS_BOLT => self.chaos_bolt_impact(proj),
            dotaoss_proto::AbilityId::IGNITE => self.ignite_impact(proj),
            dotaoss_proto::AbilityId::NOXIOUS_PLAGUE => self.noxious_plague_impact(proj),
            dotaoss_proto::AbilityId::MIST_COIL => self.mist_coil_impact(proj),
            dotaoss_proto::AbilityId::MARTYRDOM => self.martyrdom_impact(missile, proj),
            dotaoss_proto::AbilityId::MAGIC_MISSILE => self.magic_missile_impact(proj),
            dotaoss_proto::AbilityId::VISCOUS_NASAL_GOO => self.viscous_nasal_goo_impact(proj),
            dotaoss_proto::AbilityId::ENSNARE => {
                if let Some(modifier) = modifier {
                    self.on_ensnare_impact(proj.owner, proj.target, modifier, modifier_ticks);
                }
            }
            _ => {
                let victims = self.spell_hit_victims(proj, source_team, aoe_radius, pierces_bkb);
                for victim in victims {
                    if damage > 0 && ability == dotaoss_proto::AbilityId::TALON_TOSS {
                        // A fixed damage attack with True Strike, landed before the silence.
                        self.perform_instant_attack(super::strike::InstantAttackSpec {
                            true_strike: true,
                            damage_override: Some(damage),
                            ..super::strike::InstantAttackSpec::with_procs(
                                proj.owner,
                                victim,
                                dotaoss_core::Credit::Ability(ability),
                            )
                        });
                    } else if damage > 0 || damage_fraction != 0 {
                        let mut hit = crate::game::Hit::spell_damage(
                            Some(proj.owner),
                            dotaoss_core::Credit::from_inflictor(with),
                            victim,
                            dotaoss_core::Damage::from_parts(damage, damage_fraction),
                            damage_kind,
                        );
                        if pierces_bkb {
                            hit = hit.with_pierces_immunity(true);
                        }
                        self.hits.push_back(hit);
                    }
                    if stun_ticks > 0 {
                        self.lay_mod(
                            victim,
                            dotaoss_core::ModifierKind::Stunned,
                            proj.owner,
                            ability,
                            u32::from(stun_ticks),
                        );
                    }
                    if let Some(mut mod_kind) = modifier {
                        if ability == dotaoss_proto::AbilityId::UNSTABLE_CONCOCTION_THROW {
                            self.apply_corrosive_weaponry(
                                proj.owner,
                                victim,
                                mod_kind,
                                modifier_ticks,
                            );
                        } else {
                            if let dotaoss_core::ModifierKind::Periodic { ref mut since, .. } =
                                mod_kind.kind
                            {
                                *since = self.tick;
                            }
                            let dur = (modifier_ticks > 0).then_some(modifier_ticks);
                            self.apply_ability_mod(
                                victim,
                                mod_kind,
                                Some(proj.owner),
                                ability,
                                dur,
                            );
                        }
                    }
                    if stun_ticks > 0 || modifier.is_some() {
                        self.ensure_stats(victim);
                    }
                    if ability == dotaoss_proto::AbilityId::POISON_TOUCH {
                        self.on_dazzle_poison_touch_impact(proj.owner, victim);
                    }
                    if let Some(summon) = lance_summon {
                        self.on_spirit_lance_impact(proj.owner, victim, proj.last_pos, summon);
                    }
                }
            }
        }
    }

    fn spell_hit_victims(
        &self,
        proj: TrackingProjectile,
        source_team: Team,
        aoe_radius: i32,
        pierces_bkb: bool,
    ) -> Vec<Entity> {
        if aoe_radius > 0 {
            let reach = self.resolve_radius(proj.owner, crate::game::Radius::aoe(aoe_radius));
            self.entities
                .iter()
                .filter(|&other| {
                    let hull = self
                        .hull
                        .get(other)
                        .map_or(dotaoss_proto::Fixed::ZERO, |h| h.bound);
                    self.valid_spell_hit_enemy(source_team, other, pierces_bkb)
                        && self
                            .pos(other)
                            .is_some_and(|pos| pos.within(proj.last_pos, reach + hull))
                })
                .collect()
        } else if self.valid_spell_hit_enemy(source_team, proj.target, pierces_bkb) {
            vec![proj.target]
        } else {
            Vec::new()
        }
    }
}

pub fn projectile_reflect_policy(ability: dotaoss_proto::AbilityId) -> dotaoss_core::ReflectPolicy {
    dotaoss_core::ability_def(ability)
        .map_or(dotaoss_core::ReflectPolicy::Ignore, |def| def.reflect)
}
