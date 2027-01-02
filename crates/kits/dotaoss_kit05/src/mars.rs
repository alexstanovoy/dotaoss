use std::num::NonZeroU32;

use dotaoss_core::heroes::mars::data::{
    MARS_ARENA_OF_BLOOD_V as ARENA_OF_BLOOD_V, MARS_BULWARK_V as BULWARK_V,
    MARS_DAUNTLESS_V as DAUNTLESS_V, MARS_GODS_REBUKE_V as GODS_REBUKE_V, MARS_SPEAR_V,
};
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, StatDelta, facing_gap,
    facing_towards, half_degrees_to_brads, kind_def, move_towards, per_tick, percent_to_bp, rules,
    segment_distance_squared, tenths_to_hundredths,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::systems::cast_helpers::unit_direction;
use dotaoss_sim::game::systems::mars::{ARENA_WALL_MARGIN, bulwark_front_half_brads};
use dotaoss_sim::game::{
    ArenaOfBlood, ArenaSpearCooldown, CastCx, CastResult, GroundZone, InstantAttackSpec,
    MAX_ARENAS, MAX_ARENAS_PER_OWNER, MAX_MARS_SPEARS, MarsSpear, Purpose, RemovalReason, WENT_OFF,
    World, ZoneDef, push_bounded, retain_state,
};

#[dotaoss_derive::kit(MarsKit)]
impl World {
    /// Q — Spear of Mars: launches a linear projectile that damages enemies in its path,
    /// skewers up to `max_impale_targets` enemy heroes (1 base, 2 with Shard), and impales &
    /// stuns them if the spear hits a tree, cliff, building, or Arena of Blood wall. With Shard,
    /// leaves a burning slow trail along the spear's path.
    pub fn cast_mars_spear(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let (from, to, side) = self.validate_point_cast(caster, Ab::MARS_SPEAR, target, Some(0))?;
        let fallback = self.facing_of(caster);
        let dir = unit_direction(from, to, fallback);
        let damage = self.lv_int(caster, &MARS_SPEAR_V.damage, level);
        let speed = self.lv_int(caster, &MARS_SPEAR_V.spear_speed, level).max(1);
        let width = self.lv_aoe(caster, &MARS_SPEAR_V.spear_width, level);
        let vision_radius = self.lv_int(caster, &MARS_SPEAR_V.spear_vision, level);
        let max_impale = self
            .lv_int(caster, &MARS_SPEAR_V.max_impale_targets, level)
            .clamp(1, 8) as u8;
        let range = self.lv_int(caster, &MARS_SPEAR_V.spear_range, level).max(1);
        let stun_ticks = self
            .lv_ticks(caster, &MARS_SPEAR_V.stun_duration, level)
            .max(1);
        let knockback_dist = self.lv_int(caster, &MARS_SPEAR_V.knockback_distance, level);
        let knockback_ticks = self
            .lv_ticks(caster, &MARS_SPEAR_V.knockback_duration, level)
            .max(1);
        let shard_trail_ticks = self.lv_ticks(caster, &MARS_SPEAR_V.shard_trail_duration, level);
        let shard_trail = shard_trail_ticks > 0;
        let shard_trail_radius = self.lv_int(caster, &MARS_SPEAR_V.shard_trail_radius, level);
        let shard_dps = self.lv_int(caster, &MARS_SPEAR_V.shard_dps, level);
        let shard_slow_pct = -self
            .laid_stat(Ef::MARS_SPEAR_BURN, caster, level)
            .delta
            .move_speed_pct();
        let shard_linger_ticks =
            self.lv_ticks(caster, &MARS_SPEAR_V.shard_debuff_linger_duration, level);
        let shard_interval = self
            .lv_ticks(caster, &MARS_SPEAR_V.shard_interval, level)
            .max(1) as u16;

        if self.mars.spears.len() >= MAX_MARS_SPEARS {
            let evicted = self.mars.spears.remove(0);
            self.release_spear_skewered(&evicted, false, evicted.pos);
        }
        let body = self.launch_linear_flight(
            caster,
            Ab::MARS_SPEAR,
            from,
            if to == from {
                fallback
            } else {
                dotaoss_core::facing_towards(from, to)
            },
            side,
            rules::units(speed),
        );
        self.mars.spears.push(MarsSpear {
            owner: caster,
            body,
            team: side,
            pos: from,
            dir,
            distance_left: rules::units(range),
            speed_per_tick: per_tick(rules::units(speed)),
            width,
            vision_radius,
            damage,
            stun_ticks,
            knockback_dist,
            knockback_ticks,
            max_impale,
            skewered: Vec::new(),
            hit: Vec::new(),
            shard_trail,
            shard_trail_ticks,
            shard_trail_radius,
            shard_dps,
            shard_slow_pct,
            shard_linger_ticks,
            shard_interval,
            trail_accum: Fixed::ZERO,
            launch_tier: self.ground.tier(from),
        });
        WENT_OFF
    }

    /// W — God's Rebuke: directional 140° cone instant critical strike with True Strike,
    /// bonus hero damage, knockback, and 40% movement slow.
    pub fn cast_gods_rebuke(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let (from, to, _) = self.validate_point_cast(caster, Ab::GODS_REBUKE, target, Some(0))?;
        let aim_facing = if to == from {
            self.facing_of(caster)
        } else {
            facing_towards(from, to)
        };
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = aim_facing;
        }
        self.strike_gods_rebuke(caster, level, from, aim_facing);
        WENT_OFF
    }

    fn strike_gods_rebuke(
        &mut self,
        caster: Entity,
        level: usize,
        from: Vec2,
        aim_facing: dotaoss_proto::Angle,
    ) {
        let radius = self.lv_int(caster, &GODS_REBUKE_V.radius, level);
        let crit_mult = self
            .lv_int(caster, &GODS_REBUKE_V.crit_mult, level)
            .clamp(100, 655);
        let bonus_vs_heroes = self.lv_int(caster, &GODS_REBUKE_V.bonus_damage_vs_heroes, level);
        let kb_dist = self.lv_int(caster, &GODS_REBUKE_V.knockback_distance, level);
        let kb_ticks = self
            .lv_ticks(caster, &GODS_REBUKE_V.knockback_duration, level)
            .max(1);
        let slow = self
            .laid_stat(Ef::MARS_GODS_REBUKE_SLOW, caster, level)
            .delta;
        let slow_ticks = self.lv_ticks(caster, &GODS_REBUKE_V.knockback_slow_duration, level);

        let rebuke_half_brads =
            half_degrees_to_brads(self.lv_int(caster, &GODS_REBUKE_V.angle, level));
        let mut victims =
            self.enemy_area_targets(caster, from, dotaoss_sim::game::Radius::aoe(radius), true);
        victims.retain(|&unit| {
            self.pos(unit).is_some_and(|at| {
                at == from || facing_gap(aim_facing, facing_towards(from, at)) <= rebuke_half_brads
            })
        });
        for victim in victims {
            let hero_bonus = if self.is_hero(victim) {
                bonus_vs_heroes
            } else {
                0
            };
            self.perform_instant_attack(InstantAttackSpec {
                true_strike: true,
                can_miss: false,
                roll_damage: true,
                after_crit_bonus_damage: hero_bonus,
                min_crit_pct: crit_mult as u16,
                reveal_attacker: true,
                ..InstantAttackSpec::with_procs(caster, victim, dotaoss_core::Credit::Attack)
            });
            if self.alive(victim) {
                self.lay_stat_mod(
                    victim,
                    Mk::stat_mod(Ef::MARS_GODS_REBUKE_SLOW, slow, ModFlags::NONE),
                    caster,
                    Ab::GODS_REBUKE,
                    slow_ticks,
                );
                if !self.blocks_instant_effect(victim, false) {
                    self.push_unit_away(caster, victim, Ab::GODS_REBUKE, from, kb_dist, kb_ticks);
                }
            }
        }
    }

    /// E — Bulwark active toggle: locks facing direction, grants phased movement, disarms, slows by
    /// 18%, and redirects 70% of enemy ranged attack projectiles targeting nearby allies onto Mars.
    /// Aimed at a point it faces there, the shield raised already or not; without one it lowers a
    /// raised shield.
    pub fn toggle_bulwark(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if !self.alive(caster) {
            return None;
        }
        let raised = self.is_bulwark_active(caster);
        if raised && !matches!(target, Target::Pos(_)) {
            self.remove_stat_effect(caster, RemovalReason::Consumed, Ef::MARS_BULWARK_ACTIVE);
            return WENT_OFF;
        }
        if let Target::Pos(to) = target
            && let Some(from) = self.pos(caster)
            && to != from
            && let Some(t) = self.transform.get_mut(caster)
        {
            t.facing = facing_towards(from, to);
        }
        if raised {
            return WENT_OFF;
        }
        self.apply_ability_stat_mod(
            caster,
            self.laid_mod(Ef::MARS_BULWARK_ACTIVE, caster, level),
            Some(caster),
            Ab::BULWARK,
            None,
        );
        WENT_OFF
    }

    /// Checks if any allied hero with active Bulwark redirects an incoming enemy ranged attack
    /// projectile aimed at `target`. Returns the (possibly redirected) target entity.
    pub fn try_bulwark_redirect(&mut self, attacker: Entity, target: Entity) -> Entity {
        if !self.is_combat_unit_non_building(target) || !self.foes(attacker, target) {
            return target;
        }
        // No active Bulwark anywhere: skip the scan of every entity.
        if !self.has_carriers(&[Carrier::Effect(Ef::MARS_BULWARK_ACTIVE)]) {
            return target;
        }
        if self
            .kind
            .get(attacker)
            .is_some_and(|k| kind_def(*k).structure)
        {
            return target;
        }
        let (Some(attacker_pos), Some(target_pos), Some(target_team)) = (
            self.pos(attacker),
            self.pos(target),
            self.team.get(target).copied(),
        ) else {
            return target;
        };
        let mut guards: Vec<(i64, u32, Entity)> = self
            .entities
            .iter()
            .filter(|&e| {
                e != target
                    && self.alive(e)
                    && self.team.get(e) == Some(&target_team)
                    && self.passive_active(e, Ab::BULWARK)
                    && !self.wears_illusion(e)
                    && !self
                        .stats
                        .get(e)
                        .is_some_and(|s| s.out_of_world || s.invulnerable)
                    && self.is_bulwark_active(e)
            })
            .filter_map(|e| {
                let t = self.transform.get(e)?;
                let range = rules::units(self.lv_int(e, &BULWARK_V.redirect_range, 0));
                let close_range = rules::units(self.lv_aoe(e, &BULWARK_V.redirect_close_range, 0));
                let front_half = bulwark_front_half_brads();
                let in_front = t.pos == attacker_pos
                    || facing_gap(t.facing, facing_towards(t.pos, attacker_pos)) <= front_half;
                let behind_facing = Angle {
                    brads: t.facing.brads.wrapping_add(32_768),
                };
                let ally_protected = t.pos == target_pos
                    || t.pos.within(target_pos, close_range)
                    || facing_gap(behind_facing, facing_towards(t.pos, target_pos)) <= front_half;
                if in_front && ally_protected && t.pos.within(target_pos, range) {
                    Some((t.pos.distance_squared(target_pos), e.index().0, e))
                } else {
                    None
                }
            })
            .collect();
        guards.sort_by_key(|&(d2, idx, _)| (d2, idx));
        for (_, _, guard) in guards {
            let chance = self
                .lv_int(guard, &BULWARK_V.redirect_chance, 0)
                .clamp(0, 100) as u32;
            if chance >= 100 || self.rng.global(Purpose::Accuracy).below(100) < chance {
                return guard;
            }
        }
        target
    }

    /// R — Arena of Blood: creates a circular barrier wall after 0.1s formation time that traps
    /// non-BKB enemies, spears wall contacts for Magical damage, and blocks enemy ranged attack
    /// projectiles crossing the wall.
    pub fn cast_arena_of_blood(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let (_, to, side) = self.point_aimed(cast)?;
        let duration = self
            .lv_ticks(caster, &ARENA_OF_BLOOD_V.duration, level)
            .max(1);
        let radius = self.ability_reach(
            caster,
            Ab::ARENA_OF_BLOOD,
            self.lv_int(caster, &ARENA_OF_BLOOD_V.radius, level),
        );
        let spear_damage = self.lv_int(caster, &ARENA_OF_BLOOD_V.spear_damage, level);
        let formation = self
            .lv_ticks(caster, &ARENA_OF_BLOOD_V.formation_time, level)
            .min(u32::from(u16::MAX)) as u16;
        let wall_dist =
            rules::units(self.lv_int(caster, &ARENA_OF_BLOOD_V.spear_distance_from_wall, level));
        let spear_interval = self
            .lv_ticks(caster, &ARENA_OF_BLOOD_V.spear_attack_interval, level)
            .max(1) as u16;
        let health_regen_tenths = self
            .laid_stat(Ef::MARS_ARENA_REGEN, caster, level)
            .delta
            .hp_regen_tenths();
        let scepter = self.has_scepter(caster);
        let kill_buff_ticks =
            self.lv_ticks(caster, &ARENA_OF_BLOOD_V.arena_kill_buff_duration, level);
        let kill_buff_damage_bp = self
            .laid_stat(Ef::MARS_ARENA_KILL_BUFF, caster, level)
            .delta
            .damage_bp;
        let kill_buff_heal_pct = self
            .lv_int(caster, &ARENA_OF_BLOOD_V.arena_kill_buff_heal_pct, level)
            .clamp(0, 500) as i16;

        let owner_count = self
            .mars
            .arenas
            .iter()
            .filter(|a| a.owner == caster)
            .count();
        if owner_count >= MAX_ARENAS_PER_OWNER
            && let Some(pos) = self.mars.arenas.iter().position(|a| a.owner == caster)
        {
            self.mars.arenas.remove(pos);
        }
        let zone_id = self.alloc_zone_id();
        push_bounded(
            &mut self.mars.arenas,
            MAX_ARENAS,
            ArenaOfBlood {
                owner: caster,
                team: side,
                center: to,
                radius,
                formation_left: formation,
                remaining_ticks: duration,
                spear_damage,
                spear_wall_dist: wall_dist,
                spear_interval,
                health_regen_tenths,
                scepter,
                kill_buff_ticks,
                kill_buff_damage_bp,
                kill_buff_heal_pct,
                trapped: Vec::new(),
                spear_cooldowns: Vec::new(),
                zone_id,
            },
        );
        WENT_OFF
    }

    /// Per-tick Mars update: advances Spear of Mars projectiles, ticks Arena of Blood timers &
    /// L25 regen aura, and updates Dauntless innate HP regen.
    #[inline(never)]
    pub fn tick_mars(&mut self) {
        self.tick_mars_spears();
        self.tick_mars_arenas();
        self.tick_mars_dauntless();
    }

    fn tick_mars_spears(&mut self) {
        retain_state!(self.mars.spears, |sp| {
            if sp.distance_left <= Fixed::ZERO {
                self.release_spear_skewered(sp, false, sp.pos);
                return false;
            }
            let prev = sp.pos;
            let step = sp.speed_per_tick.min(sp.distance_left).max(Fixed::EPSILON);
            let next = dotaoss_core::clamp_to_map(Vec2 {
                x: Fixed {
                    raw: prev.x.raw
                        + ((i64::from(sp.dir.x.raw) * i64::from(step.raw)) >> Fixed::FRAC_BITS)
                            as i32,
                },
                y: Fixed {
                    raw: prev.y.raw
                        + ((i64::from(sp.dir.y.raw) * i64::from(step.raw)) >> Fixed::FRAC_BITS)
                            as i32,
                },
            });
            sp.pos = next;
            self.move_linear_flight(sp.body, next);
            sp.distance_left = (sp.distance_left - step).max(Fixed::ZERO);

            let vis_r = self
                .ability_reach(sp.owner, Ab::MARS_SPEAR, sp.vision_radius)
                .to_int();
            if vis_r > 0 {
                self.add_fow_viewer(sp.team, next, vis_r, 2);
            }

            if sp.shard_trail && sp.shard_trail_radius > 0 {
                sp.trail_accum += step;
                let spacing = rules::units(sp.shard_trail_radius);
                if sp.trail_accum >= spacing || prev == next {
                    sp.trail_accum = Fixed::ZERO;
                    let pulse_dmg = (i64::from(sp.shard_dps) * i64::from(sp.shard_interval)
                        / i64::from(rules::TICKS_PER_SECOND))
                    .max(1) as i32;
                    let burn = Mk::periodic(
                        Ef::MARS_SPEAR_BURN,
                        period_of(sp.shard_interval),
                        pulse_dmg,
                        Dk::Magical,
                        false,
                        true,
                        self.tick,
                        dotaoss_core::PeriodicStats {
                            move_speed_bp: percent_to_bp(-sp.shard_slow_pct),
                            ..dotaoss_core::PeriodicStats::ZERO
                        },
                        ModFlags::NONE,
                    );
                    let zone = GroundZone {
                        affect_enemies: true,
                        ..GroundZone::new(
                            sp.owner,
                            sp.team,
                            Ab::MARS_SPEAR,
                            next,
                            sp.shard_trail_radius,
                            sp.shard_trail_ticks,
                        )
                    };
                    self.spawn_ground_zone(zone.keeping(ZoneDef {
                        debuff: burn,
                        linger:
                            NonZeroU32::new(sp.shard_linger_ticks.max(1)).expect("non-zero linger"),
                    }));
                }
            }

            let reach = rules::units(sp.width);
            let candidates = self.take_entity_snapshot();
            for other in candidates.iter().copied() {
                if sp.hit.contains(&other) || !self.valid_area_enemy(sp.team, other, true) {
                    continue;
                }
                let Some(vpos) = self.pos(other) else {
                    continue;
                };
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                let hit =
                    segment_distance_squared(vpos, prev, next) <= (reach + hull).squared_raw();
                if !hit {
                    continue;
                }
                sp.hit.push(other);
                self.magic_hit(sp.owner, Ab::MARS_SPEAR, other, sp.damage);
                if self.blocks_instant_effect(other, false) || !self.alive(other) {
                    continue;
                }
                if self.is_considered_hero(other) && sp.skewered.len() < usize::from(sp.max_impale)
                {
                    sp.skewered.push(other);
                    self.apply_ability_mod(
                        other,
                        Mk::Marker {
                            effect: Ef::MARS_SPEAR_IMPALE,
                        },
                        Some(sp.owner),
                        Ab::MARS_SPEAR,
                        None,
                    );
                    self.forget_walk(other);
                    self.ensure_stats(other);
                } else {
                    // Push non-skewered units laterally away from the spear trajectory.
                    let lateral_from = {
                        let off = vpos - prev;
                        let cross = i64::from(sp.dir.x.raw) * i64::from(off.y.raw)
                            - i64::from(sp.dir.y.raw) * i64::from(off.x.raw);
                        let (px, py) = if cross >= 0 {
                            (-sp.dir.y.raw, sp.dir.x.raw)
                        } else {
                            (sp.dir.y.raw, -sp.dir.x.raw)
                        };
                        Vec2 {
                            x: Fixed {
                                raw: vpos.x.raw - px,
                            },
                            y: Fixed {
                                raw: vpos.y.raw - py,
                            },
                        }
                    };
                    self.push_unit_away(
                        sp.owner,
                        other,
                        Ab::MARS_SPEAR,
                        lateral_from,
                        sp.knockback_dist,
                        sp.knockback_ticks,
                    );
                }
            }
            self.recycle_entity_snapshot(candidates);

            sp.skewered.retain(|&v| self.alive(v));
            if !sp.skewered.is_empty() && self.spear_hits_obstacle(sp, prev, next) {
                // Pinned against the obstacle, at the last tip short of it.
                self.release_spear_skewered(sp, true, prev);
                return false;
            }
            for &v in &sp.skewered {
                if let Some(t) = self.transform.get_mut(v) {
                    let ahead = i64::from(next.x.raw - t.pos.x.raw) * i64::from(sp.dir.x.raw)
                        + i64::from(next.y.raw - t.pos.y.raw) * i64::from(sp.dir.y.raw)
                        >= 0;
                    if ahead {
                        t.step_to(next);
                    }
                }
                self.forget_walk(v);
            }
            if sp.distance_left <= Fixed::ZERO {
                self.release_spear_skewered(sp, false, next);
                return false;
            }
            true
        });
    }

    fn spear_hits_obstacle(&self, sp: &MarsSpear, prev: Vec2, next: Vec2) -> bool {
        // 1. Living tree within 64 units of spear tip.
        let tree_r = rules::units(64);
        if self.trees.nearest(next, tree_r).is_some() {
            return true;
        }
        // 2. Cliff (higher elevation tier than previous spear position).
        if self.ground.tier(next) > self.ground.tier(prev) {
            return true;
        }
        // 3. Standing structure (tower, barracks, ancient, filler, outpost).
        for e in self.entities.iter() {
            if self.alive(e)
                && self.kind.get(e).is_some_and(|k| kind_def(*k).structure)
                && let Some(bpos) = self.pos(e)
            {
                let hull = self.hull.get(e).map_or(rules::units(64), |h| h.bound);
                if next.within(bpos, hull + rules::units(32)) {
                    return true;
                }
            }
        }
        // 4. Active formed Arena of Blood wall.
        let victim_bound = sp
            .skewered
            .iter()
            .map(|&v| self.area_bound(v))
            .min()
            .unwrap_or(Fixed::ZERO);
        for arena in &self.mars.arenas {
            if arena.formation_left > 0 {
                continue;
            }
            let r_in = (arena.radius - arena.spear_wall_dist + victim_bound).max(Fixed::ONE);
            let was_in = prev.within(arena.center, arena.radius);
            let outward = i64::from(next.x.raw - arena.center.x.raw) * i64::from(sp.dir.x.raw)
                + i64::from(next.y.raw - arena.center.y.raw) * i64::from(sp.dir.y.raw)
                > 0;
            if was_in && outward && !next.within(arena.center, r_in) {
                return true;
            }
            // Live Dota 7.42a (`build 7029`): a victim skewered from outside into the Arena wall
            // pins on the outside of the wall, while a victim already inside is carried across.
            if !was_in
                && next.within(arena.center, arena.radius)
                && sp.skewered.iter().any(|&v| {
                    self.pos(v)
                        .is_some_and(|p| !p.within(arena.center, arena.radius))
                })
            {
                return true;
            }
        }
        false
    }

    /// Lets the skewered go at `at`, each settled on ground it can stand on.
    fn release_spear_skewered(&mut self, sp: &MarsSpear, impale: bool, at: Vec2) {
        self.finish_linear_flight(
            sp.body,
            at,
            impale.then(|| sp.skewered.first().copied()).flatten(),
            if impale {
                dotaoss_proto::FlightEnd::Impact
            } else {
                dotaoss_proto::FlightEnd::Expired
            },
        );
        for &v in &sp.skewered {
            self.remove_modifiers_where(v, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::MARS_SPEAR_IMPALE && h.source == Some(sp.owner)
            });
            if self.alive(v) {
                let target_at = self
                    .pos(v)
                    .filter(|&cur| {
                        i64::from(at.x.raw - cur.x.raw) * i64::from(sp.dir.x.raw)
                            + i64::from(at.y.raw - cur.y.raw) * i64::from(sp.dir.y.raw)
                            < 0
                    })
                    .unwrap_or(at);
                self.land_forced_move(v, target_at);
            }
            if impale && self.alive(v) {
                self.lay_mod(
                    v,
                    Mk::Marker {
                        effect: Ef::MARS_SPEAR_STUN,
                    },
                    sp.owner,
                    Ab::MARS_SPEAR,
                    sp.stun_ticks,
                );
                for arena in &mut self.mars.arenas {
                    if arena.formation_left == 0 && at.within(arena.center, arena.radius) {
                        let ready_tick = self.tick.saturating_add(u32::from(arena.spear_interval));
                        if let Some(entry) =
                            arena.spear_cooldowns.iter_mut().find(|c| c.victim == v)
                        {
                            entry.ready_tick = entry.ready_tick.max(ready_tick);
                        } else {
                            arena.spear_cooldowns.push(ArenaSpearCooldown {
                                victim: v,
                                ready_tick,
                            });
                        }
                    }
                }
            }
            self.ensure_stats(v);
        }
    }

    fn tick_mars_arenas(&mut self) {
        if self.mars.arenas.is_empty() {
            return;
        }
        let mut arenas = std::mem::take(&mut self.mars.arenas);
        let mut kept = Vec::with_capacity(arenas.len());
        let mut regen_recipients: Vec<(Entity, Entity, i16)> = Vec::new();
        for mut arena in arenas.drain(..) {
            if arena.formation_left > 0 {
                arena.formation_left -= 1;
                if arena.formation_left == 0 {
                    arena.trapped = self.arena_initial_trapped(&arena);
                }
                kept.push(arena);
                continue;
            }
            if arena.remaining_ticks == 0 {
                continue;
            }
            arena.remaining_ticks -= 1;
            if arena.health_regen_tenths > 0 {
                self.collect_arena_regen_recipients(&arena, &mut regen_recipients);
            }
            if arena.remaining_ticks > 0 {
                kept.push(arena);
            }
        }
        self.mars.arenas = kept;
        if !regen_recipients.is_empty() {
            self.apply_arena_regen_aura(regen_recipients);
        }
    }

    fn arena_initial_trapped(&self, arena: &ArenaOfBlood) -> Vec<Entity> {
        self.entities
            .iter()
            .filter(|&e| {
                self.valid_area_enemy(arena.team, e, true)
                    && self
                        .pos(e)
                        .is_some_and(|p| p.within(arena.center, arena.radius))
            })
            .collect()
    }

    fn collect_arena_regen_recipients(
        &self,
        arena: &ArenaOfBlood,
        out: &mut Vec<(Entity, Entity, i16)>,
    ) {
        for e in self.entities.iter() {
            if self.alive(e)
                && self.team.get(e) == Some(&arena.team)
                && self.is_combat_unit_non_building(e)
                && self
                    .pos(e)
                    .is_some_and(|p| p.within(arena.center, arena.radius))
            {
                out.push((e, arena.owner, arena.health_regen_tenths));
            }
        }
    }

    fn apply_arena_regen_aura(&mut self, recipients: Vec<(Entity, Entity, i16)>) {
        let linger = dotaoss_core::effect_def(Ef::MARS_ARENA_REGEN)
            .and_then(|def| match def.clock {
                dotaoss_core::Clock::Aura { linger } => Some(linger.count()),
                _ => None,
            })
            .unwrap_or(rules::AURA_LINGER_TICKS)
            + 1;
        for (ally, owner, regen_tenths) in recipients {
            self.lay_mod(
                ally,
                Mk::stat_mod(
                    Ef::MARS_ARENA_REGEN,
                    StatDelta {
                        hp_regen_hundredths: tenths_to_hundredths(regen_tenths),
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                owner,
                Ab::ARENA_OF_BLOOD,
                linger,
            );
        }
    }

    /// Enforces Arena of Blood dynamic wall containment (both inside->outside and outside->inside,
    /// including units entering post-formation or whose BKB expires inside) and inner wall spear
    /// knockback + damage. Called every tick in `step_movement` right after `walk_bodies` / `push_apart_after_walk`.
    pub fn enforce_arena_of_blood(&mut self) {
        if self.mars.arenas.is_empty() {
            return;
        }
        let mut arenas = std::mem::take(&mut self.mars.arenas);
        let mut spear_hits: Vec<(Entity, Entity, i32, Vec2)> = Vec::new();
        let candidates = self.take_entity_snapshot();
        for arena in &mut arenas {
            if arena.formation_left > 0 {
                continue;
            }
            let inner_limit = (arena.radius - rules::units(ARENA_WALL_MARGIN)).max(Fixed::ONE);
            let outer_limit = arena.radius + rules::units(ARENA_WALL_MARGIN);
            let spear_thresh = (arena.radius - arena.spear_wall_dist).max(Fixed::ZERO);
            let mut next_trapped = Vec::new();
            for &e in candidates.iter() {
                if !self.valid_area_enemy(arena.team, e, true) {
                    continue;
                }
                let Some(pos) = self.pos(e) else {
                    continue;
                };
                let prev_pos = self.motion.get(e).map_or(pos, |m| pos - m.delta);
                let was_in =
                    arena.trapped.contains(&e) || prev_pos.within(arena.center, arena.radius);
                let immune = self.blocks_instant_effect(e, false)
                    || self.stats.get(e).is_some_and(|s| s.flies);
                if immune {
                    if pos.within(arena.center, arena.radius) {
                        next_trapped.push(e);
                    }
                    continue;
                }
                let mut cur = pos;
                if was_in {
                    if !cur.within(arena.center, inner_limit) {
                        cur = move_towards(arena.center, cur, inner_limit);
                        if let Some(t) = self.transform.get_mut(e) {
                            t.step_to(cur);
                        }
                    }
                    next_trapped.push(e);
                    // Dota 7.42a: the wall-spear check counts the victim's hull and also triggers
                    // at the exact center (`cur == arena.center`), while sparing heroes pinned or
                    // carried by Spear of Mars.
                    let spear_edge = (spear_thresh - self.area_bound(e)).max(Fixed::ZERO);
                    let speared = self.has_effect(e, Ef::MARS_SPEAR_STUN)
                        || self.has_effect(e, Ef::MARS_SPEAR_IMPALE);
                    if !speared && (cur == arena.center || !cur.within(arena.center, spear_edge)) {
                        let ready = arena
                            .spear_cooldowns
                            .iter()
                            .find(|c| c.victim == e)
                            .is_none_or(|c| self.tick >= c.ready_tick);
                        if ready {
                            let next_ready =
                                self.tick.saturating_add(u32::from(arena.spear_interval));
                            if let Some(entry) =
                                arena.spear_cooldowns.iter_mut().find(|c| c.victim == e)
                            {
                                entry.ready_tick = next_ready;
                            } else {
                                arena.spear_cooldowns.push(ArenaSpearCooldown {
                                    victim: e,
                                    ready_tick: next_ready,
                                });
                            }
                            let pushed = move_towards(cur, arena.center, arena.spear_wall_dist);
                            spear_hits.push((arena.owner, e, arena.spear_damage, pushed));
                        }
                    }
                } else if cur.within(arena.center, outer_limit) {
                    let blocked_pos = if cur == arena.center {
                        Vec2 {
                            x: arena.center.x + outer_limit,
                            y: arena.center.y,
                        }
                    } else {
                        move_towards(arena.center, cur, outer_limit)
                    };
                    if let Some(t) = self.transform.get_mut(e) {
                        t.step_to(blocked_pos);
                    }
                }
            }
            arena.trapped = next_trapped;
        }
        self.recycle_entity_snapshot(candidates);
        self.mars.arenas = arenas;
        for (owner, victim, dmg, pushed) in spear_hits {
            self.start_linear_push_to(
                owner,
                victim,
                Inflictor::Ability(Ab::ARENA_OF_BLOOD),
                pushed,
                5,
                None,
            );
            self.magic_hit(owner, Ab::ARENA_OF_BLOOD, victim, dmg);
        }
    }

    /// Destroys enemy ranged attack projectiles whose per-tick movement segment crosses an active
    /// formed Arena of Blood wall perimeter (outside->inside, inside->outside, or chord).
    pub fn block_arena_projectiles(&mut self) {
        if self.mars.arenas.is_empty() {
            return;
        }
        let entities = self.take_entity_snapshot();
        for missile in entities.iter().copied() {
            let Some(shot) = self.projectile.get(missile) else {
                continue;
            };
            if shot.striker.is_none() {
                continue;
            }
            let Some(m_team) = self.team.get(missile).copied() else {
                continue;
            };
            let (Some(m_pos), Some(t_pos)) = (self.pos(missile), self.pos(shot.target)) else {
                continue;
            };
            let next_pos = move_towards(m_pos, t_pos, per_tick(shot.speed));
            let blocked = self.mars.arenas.iter().any(|arena| {
                if arena.formation_left > 0 || arena.team == m_team {
                    return false;
                }
                let a_in = m_pos.within(arena.center, arena.radius);
                let b_in = next_pos.within(arena.center, arena.radius);
                if a_in != b_in {
                    return true;
                }
                !a_in
                    && !b_in
                    && segment_distance_squared(arena.center, m_pos, next_pos)
                        <= arena.radius.squared_raw()
            });
            if blocked {
                self.tell_flight_end(missile, m_pos, None, dotaoss_proto::FlightEnd::Expired);
                self.projectile.remove(missile);
                self.discard(missile);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Aghanim's Scepter Arena of Blood: when an enemy hero dies inside an active formed Arena,
    /// restores 35% max HP and max Mana to Mars and allied heroes inside and grants them a
    /// stacking 20s +45% attack damage buff.
    #[inline(never)]
    pub fn on_unit_death_mars(&mut self, fall: &dotaoss_sim::game::FallenBody) {
        let fallen = fall.body;
        if !self.is_primary_hero(fall.root) && !self.is_spirit_bear(fallen) {
            return;
        }
        let (Some(fpos), Some(fteam)) = (self.pos(fallen), self.team.get(fallen).copied()) else {
            return;
        };
        let mut grants: Vec<(Entity, Entity, u32, i32, i16)> = Vec::new();
        for arena in &self.mars.arenas {
            if arena.formation_left == 0
                && arena.scepter
                && arena.team != fteam
                && arena.kill_buff_ticks > 0
                && fpos.within(arena.center, arena.radius)
            {
                for ally in self.entities.iter() {
                    if self.alive(ally)
                        && self.team.get(ally) == Some(&arena.team)
                        && self.is_hero(ally)
                        && (ally == arena.owner
                            || self
                                .pos(ally)
                                .is_some_and(|p| p.within(arena.center, arena.radius)))
                    {
                        grants.push((
                            ally,
                            arena.owner,
                            arena.kill_buff_ticks,
                            arena.kill_buff_damage_bp,
                            arena.kill_buff_heal_pct,
                        ));
                    }
                }
            }
        }
        for (ally, owner, ticks, damage_bp, heal_pct) in grants {
            self.grant_arena_kill_buff(ally, owner, ticks, (damage_bp, heal_pct));
        }
    }

    /// Scepter Arena of Blood's reward for an enemy hero dying inside: `heal_pct` of `ally`'s
    /// health and mana, and the stacking attack damage buff.
    fn grant_arena_kill_buff(
        &mut self,
        ally: Entity,
        owner: Entity,
        ticks: u32,
        (damage_bp, heal_pct): (i32, i16),
    ) {
        if heal_pct > 0
            && let Some(st) = self.stats.get(ally).copied()
        {
            let hp_restore = st.max_hp.scale_pct(heal_pct.into());
            self.heal_from_ability(owner, ally, Ab::ARENA_OF_BLOOD, hp_restore);
            let mana_restore = st.max_mana.scale_pct(heal_pct.into());
            self.restore_mana_from_ability(owner, ally, Ab::ARENA_OF_BLOOD, mana_restore);
        }
        self.lay_stat_mod(
            ally,
            Mk::stat_mod_stackable(
                Ef::MARS_ARENA_KILL_BUFF,
                StatDelta {
                    damage_bp,
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            owner,
            Ab::ARENA_OF_BLOOD,
            ticks,
        );
    }

    /// Innate — Dauntless: grants bonus HP regeneration when outnumbered by enemy heroes within
    /// 900 radius (`health_regen_per_enemy`% bonus regen per excess enemy hero). Suspended while Broken.
    fn tick_mars_dauntless(&mut self) {
        let carriers = self.snapshot_carrier(Carrier::Ability(Ab::DAUNTLESS), false);
        for &unit in &carriers {
            if !self.alive(unit)
                || self.wears_illusion(unit)
                || self.carried_level(unit, Ab::DAUNTLESS) == 0
            {
                continue;
            }
            let excess = self
                .passive_active(unit, Ab::DAUNTLESS)
                .then(|| self.pos(unit))
                .flatten()
                .map_or(0, |pos| {
                    let radius = self.lv_int(unit, &DAUNTLESS_V.radius, 0);
                    // 7.41: only Mars himself, not his allies, is outnumbered by the enemy heroes.
                    let enemies = self
                        .enemy_area_targets(unit, pos, dotaoss_sim::game::Radius::aoe(radius), true)
                        .into_iter()
                        .filter(|&e| self.matches_hero(e, dotaoss_core::HeroTest::Considered))
                        .count();
                    enemies.saturating_sub(1)
                });
            if excess == 0 {
                self.remove_stat_effect(unit, RemovalReason::Teardown, Ef::MARS_DAUNTLESS);
                continue;
            }
            let excess_u16 = u16::try_from(excess).unwrap_or(u16::MAX);
            let per_stack = {
                let values = self.caster_values(unit);
                let one = Laying::new(0, &values).with_stacks(1);
                Self::effect_stat(Ef::MARS_DAUNTLESS, &one).delta
            };
            self.apply_ability_stat_mod(
                unit,
                Mk::stacks_mod(
                    Ef::MARS_DAUNTLESS,
                    CoreDispel::No,
                    excess_u16,
                    u16::MAX,
                    per_stack,
                ),
                Some(unit),
                Ab::DAUNTLESS,
                None,
            );
        }
        self.recycle_entity_snapshot(carriers);
    }

    /// Lets `unit`, put down at `at` by a relocation, out of every Arena of Blood whose wall
    /// `at` lies outside.
    pub fn release_from_arenas(&mut self, unit: Entity, at: Vec2) {
        for arena in &mut self.mars.arenas {
            if !at.within(arena.center, arena.radius) {
                arena.trapped.retain(|&held| held != unit);
            }
        }
    }

    #[inline(never)]
    pub fn teardown_mars(&mut self, entity: Entity, full: bool) {
        self.remove_effect(entity, RemovalReason::Teardown, Ef::MARS_BULWARK_ACTIVE);
        for sp in &mut self.mars.spears {
            sp.skewered.retain(|&v| v != entity);
        }
        if full {
            let mut dropped = Vec::new();
            self.mars.spears.retain(|sp| {
                if sp.owner == entity {
                    dropped.push(sp.clone());
                    false
                } else {
                    true
                }
            });
            for sp in dropped {
                self.release_spear_skewered(&sp, false, sp.pos);
            }
            self.mars.arenas.retain(|a| a.owner != entity);
            self.remove_effect(entity, RemovalReason::Teardown, Ef::MARS_ARENA_REGEN);
        }
    }
}
