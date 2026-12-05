//! Shared homing spell projectile system (`TrackingProjectile`).

use bota_core::{facing_towards, move_towards, per_tick, rules};
use bota_proto::{
    AbilityId, Angle, EventKind, Fixed, FlightEnd, Inflictor, SceneAudience, Team, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    Event, EventVisibility, PointSpell, TrackingPayload, TrackingProjectile, World, wire_id,
};

impl World {
    pub(super) fn launch_linear_flight(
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

    pub(super) fn move_linear_flight(&mut self, missile: Entity, at: Vec2) {
        if let Some(transform) = self.transform.get_mut(missile) {
            transform.step_to(at);
        }
    }

    pub(super) fn finish_linear_flight(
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

    pub(super) fn tell_flight_launch(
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

    pub(in crate::game) fn tell_flight_end(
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

    pub(in crate::game) fn tell_resolved_attack_flight(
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
    pub(crate) fn spawn_tracking_projectile(
        &mut self,
        from: Vec2,
        side: Team,
        proj: TrackingProjectile,
    ) -> Entity {
        if let Some((cap, _)) = proj.payload.flight_capacity() {
            self.reserve_tracking_slot(proj.payload.inflictor(), cap);
        }
        let missile = self.spawn_placed(from, facing_towards(from, proj.last_pos), side);
        if let Inflictor::Ability(ability) = proj.payload.inflictor() {
            let origin = self.cast_origin_for(Some(proj.owner), Some(ability));
            if origin != crate::game::CastOrigin::Primary {
                self.tracking_cast_origin.insert(missile, (ability, origin));
            }
        }
        if matches!(
            proj.payload,
            TrackingPayload::SpellHit {
                ability: bota_proto::AbilityId::ENSNARE,
                ..
            }
        ) {
            self.naga_siren.nets.push((proj.owner, missile));
        }
        self.tracking.insert(missile, proj);
        if self.item_wave_c.reflecting {
            self.record_reflected_missile(missile);
        }
        missile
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

    pub(super) fn spawn_point_tracking(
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

    pub(super) fn spawn_unit_tracking(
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

    /// Emits `EventKind::Landed` with fog/invis privacy: only teams that can see `target`
    /// receive the event, and `source_told_to` is gated by [`World::who_may_name`].
    pub(crate) fn emit_projectile_landed(
        &mut self,
        missile: Entity,
        inflictor: Inflictor,
        owner: Entity,
        target: Entity,
        at: Vec2,
    ) {
        let visible_to = self.who_may_know(target, None);
        if visible_to != EventVisibility::Nobody {
            self.events.push(Event::Fact {
                kind: EventKind::Landed {
                    inflictor,
                    caster: Some(wire_id(owner)),
                    at,
                    missile: Some(wire_id(missile)),
                },
                visible_to,
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(owner)),
            });
        }
    }

    pub(super) fn emit_point_projectile_landed(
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

    /// Returns `true` if `victim` is spell-immune or absorbs `missile` at impact: with a neutral
    /// Spell Block, an active Counterspell, or a transferred or carried Linken's Sphere, as a
    /// tracked spell's own impact is absorbed ([`World::try_spell_block`]).
    pub(crate) fn projectile_spell_blocked(&mut self, missile: Entity, victim: Entity) -> bool {
        if self.is_spell_blocked(victim, false) {
            return true;
        }
        let side = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        self.try_spell_block(victim, side)
    }

    /// Phase entry point for advancing in-flight tracking spell projectiles.
    pub fn step_tracking_phase(&mut self) {
        self.disjoint_newly_hidden();
        self.tick_tracking_projectiles();
    }

    /// Advances all in-flight [`TrackingProjectile`] entities by one tick.
    pub(crate) fn tick_tracking_projectiles(&mut self) {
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
            let Some((next, facing)) = self.transform.get_mut(entity).map(|at| {
                let next = move_towards(at.pos, proj.last_pos, step);
                at.facing = facing_towards(at.pos, proj.last_pos);
                at.step_to(next);
                (next, at.facing)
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

            if next == proj.last_pos {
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
                self.resolve_tracking_impact(entity, proj);
                self.cleanup_tracking_missile(entity, proj);
            } else {
                self.tracking.insert(entity, proj);
            }
        }
        self.recycle_entity_snapshot(entities);
        self.tick_chain_frost_lingers();
    }

    /// Disjoints all incoming disjointable projectiles targeting `unit`.
    pub(crate) fn disjoint_tracking_projectiles(&mut self, unit: Entity) {
        self.disjoint(unit);
    }

    /// Disjoints in-flight disjointable [`TrackingProjectile`]s targeting `unit`, returning the
    /// number of enemy spell projectiles dodged without invoking Puckish callbacks directly.
    /// When `undetected_only` is `true`, only projectiles whose source side cannot see `unit`
    /// are disjointed, and undetectable exemptions (such as Assassinate) remain in flight.
    pub(crate) fn disjoint_tracking_projectiles_for(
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
        self.naga_siren
            .nets
            .retain(|&(_, missile)| missile != entity);
        self.tracking.remove(entity);
        self.discard(entity);
    }

    fn resolve_tracking_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        if let Some((ability, origin)) = self.tracking_cast_origin.get(missile).copied() {
            self.with_cast_origin(proj.owner, ability, origin, |world| {
                world.dispatch_tracking_impact(missile, proj)
            });
        } else {
            self.dispatch_tracking_impact(missile, proj);
        }
    }

    fn dispatch_tracking_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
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
            TrackingPayload::RocketBarrage { .. } => self.rocket_barrage_impact(missile, proj),
            TrackingPayload::SplinterBlast { .. } => {
                self.splinter_blast_primary_impact(missile, proj)
            }
            TrackingPayload::Spiderlings(payload) => {
                self.on_spawn_spiderlings_impact(proj.owner, proj.target, payload);
            }
            TrackingPayload::WarpFlare(warp) => self.warp_flare_impact(missile, proj, warp),
            TrackingPayload::FortunesEnd(impact) => {
                self.impact_fortunes_end_projectile(missile, proj, impact)
            }
            TrackingPayload::SpellHit {
                ability: bota_proto::AbilityId::STRONGMAN_TONIC,
                modifier: Some(buff),
                modifier_ticks,
                source_team,
                ..
            } => self.strongman_tonic_lands(proj, buff, modifier_ticks, source_team),
            TrackingPayload::SpellHit { .. } => self.spell_hit_impact(missile, proj),
            TrackingPayload::Cookie {
                level,
                team,
                amp,
                shard,
            } => {
                self.land_cookie_projectile(missile, proj, usize::from(level), team, (amp, shard));
            }
            TrackingPayload::Shuriken(flight) => self.land_shuriken(missile, proj, flight),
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
                    PointSpell::Flamebreak {
                        level,
                        damage_amp_bp,
                    } => {
                        self.explode_flamebreak(
                            proj.owner,
                            side,
                            proj.last_pos,
                            usize::from(level),
                            damage_amp_bp,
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
        buff: bota_core::ModifierKind,
        duration: u32,
        side: bota_proto::Team,
    ) {
        let on = projectile.target;
        if self.team.get(on) == Some(&side) && !self.is_spell_blocked(on, true) {
            self.apply_ability_mod(
                on,
                buff,
                Some(projectile.owner),
                bota_proto::AbilityId::STRONGMAN_TONIC,
                Some(duration),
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
        ability: bota_proto::AbilityId,
        speed: i32,
        disjointable: bool,
        damage: i32,
        damage_kind: bota_proto::DamageKind,
        stun_ticks: u16,
        modifier: Option<bota_core::ModifierKind>,
        modifier_ticks: u32,
        aoe_radius: i32,
        pierces_bkb: bool,
        blockable: bool,
    ) -> Entity {
        let from = self.pos(caster).unwrap_or(Vec2::ZERO);
        let last_pos = self.pos(target).unwrap_or(from);
        let source_team = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), damage_kind);
        let reflected = self.item_wave_c.reflecting;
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
                    damage_amp_bp,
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

    pub(crate) fn clear_ensnare_projectiles(&mut self, entity: Entity) {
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

    pub(super) fn reflect_tracking_projectile(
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
                damage_kind,
                damage_amp_bp,
                source_team,
                reflected,
                ..
            } => {
                *damage_amp_bp = self.outgoing_spell_amp_bp(Some(proj.target), *damage_kind);
                *source_team = reflection.side;
                *reflected = true;
            }
            TrackingPayload::SplinterBlast {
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
        self.finish_spell_reflection(proj.owner, reflection);
        Some(missile)
    }

    /// Resolves a generic [`TrackingPayload::SpellHit`] projectile arriving at `proj.target`.
    pub(crate) fn spell_hit_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::SpellHit {
            ability,
            damage,
            damage_kind,
            damage_amp_bp,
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
        if ability == bota_proto::AbilityId::CHAIN_FROST {
            self.chain_frost_impact(missile, proj);
            return;
        }
        if ability == bota_proto::AbilityId::SHACKLESHOT {
            self.shackleshot_impact(missile, proj);
            return;
        }
        let with = Inflictor::Ability(ability);
        let damage_fraction = self
            .tracking_damage_fraction
            .get(missile)
            .copied()
            .unwrap_or(0);
        self.emit_projectile_landed(missile, with, proj.owner, proj.target, proj.last_pos);
        self.on_skywrath_projectile_impact(proj.owner, ability, proj.last_pos);

        let excluded = if ability == bota_proto::AbilityId::ENSNARE {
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
                self.reflect_tracking_projectile(proj, shield.reflection)
            {
                if damage_fraction != 0 {
                    self.tracking_damage_fraction
                        .insert(reflected_missile, damage_fraction);
                }
                if ability == bota_proto::AbilityId::DEAD_SHOT {
                    self.copy_dead_shot_level(missile, reflected_missile);
                }
                let debuff_amp = self.reflected_debuff_amp_of(proj.target);
                self.record_reflected_debuff_amp(reflected_missile, debuff_amp);
            }
            if shield.blocked {
                if ability == bota_proto::AbilityId::DEAD_SHOT {
                    let _ = self.take_dead_shot_aim(missile, proj.owner);
                }
                return;
            }
        }

        if !excluded
            && bota_core::ability_def(ability)
                .is_some_and(|def| def.block == bota_core::BlockTiming::Impact)
        {
            self.on_unit_spell_impact(proj.owner, proj.target, ability, reflected);
        }

        // The reflecting shield's bonus as it sent the missile back, not the reflector's now.
        let reflect_amp_pct = if reflected {
            self.take_reflected_debuff_amp(missile)
        } else {
            0
        };
        if reflect_amp_pct != 0 {
            self.item_wave_c.reflecting = true;
            self.item_wave_c.reflect_debuff_amp_pct = reflect_amp_pct;
        }

        match ability {
            bota_proto::AbilityId::STIFLING_DAGGER => self.stifling_dagger_impact(proj),
            bota_proto::AbilityId::DEAD_SHOT => self.dead_shot_impact(missile, proj),
            bota_proto::AbilityId::SPECTRAL_SLUG => self.spectral_slug_impact(proj),
            bota_proto::AbilityId::BERSERK_POTION => self.berserk_potion_impact(proj),
            bota_proto::AbilityId::LIQUID_COURAGE => self.liquid_courage_impact(proj),
            bota_proto::AbilityId::CHAOS_BOLT => self.chaos_bolt_impact(proj),
            bota_proto::AbilityId::IGNITE => self.ignite_impact(proj),
            bota_proto::AbilityId::NOXIOUS_PLAGUE => self.noxious_plague_impact(proj),
            bota_proto::AbilityId::MIST_COIL => self.mist_coil_impact(proj),
            bota_proto::AbilityId::MAGIC_MISSILE => self.magic_missile_impact(proj),
            bota_proto::AbilityId::VISCOUS_NASAL_GOO => self.viscous_nasal_goo_impact(proj),
            bota_proto::AbilityId::ENSNARE => {
                if let Some(modifier) = modifier {
                    self.on_ensnare_impact(proj.owner, proj.target, modifier, modifier_ticks);
                }
            }
            _ => {
                let victims = self.spell_hit_victims(proj, source_team, aoe_radius, pierces_bkb);
                for victim in victims {
                    if damage > 0 && ability == bota_proto::AbilityId::TALON_TOSS {
                        // A fixed damage attack with True Strike, landed before the silence.
                        self.perform_instant_attack(super::strike::InstantAttackSpec {
                            true_strike: true,
                            damage_override: Some(damage),
                            inflictor: Some(bota_proto::Inflictor::Ability(ability)),
                            ..super::strike::InstantAttackSpec::with_procs(proj.owner, victim)
                        });
                    } else if damage > 0 || damage_fraction != 0 {
                        let mut hit = crate::game::Hit::spell(
                            Some(proj.owner),
                            Some(with),
                            victim,
                            damage,
                            damage_kind,
                            damage_amp_bp,
                        );
                        hit.riders.damage_fraction = damage_fraction;
                        if pierces_bkb {
                            hit = hit.with_pierces_immunity(true);
                        }
                        self.hits.push_back(hit);
                    }
                    if stun_ticks > 0 {
                        self.apply_ability_mod(
                            victim,
                            bota_core::ModifierKind::Stunned,
                            Some(proj.owner),
                            ability,
                            Some(u32::from(stun_ticks)),
                        );
                    }
                    if let Some(mut mod_kind) = modifier {
                        if ability == bota_proto::AbilityId::UNSTABLE_CONCOCTION_THROW {
                            self.apply_corrosive_weaponry(
                                proj.owner,
                                victim,
                                mod_kind,
                                modifier_ticks,
                            );
                        } else {
                            if let bota_core::ModifierKind::Periodic { ref mut since, .. } =
                                mod_kind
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
                    if ability == bota_proto::AbilityId::POISON_TOUCH {
                        self.on_dazzle_poison_touch_impact(proj.owner, victim);
                    }
                    if let Some(summon) = lance_summon {
                        self.on_spirit_lance_impact(proj.owner, victim, proj.last_pos, summon);
                    }
                }
            }
        }
        if reflect_amp_pct != 0 {
            self.item_wave_c.reflecting = false;
            self.item_wave_c.reflect_debuff_amp_pct = 0;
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
            let reach = self.widened_of(proj.owner, aoe_radius);
            self.entities
                .iter()
                .filter(|&other| {
                    let hull = self
                        .hull
                        .get(other)
                        .map_or(bota_proto::Fixed::ZERO, |h| h.bound);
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

pub(super) fn projectile_reflect_policy(
    ability: bota_proto::AbilityId,
) -> bota_core::ReflectPolicy {
    bota_core::ability_def(ability).map_or(bota_core::ReflectPolicy::Ignore, |def| def.reflect)
}
