//! Queen of Pain's abilities: Shadow Strike, Blink, Scream of Pain, Sonic Wave, and Succubus.

use bota_core::{Control, ModifierKind, Talent, clamp_to_map, move_towards, rules};
use bota_proto::{AbilityId, Angle, DamageKind, EffectId, Fixed, Inflictor, Target, Vec2};

use super::ground_wave::{offset_by_milli, unit_dir_milli};
use crate::engine::Entity;
use crate::game::{
    AreaQuery, GroundWave, Hit, Pierce, TrackingPayload, TrackingProjectile, WavePayload,
    WaveShape, World,
};

impl World {
    /// Casts Shadow Strike at `target` (Aghanim's Scepter also throws daggers in `aoe_radius`).
    pub(crate) fn cast_shadow_strike(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if level > rules::SHADOW_STRIKE_INITIAL_DAMAGE.len() || !self.alive(caster) {
            return false;
        }
        let ab = AbilityId::SHADOW_STRIKE;
        let t_val = |v| self.talented(caster, v, level);
        let initial_damage =
            bota_core::ability_rank_value(&rules::SHADOW_STRIKE_INITIAL_DAMAGE, level);
        let dot_damage = bota_core::ability_rank_value(&rules::SHADOW_STRIKE_DOT_DAMAGE, level);
        let slow_pct = bota_core::ability_rank_value(&rules::SHADOW_STRIKE_SLOW_PCT, level)
            .unsigned_abs()
            .min(100) as u8;
        let interval_ticks = t_val(rules::SHADOW_STRIKE_INTERVAL_VALUE)
            .secs()
            .ticks()
            .clamp(1, u32::from(u16::MAX)) as u16;
        let scepter_scream = t_val(rules::SHADOW_STRIKE_GENERATE_SCREAM_VALUE).trunc() > 0;
        let base_aoe = t_val(rules::SHADOW_STRIKE_AOE_VALUE).trunc();
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);

        let (primary_unit, from, target_pos, side) = if base_aoe > 0
            && matches!(target, Target::Pos(_))
        {
            let Some((from, to, side)) = self.validate_point_cast(caster, ab, target, None) else {
                return false;
            };
            (None, from, to, side)
        } else {
            let Some((on, false)) =
                self.resolve_ability_unit_target(caster, ab, target, None, true)
            else {
                return false;
            };
            if !self.spell_reaches(ab, on) {
                return false;
            }
            let (Some(from), Some(target_pos), Some(side)) = (
                self.pos(caster),
                self.pos(on),
                self.team.get(caster).copied(),
            ) else {
                return false;
            };
            (Some(on), from, target_pos, side)
        };

        let reflected = self.item_wave_c.reflecting;
        let cast_level = (level + 1) as u8;
        let make = |target: Entity, last_pos: Vec2, primary: bool| TrackingProjectile {
            owner: caster,
            target,
            last_pos,
            speed: rules::SHADOW_STRIKE_PROJECTILE_SPEED,
            disjointable: true,
            payload: TrackingPayload::QopDagger {
                initial_damage,
                dot_damage,
                slow_pct,
                duration_ticks: rules::SHADOW_STRIKE_DURATION_TICKS,
                interval_ticks,
                damage_amp_bp,
                primary,
                scepter_scream,
                source_team: side,
                level: cast_level,
                reflected,
            },
        };
        if let Some(on) = primary_unit {
            self.spawn_tracking_projectile(from, side, make(on, target_pos, true));
        }
        if base_aoe > 0 {
            let radius = self.widened_of(caster, base_aoe);
            for other in self.area_targets(
                AreaQuery::enemies(side, target_pos, radius, Pierce::Bkb).seen_by(side),
            ) {
                if Some(other) != primary_unit
                    && self.can_see_of(caster, other)
                    && self.spell_reaches(AbilityId::SHADOW_STRIKE, other)
                    && let Some(pos) = self.pos(other)
                {
                    self.spawn_tracking_projectile(from, side, make(other, pos, false));
                }
            }
        }
        true
    }

    /// Resolves a Shadow Strike dagger arriving at its target.
    pub(crate) fn qop_dagger_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::QopDagger {
            initial_damage,
            dot_damage,
            slow_pct,
            duration_ticks,
            interval_ticks,
            damage_amp_bp,
            primary,
            scepter_scream,
            source_team,
            level,
            reflected,
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::SHADOW_STRIKE;
        self.emit_projectile_landed(
            missile,
            Inflictor::Ability(ab),
            proj.owner,
            proj.target,
            proj.last_pos,
        );
        if self.is_spell_blocked(proj.target, false) {
            return;
        }
        if primary
            && self.check_ability_spell_shield(
                proj.owner,
                proj.target,
                ab,
                level,
                source_team,
                reflected,
            )
        {
            return;
        }
        let (has_ss, has_sc) = self.modifiers.get(proj.target).map_or((false, false), |m| {
            let ss = m
                .active()
                .any(|h| matches!(h.kind, ModifierKind::ShadowStrike { .. }));
            let sc = m.active().any(|h| {
                matches!(
                    h.kind,
                    ModifierKind::ShadowStrike {
                        scepter_scream: true,
                        ..
                    }
                )
            });
            (ss, sc)
        });
        if has_ss && (has_sc || scepter_scream) {
            self.emit_scepter_shadow_strike_scream(proj.owner, proj.target);
        }
        self.push_spell_hit(
            Some(proj.owner),
            ab,
            proj.target,
            initial_damage,
            DamageKind::Magical,
            damage_amp_bp,
        );
        let kind = ModifierKind::ShadowStrike {
            slow_pct,
            tick_damage: dot_damage,
            interval_ticks,
            since: self.tick,
            scepter_scream,
            damage_amp_bp,
        };
        self.apply_ability_stat_mod(
            proj.target,
            kind,
            Some(proj.owner),
            ab,
            Some(duration_ticks),
        );
    }

    /// Emits a Scream of Pain centered on `origin_hero` at Queen of Pain's current Scream of Pain
    /// level (if learned >= 1), triggered by Scepter Shadow Strike ending/dispelled/re-applied.
    pub(crate) fn emit_scepter_shadow_strike_scream(
        &mut self,
        caster: Entity,
        origin_hero: Entity,
    ) {
        if !self.is_non_illusion_hero(origin_hero) || !self.alive(origin_hero) {
            return;
        }
        let lvl = self.carried_level(caster, AbilityId::SCREAM_OF_PAIN);
        if lvl > 0
            && let Some(center) = self.pos(origin_hero)
        {
            self.launch_scream_of_pain(caster, center, usize::from(lvl - 1), false);
        }
    }

    /// Bonus attack speed granted by L10 talent (`+35`) when attacking a unit with Shadow Strike.
    pub(crate) fn shadow_strike_attack_speed_bonus(
        &self,
        attacker: Entity,
        target: Option<Entity>,
    ) -> i32 {
        let Some(target) = target else {
            return 0;
        };
        let has_t = self
            .abilities
            .get(attacker)
            .is_some_and(|b| b.has_talent(Talent::ShadowStrikeAttackSpeed));
        let struck = has_t
            && self.modifiers.get(target).is_some_and(|m| {
                let debuff_immune = crate::game::has_debuff_immunity(m);
                m.active().any(|h| {
                    matches!(h.kind, ModifierKind::ShadowStrike { .. })
                        && !crate::game::modifier_suppressed_by_immunity(h, debuff_immune)
                })
            });
        if struck {
            self.talented(attacker, rules::SHADOW_STRIKE_ATTACK_SPEED_VALUE, 0)
                .int()
        } else {
            0
        }
    }

    /// Casts Queen of Pain's Blink to `target`, disjointing projectiles and (with Shard)
    /// releasing sonic booms at both departure and arrival positions.
    pub(crate) fn cast_qop_blink(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if level > rules::QOP_BLINK_RANGE.len() || !self.alive(caster) || self.rooted(caster) {
            return false;
        }
        let Target::Pos(pos) = target else {
            return false;
        };
        let Some(from) = self.pos(caster) else {
            return false;
        };
        let max_r = rules::units(self.reach_of(
            caster,
            bota_core::ability_rank_value(&rules::QOP_BLINK_RANGE, level),
        ));
        let min_r = rules::units(rules::QOP_BLINK_MIN_RANGE);
        let aim = clamp_to_map(if from == pos {
            let f = self
                .transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing);
            bota_core::point_ahead(from, f, min_r)
        } else if !from.within(pos, max_r) {
            move_towards(from, pos, max_r)
        } else if from.within(pos, min_r) {
            move_towards(from, pos, min_r)
        } else {
            pos
        });
        let Some(landing) = self.blink_on_line(caster, from, aim) else {
            return false;
        };

        let t_val = |v| self.talented(caster, v, level);
        let dmg = t_val(rules::QOP_BLINK_SHARD_DAMAGE_VALUE).trunc();
        let sil = t_val(rules::QOP_BLINK_SHARD_DURATION_VALUE).secs().ticks();
        let aoe = t_val(rules::QOP_BLINK_SHARD_AOE_VALUE).trunc();
        if dmg > 0 && aoe > 0 {
            self.emit_blink_shard_boom(caster, from, aoe, dmg, sil);
            self.emit_blink_shard_boom(caster, landing, aoe, dmg, sil);
        }
        true
    }

    fn emit_blink_shard_boom(
        &mut self,
        caster: Entity,
        center: Vec2,
        base_aoe: i32,
        damage: i32,
        silence_ticks: u32,
    ) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let radius = self.widened_of(caster, base_aoe);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let ab = AbilityId::QOP_BLINK;
        let sil = ModifierKind::Control {
            control: Control::Silence,
            effect: EffectId::SILENCED,
        };
        for victim in self.area_targets(AreaQuery::enemies(side, center, radius, Pierce::NoBkb)) {
            self.push_spell_hit(Some(caster), ab, victim, damage, DamageKind::Magical, amp);
            if silence_ticks > 0 {
                self.apply_ability_mod(victim, sil, Some(caster), ab, Some(silence_ticks));
            }
        }
    }

    /// Casts Scream of Pain (instant radial shriek launching non-disjointable homing projectiles).
    pub(crate) fn cast_scream_of_pain(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Some(from) = self.pos(caster) else {
            return false;
        };
        self.launch_scream_of_pain(caster, from, level, true);
        true
    }

    fn launch_scream_of_pain(
        &mut self,
        caster: Entity,
        center: Vec2,
        level: usize,
        reflect_to_self: bool,
    ) {
        let Some(side) = self.team.get(caster).copied() else {
            return;
        };
        let radius = self.widened_of(caster, rules::SCREAM_OF_PAIN_RADIUS);
        let damage = self
            .talented(caster, rules::SCREAM_OF_PAIN_DAMAGE_VALUE, level)
            .int();
        let damage_amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for target in self.area_targets(AreaQuery::enemies(side, center, radius, Pierce::Bkb)) {
            if let Some(last_pos) = self.pos(target) {
                let proj = TrackingProjectile {
                    owner: caster,
                    target,
                    last_pos,
                    speed: rules::SCREAM_OF_PAIN_PROJECTILE_SPEED,
                    disjointable: false,
                    payload: TrackingPayload::ScreamBolt {
                        damage,
                        damage_amp_bp,
                        reflect_to_self,
                    },
                };
                self.spawn_tracking_projectile(center, side, proj);
            }
        }
    }

    /// Resolves a Scream of Pain projectile landing on its target.
    pub(crate) fn scream_bolt_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::ScreamBolt {
            damage,
            damage_amp_bp,
            reflect_to_self,
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::SCREAM_OF_PAIN;
        let with = Inflictor::Ability(ab);
        self.emit_projectile_landed(missile, with, proj.owner, proj.target, proj.last_pos);
        if self.is_spell_blocked(proj.target, false) {
            return;
        }
        self.push_spell_hit(
            Some(proj.owner),
            ab,
            proj.target,
            damage,
            DamageKind::Magical,
            damage_amp_bp,
        );

        // 7.42 Self-Reflect: 25% of pre-reduction damage dealt to real enemy heroes is reflected
        // back to Queen of Pain as non-lethal reflected damage (no lifesteal).
        if reflect_to_self
            && self.is_non_illusion_hero(proj.target)
            && !self.is_spell_blocked(proj.owner, false)
        {
            let reflected = damage * rules::SCREAM_OF_PAIN_SELF_REFLECT_PCT / 100;
            if reflected > 0 {
                self.push_sparing_reflected_hit(
                    Some(proj.owner),
                    proj.owner,
                    reflected,
                    DamageKind::Magical,
                    Some(with),
                );
            }
        }
    }

    /// Casts Sonic Wave towards `target` (directional expanding cone, Pure damage, pierces BKB).
    pub(crate) fn cast_sonic_wave(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let Target::Pos(spot) = target else {
            return false;
        };
        let (Some(from), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return false;
        };
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        let (dir_x_milli, dir_y_milli, facing) = unit_dir_milli(from, spot, fallback);
        let aoe = self.aoe_bonus_of(caster);
        let kb_ticks = rules::SONIC_WAVE_KNOCKBACK_TICKS.min(u32::from(u16::MAX)) as u16;
        let rate = rules::SONIC_WAVE_TICK_RATE_TICKS.clamp(1, u32::from(u16::MAX)) as u16;
        let wave = GroundWave {
            owner: caster,
            origin: from,
            dir_x_milli,
            dir_y_milli,
            traveled: 0,
            max_distance: rules::SONIC_WAVE_DISTANCE,
            speed: rules::SONIC_WAVE_SPEED,
            shape: WaveShape::ExpandingCone {
                start_radius: rules::SONIC_WAVE_STARTING_AOE,
                end_radius: bota_core::widened(rules::SONIC_WAVE_FINAL_AOE, aoe),
            },
            pierces_immunity: true,
            struck: Vec::new(),
            payload: WavePayload::SonicWave {
                total_damage: self
                    .talented(caster, rules::SONIC_WAVE_DAMAGE_VALUE, level)
                    .int(),
                damage_amp_bp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Pure),
                knockback_distance: bota_core::widened(rules::SONIC_WAVE_KNOCKBACK_DISTANCE, aoe),
                knockback_ticks: kb_ticks,
                tick_rate_ticks: rate,
            },
        };
        self.spawn_ground_wave(facing, side, wave);
        true
    }

    /// Applies Sonic Wave's 1.4s Pure DoT and 1.4s knockback modifiers to `victim`.
    pub(crate) fn apply_sonic_wave_hit(&mut self, victim: Entity, wave: &GroundWave) {
        let WavePayload::SonicWave {
            total_damage,
            damage_amp_bp,
            knockback_distance,
            knockback_ticks,
            tick_rate_ticks,
        } = wave.payload
        else {
            return;
        };
        let dur = Some(u32::from(knockback_ticks));
        let total_beats = ((knockback_ticks / tick_rate_ticks.max(1)).saturating_sub(1)).max(1);
        let dmg = ModifierKind::SonicWaveDamage {
            total_damage,
            tick_rate_ticks,
            total_beats,
            beats_done: 0,
            since: self.tick,
            damage_amp_bp,
        };
        let kb_resist = self.stats.get(victim).map_or(0, |s| s.knockback_resist_bp);
        let effective_distance = (i64::from(knockback_distance)
            * i64::from((rules::NOMINAL_BP - kb_resist).max(0))
            / i64::from(rules::NOMINAL_BP)) as i32;
        let kb = ModifierKind::SonicWaveKnockback {
            dir_x_milli: wave.dir_x_milli as i16,
            dir_y_milli: wave.dir_y_milli as i16,
            distance: effective_distance,
            total_ticks: knockback_ticks,
            step_done: 0,
        };
        let ab = AbilityId::SONIC_WAVE;
        self.apply_ability_mod(victim, dmg, Some(wave.owner), ab, dur);
        self.apply_ability_mod(victim, kb, Some(wave.owner), ab, dur);
    }

    /// Deals one Pure damage beat of Sonic Wave (pierces Debuff Immunity).
    pub(crate) fn push_sonic_wave_tick(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: i32,
        damage_amp_bp: i32,
    ) {
        if amount <= 0 || self.is_spell_blocked(target, true) {
            return;
        }
        let with = Some(Inflictor::Ability(AbilityId::SONIC_WAVE));
        let hit = Hit::spell(
            source,
            with,
            target,
            amount,
            DamageKind::Pure,
            damage_amp_bp,
        );
        self.hits
            .push_back(hit.with_pierces(true).with_pierces_immunity(true));
    }

    /// Steps Sonic Wave knockback by one tick on `entity` (forced movement only, no stun).
    pub(crate) fn step_sonic_wave_knockback(
        &mut self,
        entity: Entity,
        dir_x_milli: i16,
        dir_y_milli: i16,
        distance: i32,
        total_ticks: u16,
        step_done: u16,
    ) {
        if !self.alive(entity)
            || total_ticks == 0
            || step_done >= total_ticks
            || self.held_by_hook(entity)
            || self.push.contains(entity)
            || self.is_out_of_world(entity)
            || self.is_cycloned(entity)
            || self.stats.get(entity).is_some_and(|s| s.forced_move_immune)
        {
            return;
        }
        let (d, t, s) = (
            i64::from(distance),
            i64::from(total_ticks),
            i64::from(step_done),
        );
        let delta = (d * (s + 1) / t - d * s / t) as i32;
        let Some(pos) = (delta > 0).then(|| self.pos(entity)).flatten() else {
            return;
        };
        let desired = clamp_to_map(offset_by_milli(
            pos,
            i32::from(dir_x_milli),
            i32::from(dir_y_milli),
            delta,
        ));
        let landed = if self.landing_clear(entity, desired) {
            Some(desired)
        } else {
            self.open_ground_back(entity, pos, desired)
        };
        if let (Some(landed), Some(t)) = (landed, self.transform.get_mut(entity)) {
            t.pos = landed;
        }
    }

    /// Whether `entity` has an active (unbroken) Succubus innate.
    pub(crate) fn has_active_succubus(&self, entity: Entity) -> bool {
        self.wears(entity, ModifierKind::Succubus) && !self.broken(entity)
    }

    /// Proximity-scaled Succubus spell lifesteal in basis points (`100 bp = 1%`).
    pub(crate) fn succubus_lifesteal_bp(&self, caster: Entity, victim: Entity) -> i32 {
        if !self.has_active_succubus(caster) {
            return 0;
        }
        let (Some(a), Some(b)) = (self.pos(caster), self.pos(victim)) else {
            return rules::SUCCUBUS_FAR_LIFESTEAL_PCT * 100;
        };
        let dx = i64::from(a.x.raw) - i64::from(b.x.raw);
        let dy = i64::from(a.y.raw) - i64::from(b.y.raw);
        let dist = ((dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy)) as u64).isqrt()
            as i64
            >> Fixed::FRAC_BITS) as i32;
        let aoe = self.aoe_bonus_of(caster);
        bota_core::succubus_lifesteal_bp(
            dist,
            bota_core::widened(rules::SUCCUBUS_CLOSE_RADIUS, aoe),
            bota_core::widened(rules::SUCCUBUS_MAX_RADIUS, aoe),
            rules::SUCCUBUS_CLOSE_LIFESTEAL_PCT,
            rules::SUCCUBUS_FAR_LIFESTEAL_PCT,
        )
    }
}
