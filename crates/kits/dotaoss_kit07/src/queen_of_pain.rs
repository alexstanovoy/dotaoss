use dotaoss_core::{Control, ModifierKind, clamp_to_map, move_towards, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Inflictor, Target, Vec2};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::period_of;
use dotaoss_sim::game::systems::ground_wave::{offset_by_milli, unit_dir_milli};
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, GroundWave, Hit, Pierce, TrackingPayload, TrackingProjectile,
    WENT_OFF, WavePayload, WaveShape, World,
};

#[dotaoss_derive::kit(QueenOfPainKit)]
impl World {
    /// Casts Shadow Strike at `target` (Aghanim's Scepter also throws daggers in `aoe_radius`).
    pub fn cast_shadow_strike(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if level > rules::SHADOW_STRIKE_INITIAL_DAMAGE.len() || !self.alive(caster) {
            return None;
        }
        let ab = AbilityId::SHADOW_STRIKE;
        let t_val = |v| self.talented(caster, v, level);
        let initial_damage =
            dotaoss_core::ability_rank_value(&rules::SHADOW_STRIKE_INITIAL_DAMAGE, level);
        let dot_damage = dotaoss_core::ability_rank_value(&rules::SHADOW_STRIKE_DOT_DAMAGE, level);
        let slow_pct = dotaoss_core::ability_rank_value(&rules::SHADOW_STRIKE_SLOW_PCT, level)
            .unsigned_abs()
            .min(100) as u8;
        let period = period_of(t_val(rules::SHADOW_STRIKE_INTERVAL_VALUE).secs().ticks());
        let scepter_scream = t_val(rules::SHADOW_STRIKE_GENERATE_SCREAM_VALUE).trunc() > 0;
        let base_aoe = t_val(rules::SHADOW_STRIKE_AOE_VALUE).trunc();

        let (primary_unit, from, target_pos, side) =
            if base_aoe > 0 && matches!(target, Target::Pos(_)) {
                let (from, to, side) = self.validate_point_cast(caster, ab, target, None)?;
                (None, from, to, side)
            } else {
                let Some((on, false)) =
                    self.resolve_ability_unit_target(caster, ab, target, None, true)
                else {
                    return None;
                };
                if !self.spell_reaches(ab, on) {
                    return None;
                }
                let (Some(from), Some(target_pos), Some(side)) = (
                    self.pos(caster),
                    self.pos(on),
                    self.team.get(caster).copied(),
                ) else {
                    return None;
                };
                (Some(on), from, target_pos, side)
            };

        let reflected = self.is_reflecting_cast();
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
                period,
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
            let radius = self.ability_reach(caster, AbilityId::SHADOW_STRIKE, base_aoe);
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
        WENT_OFF
    }

    /// Resolves a Shadow Strike dagger arriving at its target.
    pub fn qop_dagger_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::QopDagger {
            initial_damage,
            dot_damage,
            slow_pct,
            duration_ticks,
            period,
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
        self.emit_projectile_landed(missile, &proj, proj.last_pos);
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
        self.magic_hit(proj.owner, ab, proj.target, initial_damage);
        let kind = ModifierKind::ShadowStrike {
            slow_pct,
            tick_damage: dot_damage,
            period,
            since: self.tick,
            scepter_scream,
        };
        self.lay_stat_mod(proj.target, kind, proj.owner, ab, duration_ticks);
    }

    /// Emits a Scream of Pain centered on `origin_hero` at Queen of Pain's current Scream of Pain
    /// level (if learned >= 1), triggered by Scepter Shadow Strike ending/dispelled/re-applied.
    pub fn emit_scepter_shadow_strike_scream(&mut self, caster: Entity, origin_hero: Entity) {
        if !self.is_non_illusion_hero(origin_hero) || !self.alive(origin_hero) {
            return;
        }
        // The Scepter that promised the scream at the cast must still be there to give it.
        let strike =
            dotaoss_core::Rank::learned(self.carried_level(caster, AbilityId::SHADOW_STRIKE))
                .map_or(0, |rank| rank.level() - 1);
        let screams = rules::SHADOW_STRIKE_GENERATE_SCREAM_VALUE;
        if self.talented(caster, screams, usize::from(strike)).trunc() <= 0 {
            return;
        }
        let lvl = self.carried_level(caster, AbilityId::SCREAM_OF_PAIN);
        if lvl > 0
            && let Some(center) = self.pos(origin_hero)
        {
            self.launch_scream_of_pain(caster, center, usize::from(lvl - 1), true);
        }
    }

    /// Casts Queen of Pain's Blink to `target`, disjointing projectiles and (with Shard)
    /// releasing sonic booms at both departure and arrival positions.
    pub fn cast_qop_blink(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if level > rules::QOP_BLINK_RANGE.len() || !self.alive(caster) || self.rooted(caster) {
            return None;
        }
        let Target::Pos(pos) = target else {
            return None;
        };
        let from = self.pos(caster)?;
        let max_r = rules::units(self.reach_of(
            caster,
            dotaoss_core::ability_rank_value(&rules::QOP_BLINK_RANGE, level),
        ));
        let min_r = rules::units(rules::QOP_BLINK_MIN_RANGE);
        let aim = clamp_to_map(if from == pos {
            let f = self.facing_of(caster);
            dotaoss_core::point_ahead(from, f, min_r)
        } else if !from.within(pos, max_r) {
            move_towards(from, pos, max_r)
        } else if from.within(pos, min_r) {
            dotaoss_core::point_along(from, pos, min_r)
        } else {
            pos
        });
        let landing = self.blink_on_line(caster, from, aim)?;

        let t_val = |v| self.talented(caster, v, level);
        let dmg = t_val(rules::QOP_BLINK_SHARD_DAMAGE_VALUE).trunc();
        let sil = t_val(rules::QOP_BLINK_SHARD_DURATION_VALUE).secs().ticks();
        let aoe = t_val(rules::QOP_BLINK_SHARD_AOE_VALUE).trunc();
        if dmg > 0 && aoe > 0 {
            self.emit_blink_shard_boom(caster, from, aoe, dmg, sil);
            self.emit_blink_shard_boom(caster, landing, aoe, dmg, sil);
        }
        WENT_OFF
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
        let radius = self.ability_reach(caster, AbilityId::QOP_BLINK, base_aoe);
        let ab = AbilityId::QOP_BLINK;
        let sil = ModifierKind::Control {
            control: Control::Silence,
            effect: EffectId::SILENCED,
        };
        for victim in self.area_targets(AreaQuery::enemies(side, center, radius, Pierce::NoBkb)) {
            self.magic_hit(caster, ab, victim, damage);
            if silence_ticks > 0 {
                self.lay_mod(victim, sil, caster, ab, silence_ticks);
            }
        }
    }

    /// Casts Scream of Pain (instant radial shriek launching non-disjointable homing projectiles).
    pub fn cast_scream_of_pain(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let from = self.pos(caster)?;
        self.launch_scream_of_pain(caster, from, level, true);
        WENT_OFF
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
        let radius = self.ability_reach(
            caster,
            AbilityId::SCREAM_OF_PAIN,
            rules::SCREAM_OF_PAIN_RADIUS,
        );
        let damage = self
            .talented(caster, rules::SCREAM_OF_PAIN_DAMAGE_VALUE, level)
            .trunc();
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
                        reflect_to_self,
                    },
                };
                self.spawn_tracking_projectile(center, side, proj);
            }
        }
    }

    /// Resolves a Scream of Pain projectile landing on its target.
    pub fn scream_bolt_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        let TrackingPayload::ScreamBolt {
            damage,
            reflect_to_self,
        } = proj.payload
        else {
            return;
        };
        let ab = AbilityId::SCREAM_OF_PAIN;
        let with = Inflictor::Ability(ab);
        self.emit_projectile_landed(missile, &proj, proj.last_pos);
        if self.is_spell_blocked(proj.target, false) {
            return;
        }
        let landed_before = self.landed.len();
        self.resolve_single_hit_now(Hit::spell_damage(
            Some(proj.owner),
            dotaoss_core::Credit::Ability(ab),
            proj.target,
            damage,
            DamageKind::Magical,
        ));
        if self.landed.len() > landed_before {
            let felt: Vec<_> = self.landed.iter().skip(landed_before).copied().collect();
            self.steal_spell_life(&felt);
            for blow in self.landed.iter_mut().skip(landed_before) {
                blow.spell_lifestolen = true;
            }
        }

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
    pub fn cast_sonic_wave(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level.min(2), cast.target);
        if !self.alive(caster) {
            return None;
        }
        let Target::Pos(spot) = target else {
            return None;
        };
        let (Some(from), Some(side)) = (self.pos(caster), self.team.get(caster).copied()) else {
            return None;
        };
        let fallback = self.facing_of(caster);
        let (dir_x_milli, dir_y_milli, facing) = unit_dir_milli(from, spot, fallback);
        let kb_ticks = rules::SONIC_WAVE_KNOCKBACK_TICKS.min(u32::from(u16::MAX)) as u16;
        let rate = rules::SONIC_WAVE_TICK_RATE_TICKS.clamp(1, u32::from(u16::MAX)) as u16;
        let mut wave = GroundWave::new(
            caster,
            from,
            (dir_x_milli, dir_y_milli),
            rules::SONIC_WAVE_DISTANCE,
            rules::SONIC_WAVE_SPEED,
            WaveShape::ExpandingCone {
                start_radius: rules::SONIC_WAVE_STARTING_AOE,
                end_radius: self.ability_reach_units(
                    caster,
                    AbilityId::SONIC_WAVE,
                    rules::SONIC_WAVE_FINAL_AOE,
                ),
            },
            WavePayload::SonicWave {
                total_damage: self
                    .talented(caster, rules::SONIC_WAVE_DAMAGE_VALUE, level)
                    .trunc(),
                knockback_distance: self.ability_reach_units(
                    caster,
                    AbilityId::SONIC_WAVE,
                    rules::SONIC_WAVE_KNOCKBACK_DISTANCE,
                ),
                knockback_ticks: kb_ticks,
                tick_rate_ticks: rate,
            },
        );
        wave.pierces_immunity = true;
        self.spawn_ground_wave(facing, side, wave);
        WENT_OFF
    }

    /// Applies Sonic Wave's 1.4s Pure DoT and 1.4s knockback modifiers to `victim`.
    pub fn apply_sonic_wave_hit(&mut self, victim: Entity, wave: &GroundWave) {
        let WavePayload::SonicWave {
            total_damage,
            knockback_distance,
            knockback_ticks,
            tick_rate_ticks,
        } = wave.payload
        else {
            return;
        };
        let dur = Some(u32::from(knockback_ticks));
        let total_beats = (knockback_ticks / tick_rate_ticks.max(1)).max(1);
        let first = dotaoss_core::sonic_wave_tick_damage(total_damage, 0, u32::from(total_beats));
        self.push_sonic_wave_tick(Some(wave.owner), victim, first);
        let dmg = ModifierKind::SonicWaveDamage {
            total_damage,
            tick_rate_ticks,
            total_beats,
            beats_done: 1,
            since: self.tick,
        };
        let step = dotaoss_core::per_tick(rules::units(wave.speed));
        let prev_traveled = (wave.traveled - step).max(dotaoss_proto::Fixed::ZERO);
        let wave_center = offset_by_milli(
            wave.origin,
            wave.dir_x_milli,
            wave.dir_y_milli,
            prev_traveled.to_int(),
        );
        let kb = ModifierKind::SonicWaveKnockback {
            dir_x_milli: wave.dir_x_milli as i16,
            dir_y_milli: wave.dir_y_milli as i16,
            distance: 0,
            total_ticks: knockback_ticks,
            step_done: 0,
        };
        let ab = AbilityId::SONIC_WAVE;
        self.apply_ability_mod(victim, dmg, Some(wave.owner), ab, dur);
        self.apply_ability_mod(victim, kb, Some(wave.owner), ab, dur);
        self.push_sonic_wave_victim(
            wave.owner,
            victim,
            wave_center,
            knockback_distance,
            u32::from(knockback_ticks),
        );
    }

    fn push_sonic_wave_victim(
        &mut self,
        source: Entity,
        victim: Entity,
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
        let aim = clamp_to_map(dotaoss_core::point_ahead(
            vpos,
            facing,
            rules::units(distance),
        ));
        let step_raw = (i64::from(rules::units(distance).raw) + i64::from(duration_ticks) - 1)
            / i64::from(duration_ticks);
        let speed = dotaoss_proto::Fixed {
            raw: (step_raw * i64::from(rules::TICKS_PER_SECOND)) as i32,
        };
        let mut push = self
            .push_from(
                source,
                Inflictor::Ability(AbilityId::SONIC_WAVE),
                [vpos, aim],
                speed,
            )
            .with_clock(self.tick, duration_ticks);
        push.kind = dotaoss_sim::game::PushKind::Displace;
        self.start_forced_motion(victim, push);
    }

    /// Deals one Pure damage beat of Sonic Wave (pierces Debuff Immunity).
    pub fn push_sonic_wave_tick(
        &mut self,
        source: Option<Entity>,
        target: Entity,
        amount: dotaoss_core::Damage,
    ) {
        if amount == dotaoss_core::Damage::ZERO || self.is_spell_blocked(target, true) {
            return;
        }
        let hit = Hit::spell_damage(
            source,
            dotaoss_core::Credit::Ability(AbilityId::SONIC_WAVE),
            target,
            amount,
            DamageKind::Pure,
        );
        self.hits
            .push_back(hit.with_pierces(true).with_pierces_immunity(true));
    }
}
