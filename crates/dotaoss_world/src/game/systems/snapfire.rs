//! Snapfire (`npc_dota_hero_snapfire`) abilities: Scatterblast, Firesnap Cookie, Lil' Shredder,
//! Gobble Up / Spit Out (Scepter), Mortimer Kisses, and Boomstick (innate).

use dotaoss_core::heroes::snapfire::stats::ScatterblastForm;
use dotaoss_core::heroes::snapfire::{
    COOKIE_GLOB_TRAVEL_MS, MAX_SHRED_STACKS, MORTIMER_KISSES_DATA, SCATTERBLAST_DATA,
    SCATTERBLAST_KNOCKBACK,
};
use dotaoss_core::{
    Dispel as CoreDispel, Laying, Lv, ModFlags, ModifierKind as Mk, PeriodicStats, StatDelta,
    clamp_to_map, facing_towards, isqrt64, move_towards, percent_to_bp, point_ahead, rules,
    ticks_of_ms,
};
use dotaoss_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team,
    UnitKind, Vec2,
};

use super::cadence::period_of;
use super::hitting::{HitCx, apply_hit_armor_cut};
use super::modifiers::resisted_with_amp;
use crate::engine::Entity;
use crate::game::{
    CastOrigin, CookieHop, CooldownAdjust, GobbleBelly, GroundZone, Hit, HitEffect,
    LilShredderState, MAX_COOKIE_HOPS, MAX_GOBBLES, MAX_KISSES_CHANNELS, MAX_MAGMA_GLOBS,
    MAX_SCATTERBLASTS, MAX_SHREDDERS, MagmaGlob, Modifier, MortimerChannel, RemovalReason,
    ScatterblastFront, Stats, World,
};
use dotaoss_core::heroes::snapfire::data::{
    SNAPFIRE_BOOMSTICK_V as BOOMSTICK_V, SNAPFIRE_FIRESNAP_COOKIE_V as FIRESNAP_COOKIE_V,
    SNAPFIRE_GOBBLE_UP_V as GOBBLE_UP_V, SNAPFIRE_LIL_SHREDDER_V as LIL_SHREDDER_V,
    SNAPFIRE_MORTIMER_KISSES_V as MORTIMER_KISSES_V, SNAPFIRE_SCATTERBLAST_V as SCATTERBLAST_V,
    SNAPFIRE_SPIT_CREEP_V as SPIT_CREEP_V,
};

/// The values a magma lob reads to fly: how fast it goes and how short or long a flight may be.
struct LobTravel {
    speed: &'static Lv,
    min_time: &'static Lv,
    max_time: &'static Lv,
}

const SPIT_CREEP_TRAVEL: LobTravel = LobTravel {
    speed: &SPIT_CREEP_V.projectile_speed,
    min_time: &SPIT_CREEP_V.min_lob_travel_time,
    max_time: &SPIT_CREEP_V.max_lob_travel_time,
};

const MORTIMER_KISSES_TRAVEL: LobTravel = LobTravel {
    speed: &MORTIMER_KISSES_V.projectile_speed,
    min_time: &MORTIMER_KISSES_V.min_lob_travel_time,
    max_time: &MORTIMER_KISSES_V.max_lob_travel_time,
};

impl HitCx<'_> {
    /// Lays the armor reduction of a Lil' Shredder shot, which counts against the shot's own damage
    /// (measured on build 7029).
    pub(super) fn shred_with_lil_shredder(
        &mut self,
        blow: Hit,
        stat: &mut Stats,
        attacker_amp: i32,
    ) {
        let HitEffect::LilShredder {
            armor_tenths,
            armor_ticks,
        } = blow.effect
        else {
            return;
        };
        let struck = self
            .kind
            .get(blow.target)
            .is_some_and(|&kind| kind != UnitKind::Ward && !dotaoss_core::kind_def(kind).structure);
        let foes = blow.source.and_then(|by| self.team.get(by)) != self.team.get(blow.target);
        let Some(held) = (self.modifiers.get(blow.target)).filter(|_| struck && foes) else {
            return;
        };
        let stacks = held
            .active()
            .find_map(|held| match held.kind {
                Mk::Stacks { effect, stacks, .. } if effect == Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF => {
                    Some(stacks)
                }
                _ => None,
            })
            .unwrap_or(0);
        // One immune to debuffs wears it, dormant.
        let cuts = stacks < MAX_SHRED_STACKS && !crate::game::has_debuff_immunity(held);
        let shred = Mk::stacks_mod(
            Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF,
            CoreDispel::Basic,
            stacks.saturating_add(1).min(MAX_SHRED_STACKS),
            MAX_SHRED_STACKS,
            StatDelta {
                armor_tenths,
                ..StatDelta::ZERO
            },
        );
        let ticks = resisted_with_amp(Some(stat), shred.kind, armor_ticks, attacker_amp);
        self.modifiers.put_raw(
            blow.target,
            Modifier::from_delta(
                shred,
                blow.source,
                Some(Inflictor::Ability(Ab::LIL_SHREDDER)),
                Some(ticks),
            ),
        );
        if cuts {
            let cut = Fixed::from_ratio(-i32::from(armor_tenths), 10);
            apply_hit_armor_cut(stat, self.stats, blow.target, cut);
        }
    }
}

impl World {
    /// Innate — Boomstick: returns bonus outgoing damage (0..35% of `base_damage`) scaled
    /// inversely by distance between `attacker` and `target` (`distance_threshold_min`..`max`).
    /// Applies to attacks, those of illusions too, and abilities; respects Break and excludes
    /// buildings.
    pub(crate) fn boomstick_bonus_damage(
        &self,
        attacker: Entity,
        target: Entity,
        base_damage: i32,
    ) -> i32 {
        if base_damage <= 0
            || !self.passive_active(attacker, Ab::BOOMSTICK)
            || self.structure(target)
            || (!self.has_ability_or_innate(attacker, Ab::BOOMSTICK)
                && self.hero_innate(attacker) != Some(Ab::BOOMSTICK))
        {
            return 0;
        }
        let (Some(apos), Some(tpos)) = (self.pos(attacker), self.pos(target)) else {
            return 0;
        };
        let dist_raw = isqrt64((tpos - apos).length_squared());
        let min_d = i64::from(
            rules::units(self.lv_int(attacker, &BOOMSTICK_V.distance_threshold_min, 0)).raw,
        );
        let max_d = i64::from(
            rules::units(self.lv_int(attacker, &BOOMSTICK_V.distance_threshold_max, 0)).raw,
        )
        .max(min_d + 1);
        let amp_min_bp = i64::from(self.lv_int(attacker, &BOOMSTICK_V.damage_amp_min, 0)) * 100;
        let amp_max_bp = i64::from(self.lv_int(attacker, &BOOMSTICK_V.damage_amp_max, 0)) * 100;
        let amp_bp = if dist_raw <= min_d {
            amp_max_bp
        } else if dist_raw >= max_d {
            amp_min_bp
        } else {
            amp_min_bp + (amp_max_bp - amp_min_bp) * (max_d - dist_raw) / (max_d - min_d)
        };
        (i64::from(base_damage) * amp_bp / 10_000).max(0) as i32
    }

    /// Q — Scatterblast: a blast that spreads as it flies, dealing Magical damage (hits BKB in 7.42) + 100% MS/AS slow.
    /// Enemies within `point_blank_range` (450) take bonus damage (+25%, +85% with Shard) and
    /// +50% slow duration; Shard adds point-blank knockback + 1.4s stun; L20 talent adds knockback.
    pub(crate) fn cast_scatterblast(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, raw_to, side)) =
            self.validate_point_cast(caster, Ab::SCATTERBLAST, target, Some(0))
        else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let dir = super::cast_helpers::unit_dir_or_facing(from, raw_to, fallback);
        let cast_range = self.reach_of(caster, SCATTERBLAST_DATA.cast_range[0]);
        let start_width = self.lv_int(caster, &SCATTERBLAST_V.blast_width_initial, level);
        let end_width = self.lv_int(caster, &SCATTERBLAST_V.blast_width_end, level);
        let speed = self.lv_int(caster, &SCATTERBLAST_V.blast_speed, level);
        let (dir_x_milli, dir_y_milli, _) =
            super::ground_wave::unit_dir_milli(from, from + dir, fallback);
        if self.snapfire.blasts.len() >= MAX_SCATTERBLASTS {
            self.snapfire.blasts.remove(0);
        }
        let end_radius = self
            .ability_reach(caster, Ab::SCATTERBLAST, end_width)
            .to_int()
            / 2;
        self.snapfire.blasts.push(ScatterblastFront {
            caster,
            team: side,
            origin: from,
            dir_x_milli: dir_x_milli as i16,
            dir_y_milli: dir_y_milli as i16,
            step: (speed / rules::TICKS_PER_SECOND as i32).max(1),
            traveled: 0,
            length: cast_range.max(1),
            // The widths are the whole cone's (measured on build 7029). The first is fixed, while
            // AoE bonuses widen the last.
            start_radius: start_width / 2,
            end_radius,
            level: level as u8,
            hit: Vec::new(),
        });
        true
    }

    fn tick_scatterblasts(&mut self) {
        let mut blasts = std::mem::take(&mut self.snapfire.blasts);
        blasts.retain_mut(|blast| {
            let next = blast.traveled.saturating_add(blast.step).min(blast.length);
            let victims: Vec<Entity> = self
                .entities
                .iter()
                .filter(|&unit| {
                    !blast.hit.contains(&unit)
                        && self.valid_spell_hit_enemy(blast.team, unit, true)
                        && self.scatterblast_reaches(blast, next, unit)
                })
                .collect();
            blast.hit.extend_from_slice(&victims);
            let level = usize::from(blast.level);
            self.scatterblast_targets(blast.caster, level, blast.origin, victims);
            blast.traveled = next;
            next < blast.length
        });
        blasts.append(&mut self.snapfire.blasts);
        self.snapfire.blasts = blasts;
    }

    /// Whether the front of a Scatterblast touches `unit` on its way from where it is to `next`.
    fn scatterblast_reaches(&self, blast: &ScatterblastFront, next: i32, unit: Entity) -> bool {
        let Some(at) = self.pos(unit) else {
            return false;
        };
        let away = at - blast.origin;
        let (x, y) = (i64::from(away.x.to_int()), i64::from(away.y.to_int()));
        let (dx, dy) = (i64::from(blast.dir_x_milli), i64::from(blast.dir_y_milli));
        let ahead = (x * dx + y * dy) / 1000;
        let aside = (y * dx - x * dy) / 1000;
        if ahead < 0 {
            return false;
        }
        let front = ahead.clamp(i64::from(blast.traveled), i64::from(next));
        let spread = i64::from(blast.end_radius - blast.start_radius);
        let radius = i64::from(blast.start_radius)
            + spread * front / i64::from(blast.length)
            + i64::from(self.area_bound(unit).to_int());
        (ahead - front).pow(2) + aside.pow(2) <= radius.pow(2)
    }

    fn scatterblast_targets(
        &mut self,
        caster: Entity,
        level: usize,
        from: Vec2,
        victims: Vec<Entity>,
    ) {
        let base_dmg = self.lv_int(caster, &SCATTERBLAST_V.damage, level);
        let pb_range = rules::units(self.lv_int(caster, &SCATTERBLAST_V.point_blank_range, level));
        let pb_dmg_pct = self.lv_int(caster, &SCATTERBLAST_V.point_blank_dmg_bonus_pct, level);
        let talent_kb_ticks = self.lv_ticks(caster, &SCATTERBLAST_V.knockback_duration, level);
        for v in victims {
            let Some(at) = self.pos(v) else {
                continue;
            };
            let point_blank = at.within(from, pb_range);
            let dmg = if point_blank {
                base_dmg * (100 + pb_dmg_pct) / 100
            } else {
                base_dmg
            };
            let dmg = dmg + self.boomstick_bonus_damage(caster, v, dmg);
            self.push_spell_hit(Some(caster), Ab::SCATTERBLAST, v, dmg, Dk::Magical);

            if self.alive(v) && !self.is_debuff_immune(v) {
                self.slow_with_scatterblast(caster, v, level, point_blank);
                self.ensure_stats(v);

                if point_blank && talent_kb_ticks > 0 {
                    // The closer the harder, and the longer: the speed is the same.
                    let gap = isqrt64(at.distance_squared(from));
                    let (left, whole) = (i64::from(pb_range.raw) - gap, i64::from(pb_range.raw));
                    let distance = i64::from(rules::units(SCATTERBLAST_KNOCKBACK).raw) * left;
                    let ticks = (i64::from(talent_kb_ticks) * left).unsigned_abs();
                    self.push_linear_away(
                        caster,
                        v,
                        Ab::SCATTERBLAST,
                        from,
                        Fixed {
                            raw: (distance / whole) as i32,
                        },
                        ticks.div_ceil(whole.unsigned_abs()) as u32,
                    );
                }
            }
        }
    }

    fn slow_with_scatterblast(
        &mut self,
        caster: Entity,
        v: Entity,
        level: usize,
        point_blank: bool,
    ) {
        let debuff_ticks = self
            .lv_ticks(caster, &SCATTERBLAST_V.debuff_duration, level)
            .max(1);
        let pb_debuff_pct = self.lv_int(
            caster,
            &SCATTERBLAST_V.point_blank_debuff_duration_pct,
            level,
        );
        let slow = {
            let values = self.caster_values(caster);
            let laying = Laying::new(level, &values).with_form(if point_blank {
                ScatterblastForm::PointBlank
            } else {
                ScatterblastForm::Far
            });
            Self::effect_stat(Ef::SNAPFIRE_SCATTERBLAST_SLOW, &laying).delta
        };
        let slow_ticks = if point_blank {
            debuff_ticks * (100 + pb_debuff_pct.max(0) as u32) / 100
        } else {
            debuff_ticks
        };
        self.apply_ability_mod(
            v,
            Mk::stat_mod(Ef::SNAPFIRE_SCATTERBLAST_SLOW, slow, ModFlags::NONE),
            Some(caster),
            Ab::SCATTERBLAST,
            Some(slow_ticks),
        );
    }

    /// W — Firesnap Cookie: friendly-only cast (supports self & allies!) that hops the target
    /// forward 425u and deals AoE Magical damage (hits BKB in 7.42) + Stun on landing. Shard
    /// heals the target by `target_heal` (175).
    pub(crate) fn cast_firesnap_cookie(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::FIRESNAP_COOKIE, target, None, false)
        else {
            return false;
        };
        let jumper = uc.target;
        if self.team.get(jumper) != Some(&uc.side) {
            return false;
        }
        let shard = self.has_shard(caster);
        if jumper == caster {
            self.start_cookie_hop(caster, jumper, (uc.side, uc.to), level, shard, false);
        } else {
            let speed = self.lv_int(caster, &FIRESNAP_COOKIE_V.projectile_speed, level);
            self.spawn_tracking_projectile(
                uc.from,
                uc.side,
                crate::game::TrackingProjectile {
                    owner: caster,
                    target: jumper,
                    last_pos: uc.to,
                    speed,
                    disjointable: false,
                    payload: crate::game::TrackingPayload::Cookie {
                        level: level as u8,
                        team: uc.side,
                        shard,
                    },
                },
            );
        }
        true
    }

    pub(super) fn land_cookie_projectile(
        &mut self,
        missile: Entity,
        projectile: crate::game::TrackingProjectile,
        level: usize,
        team: Team,
        shard: bool,
    ) {
        let jumper = projectile.target;
        if !self.alive(jumper)
            || self.team.get(jumper) != Some(&team)
            || self.is_out_of_world(jumper)
        {
            return;
        }
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(Ab::FIRESNAP_COOKIE),
            projectile.owner,
            jumper,
            projectile.last_pos,
        );
        self.start_cookie_hop(
            projectile.owner,
            jumper,
            (team, projectile.last_pos),
            level,
            shard,
            true,
        );
    }

    fn start_cookie_hop(
        &mut self,
        caster: Entity,
        jumper: Entity,
        (team, at): (Team, Vec2),
        level: usize,
        shard: bool,
        advance_now: bool,
    ) {
        self.heal_with_cookie(caster, jumper, level);
        let facing = self
            .transform
            .get(jumper)
            .map_or(Angle::default(), |t| t.facing);
        let raw_dist = self.lv_int(caster, &FIRESNAP_COOKIE_V.jump_horizontal_distance, level);
        let jump_dist = self.scale_allied_forced_distance(caster, jumper, raw_dist);
        let jump_ticks = self
            .lv_ticks(caster, &FIRESNAP_COOKIE_V.jump_duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let impact_radius = self.lv_int(caster, &FIRESNAP_COOKIE_V.impact_radius, level);
        let impact_damage = self.lv_int(caster, &FIRESNAP_COOKIE_V.impact_damage, level);
        let stun_ticks = self
            .lv_ticks(caster, &FIRESNAP_COOKIE_V.impact_stun_duration, level)
            .max(1);

        let end_pos = clamp_to_map(point_ahead(at, facing, rules::units(jump_dist)));
        self.forget_walk(jumper);
        self.snapfire.hops.retain(|h| h.jumper != jumper);
        if self.snapfire.hops.len() >= MAX_COOKIE_HOPS {
            let evicted = self.snapfire.hops.remove(0);
            self.clear_cookie_hop_stun(evicted.caster, evicted.jumper);
        }
        // Dota 7.42a build 6997: Firesnap Cookie stuns its jumper for the hop duration.
        self.apply_ability_stat_mod(
            jumper,
            Mk::Stunned,
            Some(caster),
            Ab::FIRESNAP_COOKIE,
            Some(u32::from(jump_ticks) + 1),
        );
        let mut hop = CookieHop {
            caster,
            jumper,
            team,
            start_pos: at,
            end_pos,
            total_ticks: jump_ticks,
            elapsed_ticks: 0,
            impact_radius,
            impact_damage,
            stun_ticks,
            origin: self.running_cast_origin(Some(caster)),
            shard_glob: shard,
        };
        if !advance_now || self.advance_cookie_hop(&mut hop) {
            self.snapfire.hops.push(hop);
        }
    }

    fn heal_with_cookie(&mut self, caster: Entity, jumper: Entity, level: usize) {
        let heal_amt = self.lv_int(caster, &FIRESNAP_COOKIE_V.target_heal, level);
        if heal_amt > 0 {
            self.heal_from_ability(
                caster,
                jumper,
                Ab::FIRESNAP_COOKIE,
                Fixed::from_int(heal_amt),
            );
        }
    }

    /// E — Lil' Shredder: grants +300 AS, +160..400 attack range, 1.0 BAT, and 5 (or 7 with L15
    /// talent) rapid-fire attacks that deal fixed + scaled damage and stack -0.5 armor debuffs.
    pub(crate) fn cast_lil_shredder(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self
            .lv_ticks(caster, &LIL_SHREDDER_V.ability_duration, level)
            .max(1);
        let attacks = self
            .lv_int(caster, &LIL_SHREDDER_V.buffed_attacks, level)
            .clamp(1, 30) as u8;
        let base_damage = self.lv_int(caster, &LIL_SHREDDER_V.damage, level);
        let damage_pct = self.lv_int(caster, &LIL_SHREDDER_V.damage_pct, level);
        let armor_tenths = self
            .laid_stat(Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF, caster, level)
            .delta
            .armor_tenths;
        let armor_ticks = self
            .lv_ticks(caster, &LIL_SHREDDER_V.armor_duration, level)
            .max(1);
        let extra_targets = self
            .lv_int(caster, &LIL_SHREDDER_V.extra_targets, level)
            .clamp(0, 8) as u8;

        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::SNAPFIRE_LIL_SHREDDER_BUFF,
                self.laid_stat(Ef::SNAPFIRE_LIL_SHREDDER_BUFF, caster, level)
                    .delta,
                ModFlags::NONE,
            ),
            Some(caster),
            Ab::LIL_SHREDDER,
            Some(dur),
        );

        self.snapfire.shredders.retain(|s| s.owner != caster);
        if self.snapfire.shredders.len() >= MAX_SHREDDERS {
            self.snapfire.shredders.remove(0);
        }
        self.snapfire.shredders.push(LilShredderState {
            owner: caster,
            attacks_left: attacks,
            base_damage,
            damage_pct,
            armor_tenths,
            armor_ticks,
            extra_targets,
        });
        true
    }

    /// Consumes one Lil' Shredder shot on attack launch if the buff is active.
    /// Returns `Some((override_damage, armor_tenths, armor_ticks, extra_targets))`.
    pub(crate) fn consume_lil_shredder_shot(
        &mut self,
        attacker: Entity,
        raw_attack_damage: i32,
    ) -> Option<(i32, i16, u32, u8)> {
        if !self.has_effect(attacker, Ef::SNAPFIRE_LIL_SHREDDER_BUFF) {
            return None;
        }
        let idx = self
            .snapfire
            .shredders
            .iter()
            .position(|s| s.owner == attacker)?;
        let st = self.snapfire.shredders[idx];
        if st.attacks_left == 0 {
            return None;
        }
        let dmg =
            st.base_damage + (i64::from(raw_attack_damage) * i64::from(st.damage_pct) / 100) as i32;
        // The last shot still has the range of the buff: `end_spent_lil_shredder` takes it off.
        self.snapfire.shredders[idx].attacks_left -= 1;
        Some((
            dmg.max(1),
            st.armor_tenths,
            st.armor_ticks,
            st.extra_targets,
        ))
    }

    /// Fires L20 Lil' Shredder extra-target projectiles, and ends the buff with its last shot.
    pub(super) fn fire_lil_shredder_extra_targets(
        &mut self,
        attacker: Entity,
        primary: Entity,
        extra: u8,
        swing: super::actions::Swing,
        speed: Option<Fixed>,
    ) {
        if extra > 0 {
            self.throw_lil_shredder_extras(attacker, primary, extra, swing, speed);
        }
        if !self.snapfire.shredders.is_empty() {
            self.end_spent_lil_shredder(attacker);
        }
    }

    fn end_spent_lil_shredder(&mut self, owner: Entity) {
        let spent =
            |shredder: &LilShredderState| shredder.owner == owner && shredder.attacks_left == 0;
        if !self.snapfire.shredders.iter().any(spent) {
            return;
        }
        self.snapfire.shredders.retain(|shredder| !spent(shredder));
        self.remove_stat_modifiers_where(owner, RemovalReason::Consumed, |held| {
            held.kind.effect_id() == Ef::SNAPFIRE_LIL_SHREDDER_BUFF
        });
    }

    /// Throws at the nearest visible enemies in attack range (supports melee Ability Draft carriers
    /// via Snapfire's default projectile speed).
    fn throw_lil_shredder_extras(
        &mut self,
        attacker: Entity,
        primary: Entity,
        extra: u8,
        swing: super::actions::Swing,
        speed: Option<Fixed>,
    ) {
        let speed = speed.unwrap_or_else(|| {
            Fixed::from_int(
                dotaoss_core::heroes::snapfire::data::NPC_DOTA_HERO_SNAPFIRE.projectile_speed,
            )
        });
        let (Some(apos), Some(stats)) = (self.pos(attacker), self.stats.get(attacker).copied())
        else {
            return;
        };
        let atk_team = self.team.get(attacker);
        let mut candidates: Vec<(i64, u32, Entity)> = self
            .entities
            .iter()
            .filter(|&e| {
                e != primary
                    && self.alive(e)
                    && self.team.get(e).is_some()
                    && self.team.get(e) != atk_team
                    && self.kind.get(e).is_some_and(|&k| {
                        let def = dotaoss_core::kind_def(k);
                        def.selectable && def.target_class != dotaoss_core::TargetClass::Ward
                    })
                    && self.can_see_of(attacker, e)
                    && !self.is_out_of_world(e)
                    && !self.stats.get(e).is_some_and(|s| s.invulnerable)
                    && !self.attack_immune(e)
                    && self.open_to_attack_from(attacker, e)
                    && self.within_reach(attacker, e, stats.attack_range)
            })
            .filter_map(|e| Some((self.pos(e)?.distance_squared(apos), e.index().0, e)))
            .collect();
        candidates.sort_by_key(|&(d2, idx, _)| (d2, idx));
        for (_, _, target) in candidates.into_iter().take(usize::from(extra)) {
            let redirected = self.try_bulwark_redirect(attacker, target);
            self.throw_raw_projectile(attacker, redirected, swing.clone(), speed);
        }
    }

    /// D — Gobble Up (Scepter-granted): swallows a friendly hero (non-self) or any creep within
    fn can_gobble_unit(&self, caster_side: dotaoss_proto::Team, on: Entity) -> bool {
        let Some(&kind) = self.kind.get(on) else {
            return false;
        };
        if kind == UnitKind::Hero {
            self.team.get(on) == Some(&caster_side)
                && !self.blocks_ally_targeting(on)
                && !self.in_duel(on)
                && !self.is_out_of_world(on)
                && !self.is_swallowed(on)
                && !self.is_infesting(on)
                && !self.is_cart_passenger(on)
        } else {
            dotaoss_core::kind_def(kind).creep
                && !matches!(kind, UnitKind::Roshan | UnitKind::Tormentor)
        }
    }

    /// 150u for up to 3.0s until Spit Out is cast.
    pub(crate) fn cast_gobble_up(&mut self, caster: Entity, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::GOBBLE_UP, target, None, false) else {
            return false;
        };
        let on = uc.target;
        if on == caster
            || self.snapfire.gobbles.iter().any(|g| g.owner == caster)
            || !self.can_gobble_unit(uc.side, on)
        {
            return false;
        }
        let belly_ticks = self
            .lv_ticks(caster, &GOBBLE_UP_V.max_time_in_belly, 0)
            .max(1);
        self.handoff_forced_motion_to_owner(on);

        self.apply_ability_mod(
            on,
            Mk::Marker {
                effect: Ef::SNAPFIRE_GOBBLE_UP_UNIT,
            },
            Some(caster),
            Ab::GOBBLE_UP,
            Some(belly_ticks + 5),
        );
        self.apply_ability_mod(
            caster,
            Mk::Marker {
                effect: Ef::SNAPFIRE_GOBBLE_UP_BELLY,
            },
            Some(caster),
            Ab::GOBBLE_UP,
            Some(belly_ticks),
        );
        if let Some(t) = self.transform.get_mut(on) {
            t.step_to(uc.from);
        }
        self.forget_walk(on);
        self.ensure_stats(on);
        self.ensure_stats(caster);

        if self.snapfire.gobbles.len() >= MAX_GOBBLES {
            let evicted = self.snapfire.gobbles.remove(0);
            self.release_gobble(&evicted);
        }
        self.snapfire.gobbles.push(GobbleBelly {
            owner: caster,
            passenger: on,
            remaining_ticks: belly_ticks,
        });
        true
    }

    /// F — Spit Out (Scepter-granted): spits the gobbled unit to `target`, dealing Magical AoE
    /// damage + 1.2s stun + magma burn zone on impact.
    pub(crate) fn cast_spit_creep(&mut self, caster: Entity, target: Target) -> bool {
        let Some(idx) = self.snapfire.gobbles.iter().position(|g| g.owner == caster) else {
            return false;
        };
        let Some((from, to, side)) = self.validate_point_cast(caster, Ab::SPIT_CREEP, target, None)
        else {
            return false;
        };
        let belly = self.snapfire.gobbles.remove(idx);
        self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::SNAPFIRE_GOBBLE_UP_BELLY
        });

        let travel_ticks = self.magma_travel_ticks(caster, &SPIT_CREEP_TRAVEL, 0, from, to);
        let glob = MagmaGlob {
            ticks_left: travel_ticks,
            impact_radius: self.lv_int(caster, &SPIT_CREEP_V.impact_radius, 0),
            stun_ticks: self.lv_ticks(caster, &SPIT_CREEP_V.stun_duration, 0).max(1),
            burn_interval: self.lv_ticks(caster, &SPIT_CREEP_V.burn_interval, 0).max(1) as u16,
            burn_ground_ticks: self
                .lv_ticks(caster, &SPIT_CREEP_V.burn_ground_duration, 0)
                .max(1),
            burn_linger_ticks: self
                .lv_ticks(caster, &SPIT_CREEP_V.burn_linger_duration, 0)
                .max(1),
            passenger: Some(belly.passenger),
            from_spit: true,
            ..self.magma_glob(caster, (side, to), self.kisses_rank(caster))
        };
        self.push_magma_glob(glob);
        true
    }

    /// R — Mortimer Kisses: channeled artillery barrage launching 8 (or 14 with L25 talent)
    /// flaming globs over 5.5s that deal AoE Magical impact damage (hits BKB) and leave burning
    /// ground zones.
    pub(crate) fn mortimer_kisses_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let lvl_1 = self.carried_level(caster, Ab::MORTIMER_KISSES);
        if lvl_1 == 0 {
            return None;
        }
        let level = usize::from(lvl_1 - 1);
        let (from, raw_to, side) =
            self.validate_point_cast(caster, Ab::MORTIMER_KISSES, target, Some(0))?;
        self.mortimer_kisses_ends(caster, target);

        let min_r = rules::units(self.lv_int(caster, &MORTIMER_KISSES_V.min_range, level));
        let max_r = rules::units(self.reach_of(caster, MORTIMER_KISSES_DATA.cast_range[0]));
        let aim = clamp_to_map(if raw_to == from {
            let facing = self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing);
            point_ahead(from, facing, min_r)
        } else if from.within(raw_to, min_r) {
            point_ahead(from, facing_towards(from, raw_to), min_r)
        } else if !from.within(raw_to, max_r) {
            move_towards(from, raw_to, max_r)
        } else {
            raw_to
        });

        let dur_ticks = self
            .lv_ticks(caster, &MORTIMER_KISSES_V.ability_duration, level)
            .max(1);
        let count = self
            .lv_int(caster, &MORTIMER_KISSES_V.projectile_count, level)
            .clamp(1, 32) as u8;
        let interval = (dur_ticks / u32::from(count)).clamp(1, u32::from(u16::MAX)) as u16;

        self.show_mortimer_channel(caster, dur_ticks);

        let chan = MortimerChannel {
            caster,
            team: side,
            target_pos: aim,
            level: level as u8,
            globs_left: count.saturating_sub(1),
            period: period_of(interval),
            next_glob_in: interval,
            min_range: min_r,
            max_range: max_r,
        };
        // Fire the first glob immediately at channel start.
        self.launch_mortimer_glob(&chan);
        if chan.globs_left > 0 {
            if self.snapfire.channels.len() >= MAX_KISSES_CHANNELS {
                self.snapfire.channels.remove(0);
            }
            self.snapfire.channels.push(chan);
        }
        Some(CooldownAdjust::None)
    }

    fn show_mortimer_channel(&mut self, caster: Entity, dur_ticks: u32) {
        self.apply_ability_mod(
            caster,
            Mk::Marker {
                effect: Ef::SNAPFIRE_MORTIMER_KISSES,
            },
            Some(caster),
            Ab::MORTIMER_KISSES,
            Some(dur_ticks),
        );
    }

    pub(crate) fn mortimer_kisses_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(idx) = self
            .snapfire
            .channels
            .iter()
            .position(|c| c.caster == caster)
        else {
            return true;
        };
        let mut chan = self.snapfire.channels[idx];
        if chan.globs_left == 0 {
            self.snapfire.channels.remove(idx);
            return true;
        }
        if chan.next_glob_in <= 1 {
            self.launch_mortimer_glob(&chan);
            chan.globs_left -= 1;
            chan.next_glob_in = chan.period.nearest_ticks();
        } else {
            chan.next_glob_in -= 1;
        }
        self.snapfire.channels[idx] = chan;
        true
    }

    pub(crate) fn mortimer_kisses_ends(&mut self, caster: Entity, _target: Target) {
        self.snapfire.channels.retain(|c| c.caster != caster);
        self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::SNAPFIRE_MORTIMER_KISSES
        });
    }

    fn magma_travel_ticks(
        &self,
        caster: Entity,
        travel: &LobTravel,
        level: usize,
        from: Vec2,
        to: Vec2,
    ) -> u16 {
        let speed = self.lv_int(caster, travel.speed, level).max(1);
        let min_t = self.lv_ticks(caster, travel.min_time, level).max(1);
        let max_t = self.lv_ticks(caster, travel.max_time, level).max(min_t);
        let dist = Fixed {
            raw: isqrt64((to - from).length_squared()) as i32,
        }
        .to_int();
        ((i64::from(dist) * i64::from(rules::TICKS_PER_SECOND) / i64::from(speed)) as u32)
            .clamp(min_t, max_t)
            .min(u32::from(u16::MAX)) as u16
    }

    fn launch_mortimer_glob(&mut self, chan: &MortimerChannel) {
        let Some(from) = self.pos(chan.caster) else {
            return;
        };
        let level = usize::from(chan.level);
        let travel_ticks = self.magma_travel_ticks(
            chan.caster,
            &MORTIMER_KISSES_TRAVEL,
            level,
            from,
            chan.target_pos,
        );
        let glob = MagmaGlob {
            ticks_left: travel_ticks,
            ..self.magma_glob(chan.caster, (chan.team, chan.target_pos), level)
        };
        self.push_magma_glob(glob);
    }

    fn kisses_rank(&self, caster: Entity) -> usize {
        usize::from(self.carried_level(caster, Ab::MORTIMER_KISSES).clamp(1, 3) - 1)
    }

    /// The slow the ground of a lob burns with, as `owner` has it at `level`.
    fn magma_burn_slow(&self, owner: Entity, level: usize) -> i16 {
        -self
            .laid_stat(Ef::SNAPFIRE_MAGMA_BURN_SLOW, owner, level)
            .delta
            .move_speed_pct()
    }

    fn magma_glob(
        &self,
        owner: Entity,
        (team, target_pos): (Team, Vec2),
        level: usize,
    ) -> MagmaGlob {
        let data = &MORTIMER_KISSES_V;
        MagmaGlob {
            owner,
            team,
            target_pos,
            ticks_left: 1,
            impact_radius: self.lv_int(owner, &data.impact_radius, level),
            impact_damage: self.lv_int(owner, &data.damage_per_impact, level),
            origin: CastOrigin::Primary,
            stun_ticks: 0,
            burn_dps: self.magma_burn_dps(owner, level),
            burn_interval: self.lv_ticks(owner, &data.burn_interval, level).max(1) as u16,
            burn_ground_ticks: self
                .lv_ticks(owner, &data.burn_ground_duration, level)
                .max(1),
            burn_linger_ticks: self
                .lv_ticks(owner, &data.burn_linger_duration, level)
                .max(1),
            move_slow_pct: self.magma_burn_slow(owner, level),
            passenger: None,
            from_spit: false,
        }
    }

    fn magma_burn_dps(&self, caster: Entity, level: usize) -> i32 {
        self.lv_int(caster, &MORTIMER_KISSES_V.burn_damage, level)
            .max(1)
    }

    fn push_magma_glob(&mut self, glob: MagmaGlob) {
        if self.snapfire.globs.len() >= MAX_MAGMA_GLOBS {
            let evicted = self.snapfire.globs.remove(0);
            if let Some(passenger) = evicted.passenger {
                self.release_gobble_unit(passenger, evicted.target_pos);
            }
        }
        self.snapfire.globs.push(glob);
    }

    /// Per-tick Snapfire update: advances Firesnap Cookie hops, Gobble Up belly timers, and
    /// in-flight Mortimer Kisses / Spit Out magma globs.
    #[inline(never)]
    pub(crate) fn tick_snapfire(&mut self) {
        self.retarget_mortimer_channels();
        if !self.snapfire.blasts.is_empty() {
            self.tick_scatterblasts();
        }
        self.tick_snapfire_hops();
        self.tick_snapfire_gobbles();
        self.tick_snapfire_globs();
        if !self.snapfire.shredders.is_empty() {
            let mut shredders = std::mem::take(&mut self.snapfire.shredders);
            shredders.retain(|s| {
                self.alive(s.owner) && self.has_effect(s.owner, Ef::SNAPFIRE_LIL_SHREDDER_BUFF)
            });
            self.snapfire.shredders = shredders;
        }
    }

    fn retarget_mortimer_channels(&mut self) {
        for index in 0..self.snapfire.channels.len() {
            let (caster, min_r, max_r) = {
                let chan = self.snapfire.channels[index];
                (chan.caster, chan.min_range, chan.max_range)
            };
            let Some(from) = self.pos(caster) else {
                continue;
            };
            let desired = self.orders.get(caster).and_then(|o| match o.current {
                crate::game::UnitOrder::Move { pos } => Some(pos),
                crate::game::UnitOrder::Direction { by } => Some(from + by),
                _ => None,
            });
            if let Some(raw_to) = desired {
                let aim = clamp_to_map(if raw_to == from {
                    let facing = self
                        .transform
                        .get(caster)
                        .map_or(Angle::default(), |t| t.facing);
                    point_ahead(from, facing, min_r)
                } else if from.within(raw_to, min_r) {
                    point_ahead(from, facing_towards(from, raw_to), min_r)
                } else if !from.within(raw_to, max_r) {
                    move_towards(from, raw_to, max_r)
                } else {
                    raw_to
                });
                self.snapfire.channels[index].target_pos = aim;
                if aim != from
                    && let Some(tr) = self.transform.get_mut(caster)
                {
                    tr.facing = facing_towards(from, aim);
                }
                if let Some(orders) = self.orders.get_mut(caster) {
                    orders.current = crate::game::UnitOrder::Stand;
                }
                self.forget_walk(caster);
            }
        }
    }

    fn tick_snapfire_hops(&mut self) {
        if self.snapfire.hops.is_empty() {
            return;
        }
        let mut hops = std::mem::take(&mut self.snapfire.hops);
        hops.retain_mut(|hop| self.advance_cookie_hop(hop));
        self.snapfire.hops = hops;
    }

    pub(super) fn is_cookie_hopping(&self, unit: Entity) -> bool {
        self.snapfire.hops.iter().any(|hop| hop.jumper == unit)
    }

    fn clear_cookie_hop_stun(&mut self, caster: Entity, jumper: Entity) {
        self.remove_stat_modifiers_where(jumper, RemovalReason::Consumed, |h| {
            h.kind == Mk::Stunned
                && h.inflictor == Some(Inflictor::Ability(Ab::FIRESNAP_COOKIE))
                && h.source == Some(caster)
        });
    }

    fn advance_cookie_hop(&mut self, hop: &mut CookieHop) -> bool {
        if !self.alive(hop.jumper) {
            self.clear_cookie_hop_stun(hop.caster, hop.jumper);
            return false;
        }
        hop.elapsed_ticks = hop.elapsed_ticks.saturating_add(1);
        let frac_num = i64::from(hop.elapsed_ticks.min(hop.total_ticks));
        let frac_den = i64::from(hop.total_ticks.max(1));
        let pos = Vec2 {
            x: Fixed {
                raw: hop.start_pos.x.raw
                    + (i64::from(hop.end_pos.x.raw - hop.start_pos.x.raw) * frac_num / frac_den)
                        as i32,
            },
            y: Fixed {
                raw: hop.start_pos.y.raw
                    + (i64::from(hop.end_pos.y.raw - hop.start_pos.y.raw) * frac_num / frac_den)
                        as i32,
            },
        };
        if let Some(t) = self.transform.get_mut(hop.jumper) {
            t.step_to(clamp_to_map(pos));
        }
        self.forget_walk(hop.jumper);

        if hop.elapsed_ticks >= hop.total_ticks {
            self.clear_cookie_hop_stun(hop.caster, hop.jumper);
            let land_pos = self.resolve_landing_for(hop.jumper, pos).at;
            if let Some(t) = self.transform.get_mut(hop.jumper) {
                t.step_to(land_pos);
            }
            let victims = self.enemy_area_targets(
                hop.caster,
                land_pos,
                crate::game::Radius::aoe(hop.impact_radius),
                true,
            );
            for v in victims {
                let impact_dmg = hop.impact_damage
                    + self.boomstick_bonus_damage(hop.caster, v, hop.impact_damage);
                self.push_late_spell_hit(
                    hop.origin,
                    Some(hop.caster),
                    Ab::FIRESNAP_COOKIE,
                    v,
                    impact_dmg,
                    Dk::Magical,
                );
                if self.alive(v) {
                    self.apply_ability_stat_mod(
                        v,
                        Mk::Stunned,
                        Some(hop.caster),
                        Ab::FIRESNAP_COOKIE,
                        Some(hop.stun_ticks),
                    );
                }
            }
            if hop.shard_glob {
                self.trigger_cookie_shard_glob(hop, land_pos);
            }
            return false;
        }
        true
    }

    fn trigger_cookie_shard_glob(&mut self, hop: &CookieHop, land_pos: Vec2) {
        // It hurts nobody as it lands, and burns like one of the last rank, whatever rank Snapfire
        // has (measured on build 7029).
        let rank = dotaoss_core::ability_def(Ab::MORTIMER_KISSES)
            .map_or(0, |def| usize::from(def.max_level.saturating_sub(1)));
        let glob = MagmaGlob {
            origin: hop.origin,
            impact_damage: 0,
            ticks_left: ticks_of_ms(COOKIE_GLOB_TRAVEL_MS) as u16,
            ..self.magma_glob(hop.caster, (hop.team, land_pos), rank)
        };
        self.push_magma_glob(glob);
    }

    fn tick_snapfire_gobbles(&mut self) {
        if self.snapfire.gobbles.is_empty() {
            return;
        }
        let gobbles = std::mem::take(&mut self.snapfire.gobbles);
        let mut kept = Vec::with_capacity(gobbles.len());
        for mut g in gobbles {
            if g.remaining_ticks == 0 || !self.alive(g.owner) || !self.alive(g.passenger) {
                self.release_gobble(&g);
                continue;
            }
            g.remaining_ticks -= 1;
            if let Some(opos) = self.pos(g.owner)
                && let Some(t) = self.transform.get_mut(g.passenger)
            {
                t.step_to(opos);
            }
            if g.remaining_ticks == 0 {
                self.release_gobble(&g);
            } else {
                kept.push(g);
            }
        }
        self.snapfire.gobbles = kept;
    }

    fn release_gobble(&mut self, belly: &GobbleBelly) {
        let spot = self.pos(belly.owner).unwrap_or(Vec2::ZERO);
        self.remove_modifiers_where(belly.owner, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::SNAPFIRE_GOBBLE_UP_BELLY
        });
        self.release_gobble_unit(belly.passenger, spot);
    }

    fn release_gobble_unit(&mut self, unit: Entity, at: Vec2) {
        self.remove_modifiers_where(unit, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::SNAPFIRE_GOBBLE_UP_UNIT
        });
        if self.alive(unit) {
            self.place_unit(
                unit,
                clamp_to_map(at),
                dotaoss_proto::RelocationCause::Forced,
            );
            self.ensure_stats(unit);
        }
    }

    fn tick_snapfire_globs(&mut self) {
        if self.snapfire.globs.is_empty() {
            return;
        }
        let globs = std::mem::take(&mut self.snapfire.globs);
        let mut kept = Vec::with_capacity(globs.len());
        for mut g in globs {
            if g.ticks_left <= 1 {
                self.land_magma_glob(g);
            } else {
                g.ticks_left -= 1;
                kept.push(g);
            }
        }
        self.snapfire.globs = kept;
    }

    fn land_magma_glob(&mut self, mut g: MagmaGlob) {
        if g.from_spit {
            // Spit Out takes its burn damage from the Kisses rank at impact.
            let level = self.kisses_rank(g.owner);
            g.burn_dps = self.magma_burn_dps(g.owner, level);
        }
        if let Some(p) = g.passenger {
            self.release_gobble_unit(p, g.target_pos);
            if self.alive(p)
                && self
                    .kind
                    .get(p)
                    .is_some_and(|&kind| dotaoss_core::kind_def(kind).creep)
            {
                self.kill_by_hp_removal(g.owner, p);
            }
        }
        let ability = if g.from_spit {
            Ab::SPIT_CREEP
        } else {
            Ab::MORTIMER_KISSES
        };
        let victims = self.enemy_area_targets(
            g.owner,
            g.target_pos,
            crate::game::Radius::aoe(g.impact_radius),
            true,
        );
        for v in victims {
            if g.impact_damage > 0 {
                let impact_dmg =
                    g.impact_damage + self.boomstick_bonus_damage(g.owner, v, g.impact_damage);
                self.push_spell_hit(Some(g.owner), ability, v, impact_dmg, Dk::Magical);
            }
            if g.stun_ticks > 0 && self.alive(v) {
                self.apply_ability_stat_mod(
                    v,
                    Mk::Stunned,
                    Some(g.owner),
                    ability,
                    Some(g.stun_ticks),
                );
            }
        }
        let pulse_dmg = (i64::from(g.burn_dps) * i64::from(g.burn_interval)
            / i64::from(rules::TICKS_PER_SECOND))
        .max(1) as i32;
        // The ground sets whoever stands on it alight, and it is that fire that hurts, once an
        // interval however many grounds feed it, until it burns out (measured on build 7029).
        let fire = Mk::periodic(
            Ef::SNAPFIRE_MAGMA_BURN_SLOW,
            period_of(g.burn_interval),
            pulse_dmg,
            Dk::Magical,
            false,
            true,
            self.tick,
            PeriodicStats {
                move_speed_bp: percent_to_bp(-g.move_slow_pct),
                ..PeriodicStats::ZERO
            },
            ModFlags::NONE,
        );
        self.spawn_ground_zone(GroundZone {
            period: Some(period_of(g.burn_interval)),
            next_tick_in: dotaoss_core::TickPhase::Delayed
                .delay(g.burn_interval)
                .saturating_add(1),
            affect_enemies: true,
            modifier: Some(fire),
            modifier_ticks: g.burn_linger_ticks,
            ..GroundZone::new(
                g.owner,
                g.team,
                Ab::MORTIMER_KISSES,
                g.target_pos,
                g.impact_radius,
                // It lights them on its last tick as well.
                g.burn_ground_ticks.saturating_add(1),
            )
        });
    }

    #[inline(never)]
    pub(crate) fn teardown_snapfire(&mut self, entity: Entity, full: bool) {
        self.mortimer_kisses_ends(entity, Target::None);
        let mut dropped_hops = Vec::new();
        self.snapfire.hops.retain(|h| {
            let keep = h.jumper != entity && (!full || h.caster != entity);
            if !keep {
                dropped_hops.push((h.caster, h.jumper));
            }
            keep
        });
        for (caster, jumper) in dropped_hops {
            self.clear_cookie_hop_stun(caster, jumper);
        }
        self.snapfire.shredders.retain(|s| s.owner != entity);
        if full {
            self.snapfire.blasts.retain(|blast| blast.caster != entity);
        }
        let mut released = Vec::new();
        self.snapfire.gobbles.retain(|g| {
            if g.owner == entity || g.passenger == entity {
                released.push(*g);
                false
            } else {
                true
            }
        });
        for g in released {
            self.release_gobble(&g);
        }
        let mut glob_passengers = Vec::new();
        self.snapfire.globs.retain_mut(|g| {
            if g.passenger == Some(entity) {
                glob_passengers.push((entity, g.target_pos));
                g.passenger = None;
            }
            if full && g.owner == entity {
                if let Some(p) = g.passenger.take() {
                    glob_passengers.push((p, g.target_pos));
                }
                false
            } else {
                true
            }
        });
        for (p, at) in glob_passengers {
            self.release_gobble_unit(p, at);
        }
    }
}
