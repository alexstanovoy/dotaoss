//! Mars (`npc_dota_hero_mars`) abilities: Spear of Mars, God's Rebuke, Bulwark,
//! Dauntless (innate), and Arena of Blood.

use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, facing_gap, facing_towards,
    isqrt64, kind_def, move_towards, per_tick, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, Vec2,
};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    ArenaOfBlood, ArenaSpearCooldown, GroundZone, InstantAttackSpec, MAX_ARENAS,
    MAX_ARENAS_PER_OWNER, MAX_MARS_SPEARS, MarsSpear, Purpose, Push, PushPhase, RemovalReason,
    World,
};
use bota_core::heroes::mars::data::{
    MARS_ARENA_OF_BLOOD_V as ARENA_OF_BLOOD_V, MARS_BULWARK_V as BULWARK_V,
    MARS_DAUNTLESS_V as DAUNTLESS_V, MARS_GODS_REBUKE_V as GODS_REBUKE_V, MARS_SPEAR_V,
};

/// Half of God's Rebuke 140° cone in brads (`70 * 65536 / 360`).
const GODS_REBUKE_HALF_ANGLE_BRADS: u16 = 12_743;

/// Half of Bulwark 140° front shield arc in brads (`70 * 65536 / 360`).
pub(crate) const BULWARK_FRONT_HALF_BRADS: u16 = 12_743;

/// Half of Bulwark 240° side shield arc in brads (`120 * 65536 / 360`).
pub(crate) const BULWARK_SIDE_HALF_BRADS: u16 = 21_845;

/// Margin inside Arena of Blood wall radius used for clamping trapped enemies.
const ARENA_WALL_MARGIN: i32 = 24;

impl World {
    /// Whether `unit` currently has Mars's Bulwark active toggle enabled.
    pub(crate) fn is_bulwark_active(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::MARS_BULWARK_ACTIVE)
        })
    }

    /// Q — Spear of Mars: launches a linear projectile that damages enemies in its path,
    /// skewers up to `max_impale_targets` enemy heroes (1 base, 2 with Shard), and impales &
    /// stuns them if the spear hits a tree, cliff, building, or Arena of Blood wall. With Shard,
    /// leaves a burning slow trail along the spear's path.
    pub(crate) fn cast_mars_spear(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::MARS_SPEAR, target, Some(0))
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(bota_proto::Angle::default(), |t| t.facing);
        let dir = if to == from {
            point_ahead(Vec2::ZERO, fallback, Fixed::ONE)
        } else {
            let delta = to - from;
            let len = isqrt64(delta.length_squared()).max(1);
            Vec2 {
                x: Fixed {
                    raw: (i64::from(delta.x.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
                },
                y: Fixed {
                    raw: (i64::from(delta.y.raw) * i64::from(Fixed::ONE.raw) / len) as i32,
                },
            }
        };
        let damage = self.lv_int(caster, &MARS_SPEAR_V.damage, level);
        let speed = self.lv_int(caster, &MARS_SPEAR_V.spear_speed, level).max(1);
        let width = self.lv_int(caster, &MARS_SPEAR_V.spear_width, level);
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
        let shard_slow_pct = self
            .lv_int(caster, &MARS_SPEAR_V.shard_move_slow_pct, level)
            .clamp(0, 100) as i16;
        let shard_linger_ticks =
            self.lv_ticks(caster, &MARS_SPEAR_V.shard_debuff_linger_duration, level);
        let shard_interval = self
            .lv_ticks(caster, &MARS_SPEAR_V.shard_interval, level)
            .max(1) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.mars.spears.len() >= MAX_MARS_SPEARS {
            let evicted = self.mars.spears.remove(0);
            self.release_spear_skewered(&evicted, false, evicted.pos);
        }
        self.mars.spears.push(MarsSpear {
            owner: caster,
            team: side,
            pos: from,
            dir,
            distance_left: rules::units(range),
            speed_per_tick: per_tick(rules::units(speed)),
            width,
            vision_radius,
            damage,
            damage_amp_bp: amp,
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
        true
    }

    /// W — God's Rebuke: directional 140° cone instant critical strike with True Strike,
    /// bonus hero damage, knockback, and 40% movement slow.
    pub(crate) fn cast_gods_rebuke(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, to, _)) =
            self.validate_point_cast(caster, Ab::GODS_REBUKE, target, Some(0))
        else {
            return false;
        };
        let aim_facing = if to == from {
            self.transform
                .get(caster)
                .map_or(bota_proto::Angle::default(), |t| t.facing)
        } else {
            facing_towards(from, to)
        };
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = aim_facing;
        }
        self.strike_gods_rebuke(caster, level, from, aim_facing);
        true
    }

    fn strike_gods_rebuke(
        &mut self,
        caster: Entity,
        level: usize,
        from: Vec2,
        aim_facing: bota_proto::Angle,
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
        let slow_pct = self
            .lv_int(caster, &GODS_REBUKE_V.knockback_slow, level)
            .clamp(0, 100) as i16;
        let slow_ticks = self.lv_ticks(caster, &GODS_REBUKE_V.knockback_slow_duration, level);

        let mut victims = self.enemy_area_targets(caster, from, radius, true);
        victims.retain(|&unit| {
            self.pos(unit).is_some_and(|at| {
                at == from
                    || facing_gap(aim_facing, facing_towards(from, at))
                        <= GODS_REBUKE_HALF_ANGLE_BRADS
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
                bonus_flat_damage: hero_bonus,
                min_crit_pct: crit_mult as u16,
                reveal_attacker: true,
                ..InstantAttackSpec::with_procs(caster, victim)
            });
            if self.alive(victim) {
                self.apply_ability_stat_mod(
                    victim,
                    Mk::StatMod {
                        effect: Ef::MARS_GODS_REBUKE_SLOW,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -slow_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(caster),
                    Ab::GODS_REBUKE,
                    Some(slow_ticks),
                );
                if !self.blocks_instant_effect(victim, false) {
                    self.push_unit_away(caster, victim, Ab::GODS_REBUKE, from, kb_dist, kb_ticks);
                }
            }
        }
    }

    /// E — Bulwark active toggle: locks facing direction, disarms, slows by 18%, and redirects
    /// 70% of enemy ranged attack projectiles targeting nearby allies onto Mars.
    pub(crate) fn toggle_bulwark(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        if self.is_bulwark_active(caster) {
            self.remove_stat_modifiers_where(caster, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::MARS_BULWARK_ACTIVE
            });
            return true;
        }
        let slow_pct = self
            .lv_int(caster, &BULWARK_V.redirect_speed_penatly, level)
            .clamp(0, 100) as i16;
        self.apply_ability_stat_mod(
            caster,
            Mk::StatMod {
                effect: Ef::MARS_BULWARK_ACTIVE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -slow_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DISARMED,
            },
            Some(caster),
            Ab::BULWARK,
            None,
        );
        true
    }

    /// Checks if any allied hero with active Bulwark redirects an incoming enemy ranged attack
    /// projectile aimed at `target`. Returns the (possibly redirected) target entity.
    pub(crate) fn try_bulwark_redirect(&mut self, attacker: Entity, target: Entity) -> Entity {
        if !self.is_hero(target) || !self.foes(attacker, target) {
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
                    && !self.broken(e)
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
                let in_front = t.pos == attacker_pos
                    || facing_gap(t.facing, facing_towards(t.pos, attacker_pos))
                        <= BULWARK_FRONT_HALF_BRADS;
                if in_front && t.pos.within(target_pos, range) {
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
    pub(crate) fn cast_arena_of_blood(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, side)) =
            self.validate_point_cast(caster, Ab::ARENA_OF_BLOOD, target, None)
        else {
            return false;
        };
        let duration = self
            .lv_ticks(caster, &ARENA_OF_BLOOD_V.duration, level)
            .max(1);
        let radius = self.widened_of(caster, self.lv_int(caster, &ARENA_OF_BLOOD_V.radius, level));
        let spear_damage = self.lv_int(caster, &ARENA_OF_BLOOD_V.spear_damage, level);
        let formation = self
            .lv_ticks(caster, &ARENA_OF_BLOOD_V.formation_time, level)
            .min(u32::from(u16::MAX)) as u16;
        let wall_dist =
            rules::units(self.lv_int(caster, &ARENA_OF_BLOOD_V.spear_distance_from_wall, level));
        let spear_interval = self
            .lv_ticks(caster, &ARENA_OF_BLOOD_V.spear_attack_interval, level)
            .max(1) as u16;
        let hp_regen = self.lv_int(caster, &ARENA_OF_BLOOD_V.health_regen, level);
        let health_regen_tenths = (hp_regen * 10).clamp(0, i32::from(i16::MAX)) as i16;
        let scepter = self.has_scepter(caster);
        let kill_buff_ticks =
            self.lv_ticks(caster, &ARENA_OF_BLOOD_V.arena_kill_buff_duration, level);
        let kill_buff_dmg_pct = self
            .lv_int(caster, &ARENA_OF_BLOOD_V.arena_kill_buff_damage_pct, level)
            .clamp(0, 500) as i16;
        let kill_buff_heal_pct = self
            .lv_int(caster, &ARENA_OF_BLOOD_V.arena_kill_buff_heal_pct, level)
            .clamp(0, 500) as i16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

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
        if self.mars.arenas.len() >= MAX_ARENAS {
            self.mars.arenas.remove(0);
        }
        self.mars.arenas.push(ArenaOfBlood {
            owner: caster,
            team: side,
            center: to,
            radius,
            formation_left: formation,
            remaining_ticks: duration,
            spear_damage,
            spear_amp_bp: amp,
            spear_wall_dist: wall_dist,
            spear_interval,
            health_regen_tenths,
            scepter,
            kill_buff_ticks,
            kill_buff_dmg_pct,
            kill_buff_heal_pct,
            trapped: Vec::new(),
            spear_cooldowns: Vec::new(),
        });
        true
    }

    /// Per-tick Mars update: advances Spear of Mars projectiles, ticks Arena of Blood timers &
    /// L25 regen aura, and updates Dauntless innate HP regen.
    pub(crate) fn tick_mars(&mut self) {
        self.tick_mars_spears();
        self.tick_mars_arenas();
        self.tick_mars_dauntless();
    }

    fn tick_mars_spears(&mut self) {
        if self.mars.spears.is_empty() {
            return;
        }
        let spears = std::mem::take(&mut self.mars.spears);
        let mut kept = Vec::with_capacity(spears.len());
        for mut sp in spears {
            if sp.distance_left <= Fixed::ZERO {
                self.release_spear_skewered(&sp, false, sp.pos);
                continue;
            }
            let prev = sp.pos;
            let step = sp.speed_per_tick.min(sp.distance_left).max(Fixed::EPSILON);
            let next = bota_core::clamp_to_map(Vec2 {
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
            sp.distance_left = (sp.distance_left - step).max(Fixed::ZERO);

            let vis_r = self.widened_of(sp.owner, sp.vision_radius).to_int();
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
                    let burn = Mk::StatMod {
                        effect: Ef::MARS_SPEAR_BURN,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -sp.shard_slow_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    };
                    self.spawn_ground_zone(GroundZone {
                        owner: sp.owner,
                        team: sp.team,
                        ability: Ab::MARS_SPEAR,
                        center: next,
                        radius: sp.shard_trail_radius,
                        remaining_ticks: sp.shard_trail_ticks,
                        interval_ticks: sp.shard_interval,
                        next_tick_in: 1,
                        damage: pulse_dmg,
                        damage_kind: Dk::Magical,
                        damage_amp_bp: sp.damage_amp_bp,
                        is_heal: false,
                        affect_enemies: true,
                        affect_allies: false,
                        pierces_bkb: false,
                        heroes_only: false,
                        modifier: Some(burn),
                        modifier_ticks: sp.shard_linger_ticks,
                        vision_radius: 0,
                    });
                }
            }

            let reach = self.widened_of(sp.owner, sp.width);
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
                self.push_spell_hit(
                    Some(sp.owner),
                    Ab::MARS_SPEAR,
                    other,
                    sp.damage,
                    Dk::Magical,
                    sp.damage_amp_bp,
                );
                if self.blocks_instant_effect(other, false) || !self.alive(other) {
                    continue;
                }
                if self.is_non_illusion_hero(other)
                    && sp.skewered.len() < usize::from(sp.max_impale)
                {
                    sp.skewered.push(other);
                    self.apply_ability_mod(
                        other,
                        Mk::StatMod {
                            effect: Ef::MARS_SPEAR_IMPALE,
                            dispel: CoreDispel::No,
                            stackable: false,
                            delta: StatDelta::ZERO,
                            flags: ModFlags::STUNNED,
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
            for &v in &sp.skewered {
                if let Some(t) = self.transform.get_mut(v) {
                    t.pos = next;
                }
                self.forget_walk(v);
            }

            if !sp.skewered.is_empty() && self.spear_hits_obstacle(&sp, prev, next) {
                // Pinned against the obstacle, at the last tip short of it.
                self.release_spear_skewered(&sp, true, prev);
                continue;
            }
            if sp.distance_left <= Fixed::ZERO {
                self.release_spear_skewered(&sp, false, next);
                continue;
            }
            kept.push(sp);
        }
        self.mars.spears = kept;
    }

    fn spear_hits_obstacle(&self, _sp: &MarsSpear, prev: Vec2, next: Vec2) -> bool {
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
        for arena in &self.mars.arenas {
            if arena.formation_left > 0 {
                continue;
            }
            let r_in = (arena.radius - rules::units(ARENA_WALL_MARGIN)).max(Fixed::ONE);
            let was_in = prev.within(arena.center, arena.radius);
            let now_at_wall = !next.within(arena.center, r_in);
            if was_in && now_at_wall {
                return true;
            }
        }
        false
    }

    /// Lets the skewered go at `at`, each settled on ground it can stand on.
    fn release_spear_skewered(&mut self, sp: &MarsSpear, impale: bool, at: Vec2) {
        for &v in &sp.skewered {
            self.remove_modifiers_where(v, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::MARS_SPEAR_IMPALE && h.source == Some(sp.owner)
            });
            if self.alive(v) {
                self.land_forced_move(v, at);
            }
            if impale && self.alive(v) {
                self.apply_ability_mod(
                    v,
                    Mk::StatMod {
                        effect: Ef::MARS_SPEAR_STUN,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(sp.owner),
                    Ab::MARS_SPEAR,
                    Some(sp.stun_ticks),
                );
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
                    // Snapshot enemies inside the newly formed Arena.
                    arena.trapped = self
                        .entities
                        .iter()
                        .filter(|&e| {
                            self.valid_area_enemy(arena.team, e, true)
                                && self
                                    .pos(e)
                                    .is_some_and(|p| p.within(arena.center, arena.radius))
                        })
                        .collect();
                }
                kept.push(arena);
                continue;
            }
            if arena.remaining_ticks == 0 {
                continue;
            }
            arena.remaining_ticks -= 1;
            if arena.health_regen_tenths > 0 {
                for e in self.entities.iter() {
                    if self.alive(e)
                        && self.team.get(e) == Some(&arena.team)
                        && self.is_hero(e)
                        && self
                            .pos(e)
                            .is_some_and(|p| p.within(arena.center, arena.radius))
                    {
                        regen_recipients.push((e, arena.owner, arena.health_regen_tenths));
                    }
                }
            }
            if arena.remaining_ticks > 0 {
                kept.push(arena);
            }
        }
        self.mars.arenas = kept;

        for (ally, owner, regen_tenths) in regen_recipients {
            self.apply_ability_mod(
                ally,
                Mk::StatMod {
                    effect: Ef::MARS_ARENA_REGEN,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta {
                        hp_regen_tenths: regen_tenths,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(owner),
                Ab::ARENA_OF_BLOOD,
                Some(2),
            );
        }
    }

    /// Enforces Arena of Blood dynamic wall containment (both inside->outside and outside->inside,
    /// including units entering post-formation or whose BKB expires inside) and inner wall spear
    /// knockback + damage. Called every tick in `step_movement` right after `walk_bodies` / `push_apart`.
    pub(crate) fn enforce_arena_of_blood(&mut self) {
        if self.mars.arenas.is_empty() {
            return;
        }
        let mut arenas = std::mem::take(&mut self.mars.arenas);
        let mut spear_hits: Vec<(Entity, Entity, i32, i32, Vec2)> = Vec::new();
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
                            t.pos = cur;
                        }
                    }
                    next_trapped.push(e);
                    if !cur.within(arena.center, spear_thresh) {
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
                            let pushed = move_towards(cur, arena.center, rules::units(100));
                            spear_hits.push((
                                arena.owner,
                                e,
                                arena.spear_damage,
                                arena.spear_amp_bp,
                                pushed,
                            ));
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
                        t.pos = blocked_pos;
                    }
                }
            }
            arena.trapped = next_trapped;
        }
        self.recycle_entity_snapshot(candidates);
        self.mars.arenas = arenas;
        for (owner, victim, dmg, amp, pushed) in spear_hits {
            if let Some(t) = self.transform.get_mut(victim) {
                t.pos = pushed;
            }
            self.push_spell_hit(
                Some(owner),
                Ab::ARENA_OF_BLOOD,
                victim,
                dmg,
                Dk::Magical,
                amp,
            );
        }
    }

    /// Destroys enemy ranged attack projectiles whose per-tick movement segment crosses an active
    /// formed Arena of Blood wall perimeter (outside->inside, inside->outside, or chord).
    pub(crate) fn block_arena_projectiles(&mut self) {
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
                self.projectile.remove(missile);
                self.discard(missile);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Aghanim's Scepter Arena of Blood: when an enemy hero dies inside an active formed Arena,
    /// restores 35% max HP and max Mana to Mars and allied heroes inside and grants them a
    /// stacking 20s +45% attack damage buff.
    pub(crate) fn on_unit_death_mars(&mut self, fall: &crate::game::FallenBody) {
        if !self.is_primary_hero(fall.root) {
            return;
        }
        let fallen = fall.body;
        let (Some(fpos), Some(fteam)) = (self.pos(fallen), self.team.get(fallen).copied()) else {
            return;
        };
        let mut grants: Vec<(Entity, Entity, u32, i16, i16)> = Vec::new();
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
                            arena.kill_buff_dmg_pct,
                            arena.kill_buff_heal_pct,
                        ));
                    }
                }
            }
        }
        for (ally, owner, ticks, dmg_pct, heal_pct) in grants {
            self.grant_arena_kill_buff(ally, owner, ticks, (dmg_pct, heal_pct));
        }
    }

    /// Scepter Arena of Blood's reward for an enemy hero dying inside: `heal_pct` of `ally`'s
    /// health and mana, and the stacking `dmg_pct` attack damage buff.
    fn grant_arena_kill_buff(
        &mut self,
        ally: Entity,
        owner: Entity,
        ticks: u32,
        (dmg_pct, heal_pct): (i16, i16),
    ) {
        if heal_pct > 0
            && let Some(st) = self.stats.get(ally).copied()
        {
            let hp_restore = Fixed {
                raw: (i64::from(st.max_hp.raw) * i64::from(heal_pct) / 100) as i32,
            };
            let healed = super::restoration::heal_from(
                Some(owner),
                ally,
                hp_restore,
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (owner, Inflictor::Ability(Ab::ARENA_OF_BLOOD)),
                    ally,
                    healed.to_int(),
                    0,
                );
            }
            let mana_restore = Fixed {
                raw: (i64::from(st.max_mana.raw) * i64::from(heal_pct) / 100) as i32,
            };
            if let Some(pool) = self.mana.get_mut(ally) {
                pool.restore(mana_restore, st.max_mana);
            }
        }
        self.apply_ability_stat_mod(
            ally,
            Mk::StatMod {
                effect: Ef::MARS_ARENA_KILL_BUFF,
                dispel: CoreDispel::Basic,
                stackable: true,
                delta: StatDelta {
                    damage_pct: dmg_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(owner),
            Ab::ARENA_OF_BLOOD,
            Some(ticks),
        );
    }

    /// Innate — Dauntless: grants bonus HP regeneration when outnumbered by enemy heroes within
    /// 900 radius (`health_regen_per_enemy`% bonus regen per excess enemy hero). Suspended while Broken.
    fn tick_mars_dauntless(&mut self) {
        let carriers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                self.alive(e) && !self.wears_illusion(e) && self.carried_level(e, Ab::DAUNTLESS) > 0
            })
            .collect();
        for unit in carriers {
            if self.broken(unit) {
                self.remove_stat_modifiers_where(unit, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::MARS_DAUNTLESS
                });
                continue;
            }
            let Some(pos) = self.pos(unit) else {
                continue;
            };
            let radius = self.lv_int(unit, &DAUNTLESS_V.radius, 0);
            let enemies = self
                .enemy_area_targets(unit, pos, radius, true)
                .into_iter()
                .filter(|&e| self.is_non_illusion_hero(e))
                .count();
            let allies = self
                .allies_in_radius(unit, pos, radius, true)
                .into_iter()
                .filter(|&e| self.is_non_illusion_hero(e))
                .count();
            let excess = enemies.saturating_sub(allies);
            if excess == 0 {
                self.remove_stat_modifiers_where(unit, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::MARS_DAUNTLESS
                });
                continue;
            }
            self.apply_dauntless_regen(unit, excess);
        }
    }

    fn apply_dauntless_regen(&mut self, unit: Entity, excess: usize) {
        let pct_per_enemy = self.lv_int(unit, &DAUNTLESS_V.health_regen_per_enemy, 0);
        let cur_dauntless = self
            .modifiers
            .get(unit)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::StatMod {
                        effect: Ef::MARS_DAUNTLESS,
                        delta,
                        ..
                    } => Some(i32::from(delta.hp_regen_tenths)),
                    _ => None,
                })
            })
            .unwrap_or(0);
        let total_regen_tenths = self.stats.get(unit).map_or(0, |s| {
            ((i64::from(s.hp_regen.raw) * i64::from(rules::TICKS_PER_SECOND) * 10)
                >> Fixed::FRAC_BITS) as i32
        });
        let base_tenths = (total_regen_tenths - cur_dauntless).max(10);
        let bonus_tenths = (i64::from(base_tenths) * i64::from(pct_per_enemy) * excess as i64 / 100)
            .clamp(1, i64::from(i16::MAX)) as i16;
        self.apply_ability_stat_mod(
            unit,
            Mk::StatMod {
                effect: Ef::MARS_DAUNTLESS,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    hp_regen_tenths: bonus_tenths,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(unit),
            Ab::DAUNTLESS,
            None,
        );
    }

    pub(crate) fn push_unit_away(
        &mut self,
        source: Entity,
        victim: Entity,
        ability: Ab,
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
            self.transform
                .get(source)
                .map_or(bota_proto::Angle::default(), |t| t.facing)
        } else {
            facing_towards(from, vpos)
        };
        let distance = distance * self.solid_core_knockback_scale_pct(victim) / 100;
        if distance <= 0 {
            return;
        }
        let aim = bota_core::clamp_to_map(point_ahead(vpos, facing, rules::units(distance)));
        let speed = rules::units(
            (i64::from(distance) * i64::from(rules::TICKS_PER_SECOND) / i64::from(duration_ticks))
                .max(1) as i32,
        );
        let _ = self.start_forced_motion(
            victim,
            Push {
                source,
                inflictor: Inflictor::Ability(ability),
                team: self.team.get(source).copied().unwrap_or(Team::Neutral),
                aim,
                speed,
                clear: vpos,
                effect: None,
                phase: PushPhase::Ground,
                kind: if ability == Ab::GODS_REBUKE {
                    crate::game::PushKind::Displace
                } else {
                    crate::game::PushKind::Carry
                },
            },
        );
    }

    /// Lets `unit`, put down at `at` by a relocation, out of every Arena of Blood whose wall
    /// `at` lies outside.
    pub(crate) fn release_from_arenas(&mut self, unit: Entity, at: Vec2) {
        for arena in &mut self.mars.arenas {
            if !at.within(arena.center, arena.radius) {
                arena.trapped.retain(|&held| held != unit);
            }
        }
    }

    pub(crate) fn teardown_mars(&mut self, entity: Entity, full: bool) {
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::MARS_BULWARK_ACTIVE
        });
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
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::MARS_ARENA_REGEN
            });
        }
    }
}
