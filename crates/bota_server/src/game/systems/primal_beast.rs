//! Primal Beast (`npc_dota_hero_primal_beast`) abilities: Colossal (innate),
//! Onslaught & Release, Trample, Uproar (with Scepter breaking waves), Rock Throw (Shard),
//! and Pulverize.

use bota_core::heroes::primal_beast::{
    COLOSSAL_DATA, ONSLAUGHT_DATA, PULVERIZE_DATA, ROCK_THROW_DATA, TRAMPLE_DATA, UPROAR_DATA,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, facing_towards,
    isqrt64, per_tick, point_ahead, rules,
};
use bota_proto::{AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Target, Vec2};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    CooldownAdjust, LinearWave, MAX_ONSLAUGHTS, MAX_PULVERIZES, MAX_ROCK_THROWS, MAX_TRAMPLES,
    MAX_UPROAR_WAVES, OnslaughtPhase, OnslaughtState, PulverizeChannel, RemovalReason,
    RockThrowFlight, TrampleState, UproarScepterWave, World, level_of, plain,
};

fn unit_dir(from: Vec2, to: Vec2, facing: Angle) -> Vec2 {
    if to == from {
        return point_ahead(Vec2::ZERO, facing, Fixed::ONE);
    }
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
}

impl World {
    /// Whether `entity` is currently winding up or rushing with Onslaught.
    pub(crate) fn is_onslaught_active(&self, entity: Entity) -> bool {
        self.primal_beast
            .onslaughts
            .iter()
            .any(|o| o.caster == entity)
    }

    fn settle_onslaught_landing(&mut self, caster: Entity) {
        if let Some(pos) = self.pos(caster) {
            let landed = self.resolve_landing_for(caster, pos).at;
            if let Some(t) = self.transform.get_mut(caster) {
                t.pos = landed;
            }
            self.forget_walk(caster);
        }
    }

    /// Q — Onslaught: channels charge-up up to `chargeup_time`, then rushes forward destroying
    /// trees, dealing Physical damage, knocking back, and stunning enemies along the path.
    pub(crate) fn cast_onslaught(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, side)) =
            self.validate_point_cast(caster, Ab::ONSLAUGHT, target, Some(0))
        else {
            return false;
        };
        if self.rooted(caster) || self.leashed(caster) {
            return false;
        }
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let aim_facing = if to == from {
            fallback
        } else {
            facing_towards(from, to)
        };
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = aim_facing;
        }
        let dir = unit_dir(from, to, aim_facing);
        let max_windup = self
            .ab_ticks(caster, ONSLAUGHT_DATA, "chargeup_time", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let max_charge = self
            .ab_ticks(caster, ONSLAUGHT_DATA, "max_charge_time", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let speed = self
            .ab_int(caster, ONSLAUGHT_DATA, "charge_speed", level)
            .max(1);
        let kb_radius = self.ab_int(caster, ONSLAUGHT_DATA, "knockback_radius", level);
        let kb_dist = self.ab_int(caster, ONSLAUGHT_DATA, "knockback_distance", level);
        let kb_ticks = self
            .ab_ticks(caster, ONSLAUGHT_DATA, "knockback_duration", level)
            .max(1);
        let damage = self.ab_int(caster, ONSLAUGHT_DATA, "knockback_damage", level);
        let stun_ticks = self
            .ab_ticks(caster, ONSLAUGHT_DATA, "stun_duration", level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Physical);

        self.begin_onslaught_windup(caster, max_windup);
        self.primal_beast.onslaughts.push(OnslaughtState {
            caster,
            team: side,
            level: level as u8,
            phase: OnslaughtPhase::Windup,
            dir,
            elapsed_ticks: 0,
            max_windup_ticks: max_windup,
            max_charge_ticks: max_charge,
            speed_per_tick: per_tick(rules::units(speed)),
            distance_left: Fixed::ZERO,
            knockback_radius: kb_radius,
            knockback_dist: kb_dist,
            knockback_ticks: kb_ticks,
            damage,
            damage_amp_bp: amp,
            stun_ticks,
            hit: Vec::new(),
        });
        true
    }

    fn begin_onslaught_windup(&mut self, caster: Entity, max_windup: u16) {
        self.end_onslaught_of(caster);
        if self.primal_beast.onslaughts.len() >= MAX_ONSLAUGHTS {
            let evicted = self.primal_beast.onslaughts.remove(0);
            self.clear_onslaught_mods(evicted.caster);
        }
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::ONSLAUGHT_WINDUP,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::DISARMED,
            },
            Some(caster),
            Ab::ONSLAUGHT,
            Some(u32::from(max_windup) + 2),
        );
        self.forget_walk(caster);
        self.refresh_stats_of(caster);
    }

    /// F — Onslaught Release (`primal_beast_onslaught_release`): launches the rush early during
    /// windup, or stops an active rush.
    pub(crate) fn cast_onslaught_release(&mut self, caster: Entity) -> bool {
        let Some(idx) = self
            .primal_beast
            .onslaughts
            .iter()
            .position(|o| o.caster == caster)
        else {
            return false;
        };
        let phase = self.primal_beast.onslaughts[idx].phase;
        match phase {
            OnslaughtPhase::Windup => {
                self.launch_onslaught_rush(idx);
                true
            }
            OnslaughtPhase::Rush => {
                let removed = self.primal_beast.onslaughts.remove(idx);
                self.settle_onslaught_landing(removed.caster);
                self.clear_onslaught_mods(removed.caster);
                true
            }
        }
    }

    fn launch_onslaught_rush(&mut self, idx: usize) {
        let (caster, lvl, elapsed, max_charge) = {
            let o = &self.primal_beast.onslaughts[idx];
            (
                o.caster,
                usize::from(o.level),
                o.elapsed_ticks,
                o.max_charge_ticks,
            )
        };
        let base_power_bp =
            ((i64::from(self.ab_fixed(caster, ONSLAUGHT_DATA, "base_power", lvl).raw) * 10_000)
                >> Fixed::FRAC_BITS)
                .clamp(500, 10_000) as i32;
        let frac_bp = ((i64::from(elapsed) * 10_000) / i64::from(max_charge.max(1)))
            .clamp(i64::from(base_power_bp), 10_000) as i32;
        let max_dist = self.ab_int(caster, ONSLAUGHT_DATA, "max_distance", lvl);
        let dist = ((i64::from(max_dist) * i64::from(frac_bp)) / 10_000).max(1) as i32;

        let o = &mut self.primal_beast.onslaughts[idx];
        o.phase = OnslaughtPhase::Rush;
        o.distance_left = rules::units(dist);
        o.damage = ((i64::from(o.damage) * i64::from(frac_bp)) / 10_000).max(1) as i32;
        o.stun_ticks = ((i64::from(o.stun_ticks) * i64::from(frac_bp)) / 10_000).max(1) as u32;

        self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::ONSLAUGHT_WINDUP
        });
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::ONSLAUGHT_RUSH,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::DISARMED.and(ModFlags::PHASED),
            },
            Some(caster),
            Ab::ONSLAUGHT,
            None,
        );
        self.refresh_stats_of(caster);
    }

    fn end_onslaught_of(&mut self, caster: Entity) {
        self.primal_beast.onslaughts.retain(|o| o.caster != caster);
        self.clear_onslaught_mods(caster);
    }

    fn clear_onslaught_mods(&mut self, caster: Entity) {
        self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::ONSLAUGHT_WINDUP | Ef::ONSLAUGHT_RUSH
            )
        });
        self.refresh_stats_of(caster);
    }

    /// W — Trample: disarms Primal Beast and deals AoE Magical damage every `step_distance`
    /// traveled (scaling with attack damage + Colossal L25 talent).
    pub(crate) fn cast_trample(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(pos) = self.pos(caster) else {
            return false;
        };
        let dur = self
            .ab_ticks(caster, TRAMPLE_DATA, "duration", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let bonus_mr = self
            .ab_int(caster, TRAMPLE_DATA, "bonus_magic_resistance", level)
            .clamp(0, 100) as i16;
        let unslowable = self.ab_int(caster, TRAMPLE_DATA, "unslowable", level) > 0;
        let mut flags = ModFlags::DISARMED.and(ModFlags::PHASED);
        if unslowable {
            flags = flags.and(ModFlags::UNSLOWABLE);
        }
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::TRAMPLE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: bonus_mr,
                    ..StatDelta::ZERO
                },
                flags,
            },
            Some(caster),
            Ab::TRAMPLE,
            Some(u32::from(dur)),
        );
        self.refresh_stats_of(caster);

        self.primal_beast.tramples.retain(|t| t.caster != caster);
        if self.primal_beast.tramples.len() >= MAX_TRAMPLES {
            self.primal_beast.tramples.remove(0);
        }
        self.primal_beast.tramples.push(TrampleState {
            caster,
            level: level as u8,
            last_pos: pos,
            distance_accum: Fixed::ZERO,
            remaining_ticks: dur,
        });
        true
    }

    /// E — Uproar active roar: consumes accumulated Uproar stacks for bonus attack damage, armor,
    /// AoE enemy slow, optional L20 basic dispel, and Scepter breaking projectile waves.
    pub(crate) fn cast_uproar(&mut self, caster: Entity, level: usize) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let stacks = self.uproar_stacks(caster);
        if stacks == 0 {
            return None;
        }
        self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::UPROAR_STACKS
        });

        let should_dispel = self.ab_int(caster, UPROAR_DATA, "should_dispell", level) > 0;
        if should_dispel {
            self.dispel(
                caster,
                crate::game::Dispel::Debuffs,
                crate::game::DispelPower::Basic,
            );
        }

        let dmg_per = self.ab_int(caster, UPROAR_DATA, "bonus_damage_per_stack", level);
        let armor_per = self.ab_int(caster, UPROAR_DATA, "roared_bonus_armor", level);
        let roar_ticks = self
            .ab_ticks(caster, UPROAR_DATA, "roar_duration", level)
            .max(1);

        let total_dmg = (i32::from(stacks) * dmg_per).clamp(0, i32::from(i16::MAX)) as i16;
        let total_armor_tenths =
            (i32::from(stacks) * armor_per * 10).clamp(0, i32::from(i16::MAX)) as i16;

        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::UPROAR_ROAR,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    damage: total_dmg,
                    armor_tenths: total_armor_tenths,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::UPROAR,
            Some(roar_ticks),
        );
        self.refresh_stats_of(caster);

        self.slow_with_uproar(caster, level, stacks);

        self.schedule_uproar_waves(caster, level, stacks);

        Some(CooldownAdjust::Set(roar_ticks))
    }

    fn slow_with_uproar(&mut self, caster: Entity, level: usize, stacks: u16) {
        let slow_per = self.ab_int(caster, UPROAR_DATA, "move_slow_per_stack", level);
        let slow_ticks = self
            .ab_ticks(caster, UPROAR_DATA, "slow_duration", level)
            .max(1);
        let radius = self.ab_int(caster, UPROAR_DATA, "radius", level);
        let total_slow = (i32::from(stacks) * slow_per).clamp(0, 100) as i16;

        if let Some(pos) = self.pos(caster) {
            let victims = self.enemy_area_targets(caster, pos, radius, true);
            for victim in victims {
                if !self.is_debuff_immune(victim) {
                    self.apply_ability_mod(
                        victim,
                        Mk::StatMod {
                            effect: Ef::UPROAR_SLOW,
                            dispel: CoreDispel::Basic,
                            stackable: false,
                            delta: StatDelta {
                                move_speed_pct: -total_slow,
                                ..StatDelta::ZERO
                            },
                            flags: ModFlags::NONE,
                        },
                        Some(caster),
                        Ab::UPROAR,
                        Some(slow_ticks),
                    );
                    self.refresh_stats_of(victim);
                }
            }
        }
    }

    fn schedule_uproar_waves(&mut self, caster: Entity, level: usize, stacks: u16) {
        // Scepter: schedules radial waves of breaking projectiles.
        let waves = self.ab_int(caster, UPROAR_DATA, "projectile_waves", level);
        let per_stack = self.ab_int(caster, UPROAR_DATA, "projectiles_per_stack", level);
        if waves > 0 && per_stack > 0 {
            let team = self
                .team
                .get(caster)
                .copied()
                .unwrap_or(bota_proto::Team::Radiant);
            let distance = self.ab_aoe(caster, UPROAR_DATA, "projectile_distance", level);
            let width = self.ab_int(caster, UPROAR_DATA, "projectile_width", level);
            let speed = self
                .ab_int(caster, UPROAR_DATA, "projectile_speed", level)
                .max(1);
            let damage = self.ab_int(caster, UPROAR_DATA, "projectile_damage", level);
            let delay = self
                .ab_ticks(caster, UPROAR_DATA, "split_delay", level)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let break_ticks = self
                .ab_ticks(caster, UPROAR_DATA, "projectile_break_duration", level)
                .max(1);
            let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

            if self.primal_beast.uproar_waves.len() >= MAX_UPROAR_WAVES {
                self.primal_beast.uproar_waves.remove(0);
            }
            self.primal_beast.uproar_waves.push(UproarScepterWave {
                owner: caster,
                team,
                stacks: stacks.min(u16::from(u8::MAX)) as u8,
                waves_left: waves.clamp(1, 8) as u8,
                next_wave_in: 1,
                delay_ticks: delay,
                projectiles_per_stack: per_stack.clamp(1, 6) as u8,
                distance,
                width,
                speed,
                damage,
                damage_amp_bp: amp,
                break_ticks,
            });
        }
    }

    fn uproar_stacks(&self, unit: Entity) -> u16 {
        self.modifiers
            .get(unit)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::UPROAR_STACKS,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            })
            .unwrap_or(0)
    }

    /// Passive Uproar stack accumulation when taking hero damage >= `damage_limit`.
    pub(crate) fn on_damage_primal_beast(&mut self, felt: &[crate::game::Landed]) {
        for hit in felt {
            if hit.amount <= 0 || hit.removal {
                continue;
            }
            let target = hit.target;
            let Some(attacker) = hit.source else {
                continue;
            };
            if attacker == target
                || !self.alive(target)
                || self.wears_illusion(target)
                || self.broken(target)
                || !self.is_hero(attacker)
            {
                continue;
            }
            let lvl = self.carried_level(target, Ab::UPROAR);
            if lvl == 0 {
                continue;
            }
            let idx = usize::from(lvl - 1);
            let limit = self.ab_int(target, UPROAR_DATA, "damage_limit", idx);
            if hit.amount < limit {
                continue;
            }
            let max_stacks = self
                .ab_int(target, UPROAR_DATA, "stack_limit", idx)
                .clamp(1, 20) as u16;
            let dur = self
                .ab_ticks(target, UPROAR_DATA, "stack_duration", idx)
                .max(1);
            let cur = self.uproar_stacks(target);
            let next = (cur + 1).min(max_stacks);
            self.remove_modifiers_where(target, RemovalReason::Replaced, |h| {
                h.kind.effect_id() == Ef::UPROAR_STACKS
            });
            self.apply_ability_mod(
                target,
                Mk::Stacks {
                    effect: Ef::UPROAR_STACKS,
                    dispel: CoreDispel::No,
                    stacks: next,
                    max_stacks,
                    per_stack: StatDelta::ZERO,
                },
                Some(target),
                Ab::UPROAR,
                Some(dur),
            );
        }
    }

    /// D — Rock Throw (Shard): throws boulder to target point (min range 550, max 1800) dealing
    /// Physical AoE damage (`base_damage + str * damage_str_pct%`) + Stun, then splits into 2
    /// secondary rock fragments.
    pub(crate) fn cast_rock_throw(&mut self, caster: Entity, target: Target) -> bool {
        let Some((from, to, side)) = self.validate_point_cast(caster, Ab::ROCK_THROW, target, None)
        else {
            return false;
        };
        let min_range = self.ab_int(caster, ROCK_THROW_DATA, "min_range", 0);
        let dist_sq = from.distance_squared(to);
        let min_fixed = rules::units(min_range);
        if dist_sq < min_fixed.squared_raw() {
            return false;
        }
        let max_range = ROCK_THROW_DATA.cast_range.first().copied().unwrap_or(1800);
        let dist_units = (isqrt64(dist_sq) / i64::from(Fixed::ONE.raw)) as i32;
        let min_t = self.ab_ticks(caster, ROCK_THROW_DATA, "min_travel_time", 0);
        let max_t = self.ab_ticks(caster, ROCK_THROW_DATA, "max_travel_time", 0);
        let span = (max_range - min_range).max(1);
        let frac_num = (dist_units - min_range).clamp(0, span);
        let travel_ticks = (min_t
            + ((i64::from(max_t.saturating_sub(min_t)) * i64::from(frac_num)) / i64::from(span))
                as u32)
            .clamp(1, u32::from(u16::MAX)) as u16;

        let base_dmg = self.ab_int(caster, ROCK_THROW_DATA, "base_damage", 0);
        let str_pct = self.ab_int(caster, ROCK_THROW_DATA, "damage_str_pct", 0);
        let caster_str = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attributes.strength.to_int());
        let damage = base_dmg + (caster_str * str_pct) / 100;
        let radius = self.ab_int(caster, ROCK_THROW_DATA, "impact_radius", 0);
        let stun_ticks = self
            .ab_ticks(caster, ROCK_THROW_DATA, "stun_duration", 0)
            .max(1);
        let frag_dist = self.ab_int(caster, ROCK_THROW_DATA, "fragment_impact_distance", 0);
        let frag_radius = self.ab_int(caster, ROCK_THROW_DATA, "fragment_impact_radius", 0);
        let bounce_ticks = self
            .ab_ticks(caster, ROCK_THROW_DATA, "bounce_travel_time", 0)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Physical);

        if self.primal_beast.rocks.len() >= MAX_ROCK_THROWS {
            self.primal_beast.rocks.remove(0);
        }
        self.primal_beast.rocks.push(RockThrowFlight {
            owner: caster,
            team: side,
            origin: from,
            target: clamp_to_map(to),
            ticks_left: travel_ticks,
            radius,
            damage,
            damage_amp_bp: amp,
            stun_ticks,
            is_primary: true,
            fragment_dist: frag_dist,
            fragment_radius: frag_radius,
            bounce_ticks,
        });
        true
    }

    /// R — Pulverize channel start: grabs enemy unit (Linken's/Lotus, pierces BKB!) and slams
    /// them repeatedly for AoE Magical damage + mini-stuns + stacking bonus damage per hit.
    pub(crate) fn pulverize_start(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let level = level_of(self, caster, Ab::PULVERIZE);
        let victim = self
            .validate_unit_cast(caster, Ab::PULVERIZE, target, None, false)?
            .target;
        let dur = self
            .ability_duration(caster, Ab::PULVERIZE, (level + 1) as u8)
            .max(1);
        let interval = self
            .ab_ticks(caster, PULVERIZE_DATA, "interval", level)
            .clamp(1, u32::from(u16::MAX)) as u16;

        // When reflected by Lotus Orb, `reflect_ability_if_echo_shell` invokes `on_cast` directly
        // without starting an `ActionState::CastAbility` channel on the reflector. Apply a single
        // immediate slam + stun without pushing a leaked `PulverizeChannel` or disarming reflector.
        if self.item_wave_c.reflecting {
            self.grab_for_pulverize(caster, victim, u32::from(interval));
            self.refresh_stats_of(victim);
            self.pulverize_slam(caster, victim, level, 0);
            return plain(true);
        }

        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::PULVERIZE_SELF,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::DISARMED,
            },
            Some(caster),
            Ab::PULVERIZE,
            Some(dur + 2),
        );
        self.grab_for_pulverize(caster, victim, dur + 2);
        self.refresh_stats_of(caster);
        self.refresh_stats_of(victim);

        self.primal_beast.pulverizes.retain(|p| p.caster != caster);
        if self.primal_beast.pulverizes.len() >= MAX_PULVERIZES {
            let evicted = self.primal_beast.pulverizes.remove(0);
            self.clear_pulverize_mods(evicted.caster, evicted.victim);
        }
        self.primal_beast.pulverizes.push(PulverizeChannel {
            caster,
            victim,
            level: level as u8,
            interval_ticks: interval,
            next_slam_in: interval,
            slam_count: 0,
        });
        plain(true)
    }

    fn grab_for_pulverize(&mut self, caster: Entity, victim: Entity, ticks: u32) {
        self.apply_ability_mod(
            victim,
            Mk::StatMod {
                effect: Ef::PULVERIZE_TARGET,
                dispel: CoreDispel::Strong,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::STUNNED,
            },
            Some(caster),
            Ab::PULVERIZE,
            Some(ticks),
        );
        self.forget_walk(victim);
    }

    /// R — Pulverize per-tick channel hook: keeps victim grabbed and slams every `interval`.
    pub(crate) fn pulverize_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(idx) = self
            .primal_beast
            .pulverizes
            .iter()
            .position(|p| p.caster == caster)
        else {
            return false;
        };
        let victim = self.primal_beast.pulverizes[idx].victim;
        let still_held = self.alive(victim)
            && !self
                .stats
                .get(victim)
                .is_some_and(|s| s.out_of_world || s.invulnerable)
            && self.modifiers.get(victim).is_some_and(|m| {
                m.active()
                    .any(|h| h.kind.effect_id() == Ef::PULVERIZE_TARGET && h.source == Some(caster))
            });
        if !still_held {
            return false;
        }
        // Keep victim positioned directly in front of Primal Beast.
        if let Some(ct) = self.transform.get(caster).copied() {
            let front = clamp_to_map(point_ahead(ct.pos, ct.facing, rules::units(120)));
            if let Some(vt) = self.transform.get_mut(victim) {
                vt.pos = front;
            }
            self.forget_walk(victim);
        }
        let slam = {
            let p = &mut self.primal_beast.pulverizes[idx];
            if p.next_slam_in <= 1 {
                p.next_slam_in = p.interval_ticks;
                let count = p.slam_count;
                p.slam_count = p.slam_count.saturating_add(1);
                Some((usize::from(p.level), count))
            } else {
                p.next_slam_in -= 1;
                None
            }
        };
        if let Some((lvl, slam_count)) = slam {
            self.pulverize_slam(caster, victim, lvl, slam_count);
        }
        true
    }

    /// R — Pulverize end (cancel or complete): releases victim and clears modifiers.
    pub(crate) fn pulverize_end(&mut self, caster: Entity, _target: Target) {
        if let Some(idx) = self
            .primal_beast
            .pulverizes
            .iter()
            .position(|p| p.caster == caster)
        {
            let p = self.primal_beast.pulverizes.remove(idx);
            self.clear_pulverize_mods(p.caster, p.victim);
        }
    }

    fn clear_pulverize_mods(&mut self, caster: Entity, victim: Entity) {
        self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::PULVERIZE_SELF
        });
        self.remove_modifiers_where(victim, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::PULVERIZE_TARGET && h.source == Some(caster)
        });
        self.refresh_stats_of(caster);
        self.refresh_stats_of(victim);
    }

    fn pulverize_slam(&mut self, caster: Entity, victim: Entity, level: usize, slam_count: u8) {
        let Some(center) = self.pos(victim).or_else(|| self.pos(caster)) else {
            return;
        };
        let radius = self.ab_int(caster, PULVERIZE_DATA, "splash_radius", level);
        let base_dmg = self.ab_int(caster, PULVERIZE_DATA, "damage", level);
        let bonus_per = self.ab_int(caster, PULVERIZE_DATA, "bonus_damage_per_hit", level);
        let dmg = base_dmg + i32::from(slam_count) * bonus_per;
        let ministun = self
            .ab_ticks(caster, PULVERIZE_DATA, "ministun", level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let enemies = self.enemy_area_targets(caster, center, radius, true);
        for enemy in enemies {
            self.push_spell_hit(Some(caster), Ab::PULVERIZE, enemy, dmg, Dk::Magical, amp);
            if enemy != victim && self.alive(enemy) && !self.is_debuff_immune(enemy) {
                self.apply_ability_mod(
                    enemy,
                    Mk::Stunned,
                    Some(caster),
                    Ab::PULVERIZE,
                    Some(ministun),
                );
                self.refresh_stats_of(enemy);
            }
        }
    }

    /// Per-tick Primal Beast update: Onslaught, Trample, Uproar Scepter waves, Rock Throw, and
    /// Colossal innate.
    pub(crate) fn tick_primal_beast(&mut self) {
        self.tick_onslaughts();
        self.tick_tramples();
        self.tick_uproar_waves();
        self.tick_rock_throws();
        self.tick_colossal();
    }

    fn tick_onslaughts(&mut self) {
        if self.primal_beast.onslaughts.is_empty() {
            return;
        }
        let list = std::mem::take(&mut self.primal_beast.onslaughts);
        let mut kept = Vec::with_capacity(list.len());
        for mut o in list {
            if !self.alive(o.caster) || self.held(o.caster) || self.rooted(o.caster) {
                if o.phase == OnslaughtPhase::Rush {
                    self.settle_onslaught_landing(o.caster);
                }
                self.clear_onslaught_mods(o.caster);
                continue;
            }
            match o.phase {
                OnslaughtPhase::Windup => {
                    self.forget_walk(o.caster);
                    o.elapsed_ticks += 1;
                    let ready = o.elapsed_ticks >= o.max_windup_ticks;
                    let idx = kept.len();
                    kept.push(o);
                    if ready {
                        self.primal_beast.onslaughts = kept;
                        self.launch_onslaught_rush(idx);
                        kept = std::mem::take(&mut self.primal_beast.onslaughts);
                    }
                }
                OnslaughtPhase::Rush => {
                    if o.distance_left <= Fixed::ZERO {
                        self.clear_onslaught_mods(o.caster);
                        continue;
                    }
                    let Some(prev) = self.pos(o.caster) else {
                        self.clear_onslaught_mods(o.caster);
                        continue;
                    };
                    let step = o.speed_per_tick.min(o.distance_left).max(Fixed::EPSILON);
                    let next = clamp_to_map(Vec2 {
                        x: Fixed {
                            raw: prev.x.raw
                                + ((i64::from(o.dir.x.raw) * i64::from(step.raw))
                                    >> Fixed::FRAC_BITS) as i32,
                        },
                        y: Fixed {
                            raw: prev.y.raw
                                + ((i64::from(o.dir.y.raw) * i64::from(step.raw))
                                    >> Fixed::FRAC_BITS) as i32,
                        },
                    });
                    if let Some(t) = self.transform.get_mut(o.caster) {
                        t.pos = next;
                    }
                    self.moved(o.caster, prev, next);
                    o.distance_left = (o.distance_left - step).max(Fixed::ZERO);

                    let wide_r = self.widened_of(o.caster, o.knockback_radius).to_int();
                    self.fell_trees_along(prev, next, wide_r, o.caster);

                    self.hit_onslaught_targets(&mut o, next);
                    if o.distance_left <= Fixed::ZERO {
                        self.settle_onslaught_landing(o.caster);
                        self.clear_onslaught_mods(o.caster);
                    } else {
                        kept.push(o);
                    }
                }
            }
        }
        self.primal_beast.onslaughts = kept;
    }

    fn hit_onslaught_targets(&mut self, o: &mut OnslaughtState, next: Vec2) {
        let enemies = self.enemy_area_targets(o.caster, next, o.knockback_radius, true);
        for enemy in enemies {
            if o.hit.contains(&enemy) {
                continue;
            }
            o.hit.push(enemy);
            self.push_spell_hit(
                Some(o.caster),
                Ab::ONSLAUGHT,
                enemy,
                o.damage,
                Dk::Physical,
                o.damage_amp_bp,
            );
            if self.alive(enemy) && !self.is_debuff_immune(enemy) {
                self.apply_ability_mod(
                    enemy,
                    Mk::StatMod {
                        effect: Ef::STUNNED,
                        dispel: CoreDispel::Strong,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::STUNNED,
                    },
                    Some(o.caster),
                    Ab::ONSLAUGHT,
                    Some(o.stun_ticks),
                );
                self.refresh_stats_of(enemy);
                self.push_unit_away(
                    o.caster,
                    enemy,
                    Ab::ONSLAUGHT,
                    next,
                    o.knockback_dist,
                    o.knockback_ticks,
                );
            }
        }
    }

    fn tick_tramples(&mut self) {
        if self.primal_beast.tramples.is_empty() {
            return;
        }
        let tramples = std::mem::take(&mut self.primal_beast.tramples);
        let mut kept = Vec::with_capacity(tramples.len());
        for mut tr in tramples {
            if tr.remaining_ticks == 0 || !self.alive(tr.caster) {
                continue;
            }
            tr.remaining_ticks -= 1;
            let Some(pos) = self.pos(tr.caster) else {
                continue;
            };
            let d2 = (pos - tr.last_pos).length_squared();
            let moved = Fixed {
                raw: isqrt64(d2) as i32,
            };
            tr.last_pos = pos;
            // Trample is breakable (VPK 6989 `IsBreakable = 1`) and ignores single-tick teleport
            // jumps (> 400 units) so Blink/TP does not unleash an instant burst of stomps.
            let max_step = rules::units(400);
            if !self.broken(tr.caster) && moved <= max_step {
                tr.distance_accum += moved;

                let lvl = usize::from(tr.level);
                let step_dist = rules::units(
                    self.ab_int(tr.caster, TRAMPLE_DATA, "step_distance", lvl)
                        .max(1),
                );
                while tr.distance_accum >= step_dist {
                    tr.distance_accum -= step_dist;
                    self.trample_stomp(tr.caster, lvl, pos);
                }
            }
            if tr.remaining_ticks > 0 {
                kept.push(tr);
            }
        }
        self.primal_beast.tramples = kept;
    }

    fn trample_stomp(&mut self, caster: Entity, level: usize, pos: Vec2) {
        let radius = self.ab_int(caster, TRAMPLE_DATA, "effect_radius", level);
        let base_dmg = self.ab_int(caster, TRAMPLE_DATA, "base_damage", level);
        let atk_pct = self.ab_int(caster, TRAMPLE_DATA, "attack_damage", level);
        let total_atk = self.stats.get(caster).map_or(0, |s| s.damage.max(0));
        let colossal_bonus = if !self.broken(caster) && self.carried_level(caster, Ab::COLOSSAL) > 0
        {
            let bonus_per = self.ab_int(caster, COLOSSAL_DATA, "trample_bonus", 0);
            if bonus_per > 0 {
                let hp_thresh = self
                    .ab_int(caster, COLOSSAL_DATA, "hp_per_threshold", 0)
                    .max(1);
                let max_hp = self.stats.get(caster).map_or(0, |s| s.max_hp.to_int());
                (max_hp / hp_thresh) * bonus_per
            } else {
                0
            }
        } else {
            0
        };
        let dmg = base_dmg + (total_atk * atk_pct) / 100 + colossal_bonus;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        let enemies = self.enemy_area_targets(caster, pos, radius, true);
        for enemy in enemies {
            self.push_spell_hit(Some(caster), Ab::TRAMPLE, enemy, dmg, Dk::Magical, amp);
        }
    }

    fn tick_uproar_waves(&mut self) {
        if self.primal_beast.uproar_waves.is_empty() {
            return;
        }
        let waves = std::mem::take(&mut self.primal_beast.uproar_waves);
        let mut kept = Vec::with_capacity(waves.len());
        for mut w in waves {
            if w.waves_left == 0 || !self.alive(w.owner) {
                continue;
            }
            if w.next_wave_in <= 1 {
                if let Some(origin) = self.pos(w.owner) {
                    let count = usize::from(w.stacks) * usize::from(w.projectiles_per_stack);
                    let total_dist = rules::units(w.distance.max(1));
                    let break_mod = Mk::StatMod {
                        effect: Ef::UPROAR_BREAK,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::BROKEN,
                    };
                    for i in 0..count {
                        let brads = ((i as u32 * 65_536) / (count.max(1) as u32)) as u16;
                        let dir = point_ahead(Vec2::ZERO, Angle { brads }, Fixed::ONE);
                        self.spawn_linear_wave(LinearWave {
                            owner: w.owner,
                            team: w.team,
                            ability: Ab::UPROAR,
                            origin,
                            pos: origin,
                            dir,
                            speed_per_tick: per_tick(rules::units(w.speed)),
                            distance_left: total_dist,
                            start_radius: w.width,
                            end_radius: w.width,
                            total_distance: total_dist,
                            damage: w.damage,
                            damage_kind: Dk::Magical,
                            damage_amp_bp: w.damage_amp_bp,
                            pierces_bkb: false,
                            modifier: Some(break_mod),
                            modifier_ticks: w.break_ticks,
                            stun_ticks: 0,
                            hit: Vec::new(),
                            shadow_poison_level: None,
                            vision_radius: 0,
                        });
                    }
                }
                w.waves_left -= 1;
                w.next_wave_in = w.delay_ticks;
            } else {
                w.next_wave_in -= 1;
            }
            if w.waves_left > 0 {
                kept.push(w);
            }
        }
        self.primal_beast.uproar_waves = kept;
    }

    fn tick_rock_throws(&mut self) {
        if self.primal_beast.rocks.is_empty() {
            return;
        }
        let rocks = std::mem::take(&mut self.primal_beast.rocks);
        let mut kept = Vec::with_capacity(rocks.len());
        let mut fragments = Vec::new();
        for mut r in rocks {
            if r.ticks_left > 1 {
                r.ticks_left -= 1;
                kept.push(r);
                continue;
            }
            let enemies = self.enemy_area_targets(r.owner, r.target, r.radius, true);
            for enemy in enemies {
                self.push_spell_hit(
                    Some(r.owner),
                    Ab::ROCK_THROW,
                    enemy,
                    r.damage,
                    Dk::Physical,
                    r.damage_amp_bp,
                );
                if self.alive(enemy) && !self.is_debuff_immune(enemy) {
                    self.apply_ability_mod(
                        enemy,
                        Mk::Stunned,
                        Some(r.owner),
                        Ab::ROCK_THROW,
                        Some(r.stun_ticks),
                    );
                    self.refresh_stats_of(enemy);
                }
            }
            if r.is_primary && r.fragment_dist > 0 {
                let aim = facing_towards(r.origin, r.target);
                let dist = rules::units(r.fragment_dist);
                for offset in [16_384u16, 49_152u16] {
                    let angle = Angle {
                        brads: aim.brads.wrapping_add(offset),
                    };
                    let frag_target = clamp_to_map(point_ahead(r.target, angle, dist));
                    fragments.push(RockThrowFlight {
                        owner: r.owner,
                        team: r.team,
                        origin: r.target,
                        target: frag_target,
                        ticks_left: r.bounce_ticks,
                        radius: r.fragment_radius,
                        damage: r.damage,
                        damage_amp_bp: r.damage_amp_bp,
                        stun_ticks: r.stun_ticks,
                        is_primary: false,
                        fragment_dist: 0,
                        fragment_radius: 0,
                        bounce_ticks: 0,
                    });
                }
            }
        }
        for f in fragments {
            if kept.len() < MAX_ROCK_THROWS {
                kept.push(f);
            }
        }
        self.primal_beast.rocks = kept;
    }

    fn tick_colossal(&mut self) {
        let candidates = self.snapshot_carrier(Carrier::Ability(Ab::COLOSSAL), self.backwards);
        for unit in candidates.iter().copied() {
            if !self.alive(unit)
                || self.wears_illusion(unit)
                || self.carried_level(unit, Ab::COLOSSAL) == 0
            {
                continue;
            }
            let prev_stacks = self.modifiers.get(unit).and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::COLOSSAL,
                        stacks,
                        ..
                    } => Some(stacks),
                    _ => None,
                })
            });
            if self.broken(unit) {
                if prev_stacks.is_some() {
                    self.remove_modifiers_where(unit, RemovalReason::Expired, |h| {
                        h.kind.effect_id() == Ef::COLOSSAL
                    });
                    self.refresh_stats_of(unit);
                }
                continue;
            }
            let hp_thresh = self
                .ab_int(unit, COLOSSAL_DATA, "hp_per_threshold", 0)
                .max(1);
            let max_hp = self.stats.get(unit).map_or(0, |s| s.max_hp.to_int());
            let stacks = (max_hp / hp_thresh).clamp(0, i32::from(u16::MAX)) as u16;
            self.apply_ability_mod(
                unit,
                Mk::Stacks {
                    effect: Ef::COLOSSAL,
                    dispel: CoreDispel::No,
                    stacks,
                    max_stacks: u16::MAX,
                    per_stack: StatDelta::ZERO,
                },
                Some(unit),
                Ab::COLOSSAL,
                Some(2),
            );
            if prev_stacks != Some(stacks) {
                self.refresh_stats_of(unit);
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Clean teardown of all Primal Beast state on death, reincarnation, or ResetHero.
    pub(crate) fn teardown_primal_beast(&mut self, entity: Entity, full: bool) {
        self.primal_beast.onslaughts.retain(|o| o.caster != entity);
        self.primal_beast.tramples.retain(|t| t.caster != entity);
        self.primal_beast.uproar_waves.retain(|w| w.owner != entity);
        if full {
            self.primal_beast.rocks.retain(|r| r.owner != entity);
        }
        let removed_pulvs: Vec<PulverizeChannel> = self
            .primal_beast
            .pulverizes
            .iter()
            .filter(|p| p.caster == entity || p.victim == entity)
            .cloned()
            .collect();
        self.primal_beast
            .pulverizes
            .retain(|p| p.caster != entity && p.victim != entity);
        for p in removed_pulvs {
            self.clear_pulverize_mods(p.caster, p.victim);
        }
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::ONSLAUGHT_WINDUP
                    | Ef::ONSLAUGHT_RUSH
                    | Ef::TRAMPLE
                    | Ef::UPROAR_STACKS
                    | Ef::UPROAR_ROAR
                    | Ef::PULVERIZE_SELF
                    | Ef::PULVERIZE_TARGET
                    | Ef::COLOSSAL
            )
        });
    }
}
