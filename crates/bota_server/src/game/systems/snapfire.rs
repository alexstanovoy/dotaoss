//! Snapfire (`npc_dota_hero_snapfire`) abilities: Scatterblast, Firesnap Cookie, Lil' Shredder,
//! Gobble Up / Spit Out (Scepter), Mortimer Kisses, and Boomstick (innate).

use bota_core::heroes::snapfire::{
    BOOMSTICK_DATA, FIRESNAP_COOKIE_DATA, GOBBLE_UP_DATA, LIL_SHREDDER_DATA, MORTIMER_KISSES_DATA,
    SCATTERBLAST_DATA, SPIT_CREEP_DATA,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, facing_towards,
    isqrt64, move_towards, point_ahead, rules,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
    Vec2,
};

use crate::engine::Entity;
use crate::game::{
    CookieHop, CooldownAdjust, GobbleBelly, GroundZone, HitEffect, LilShredderState,
    MAX_COOKIE_HOPS, MAX_GOBBLES, MAX_KISSES_CHANNELS, MAX_MAGMA_GLOBS, MAX_SHREDDERS, MagmaGlob,
    MortimerChannel, RemovalReason, World,
};

impl World {
    /// Innate — Boomstick: returns bonus flat attack damage (0..35% of `base_damage`) scaled
    /// inversely by distance between `attacker` and `target` (`distance_threshold_min`..`max`).
    /// Respects Break and excludes illusions.
    pub(crate) fn boomstick_bonus_damage(
        &self,
        attacker: Entity,
        target: Entity,
        base_damage: i32,
    ) -> i32 {
        if base_damage <= 0
            || self.broken(attacker)
            || self.wears_illusion(attacker)
            || !self.has_ability_or_innate(attacker, Ab::BOOMSTICK)
        {
            return 0;
        }
        let (Some(apos), Some(tpos)) = (self.pos(attacker), self.pos(target)) else {
            return 0;
        };
        let dist_raw = isqrt64((tpos - apos).length_squared());
        let min_d = i64::from(
            rules::units(self.ab_int(attacker, BOOMSTICK_DATA, "distance_threshold_min", 0)).raw,
        );
        let max_d = i64::from(
            rules::units(self.ab_int(attacker, BOOMSTICK_DATA, "distance_threshold_max", 0)).raw,
        )
        .max(min_d + 1);
        let amp_min = i64::from(self.ab_int(attacker, BOOMSTICK_DATA, "damage_amp_min", 0));
        let amp_max = i64::from(self.ab_int(attacker, BOOMSTICK_DATA, "damage_amp_max", 0));
        let amp_pct = if dist_raw <= min_d {
            amp_max
        } else if dist_raw >= max_d {
            amp_min
        } else {
            amp_min + (amp_max - amp_min) * (max_d - dist_raw) / (max_d - min_d)
        };
        (i64::from(base_damage) * amp_pct / 100).max(0) as i32
    }

    /// Q — Scatterblast: cone blast dealing Magical damage (hits BKB in 7.42) + 100% MS/AS slow.
    /// Enemies within `point_blank_range` (450) take bonus damage (+25%, +85% with Shard) and
    /// +50% slow duration; Shard adds point-blank knockback + 1.4s stun; L20 talent adds knockback.
    pub(crate) fn cast_scatterblast(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((from, raw_to, _)) =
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
        let start_r = self.ab_int(caster, SCATTERBLAST_DATA, "blast_width_initial", level);
        let end_r = self.ab_int(caster, SCATTERBLAST_DATA, "blast_width_end", level);

        let victims = self.enemies_in_cone(caster, from, dir, cast_range, start_r, end_r, true);
        self.scatterblast_targets(caster, level, from, victims);
        true
    }

    fn scatterblast_targets(
        &mut self,
        caster: Entity,
        level: usize,
        from: Vec2,
        victims: Vec<Entity>,
    ) {
        let base_dmg = self.ab_int(caster, SCATTERBLAST_DATA, "damage", level);
        let pb_range =
            rules::units(self.ab_int(caster, SCATTERBLAST_DATA, "point_blank_range", level));
        let pb_dmg_pct = self.ab_int(
            caster,
            SCATTERBLAST_DATA,
            "point_blank_dmg_bonus_pct",
            level,
        );
        let shard_pb_pct = self.ab_int(
            caster,
            SCATTERBLAST_DATA,
            "shard_bonus_point_blank_dmg_pct",
            level,
        );
        let shard_kb_dist =
            self.ab_int(caster, SCATTERBLAST_DATA, "shard_knockback_distance", level);
        let shard_kb_ticks =
            self.ab_ticks(caster, SCATTERBLAST_DATA, "shard_knockback_duration", level);
        let shard_stun_ticks =
            self.ab_ticks(caster, SCATTERBLAST_DATA, "shard_stun_duration", level);
        let talent_kb_ticks = self.ab_ticks(caster, SCATTERBLAST_DATA, "knockback_duration", level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);
        for v in victims {
            let point_blank = self.pos(v).is_some_and(|p| p.within(from, pb_range));
            let dmg = if point_blank {
                base_dmg * (100 + pb_dmg_pct + shard_pb_pct) / 100
            } else {
                base_dmg
            };
            self.push_spell_hit(Some(caster), Ab::SCATTERBLAST, v, dmg, Dk::Magical, amp);

            if self.alive(v)
                && !self.is_debuff_immune(v)
                && !self.stats.get(v).is_some_and(|s| s.spell_immune)
            {
                self.slow_with_scatterblast(caster, v, level, point_blank);
                if point_blank && shard_stun_ticks > 0 {
                    self.apply_ability_mod(
                        v,
                        Mk::Stunned,
                        Some(caster),
                        Ab::SCATTERBLAST,
                        Some(shard_stun_ticks),
                    );
                }
                self.refresh_stats_of(v);

                if point_blank && shard_kb_dist > 0 && shard_kb_ticks > 0 {
                    self.push_unit_away(
                        caster,
                        v,
                        Ab::SCATTERBLAST,
                        from,
                        shard_kb_dist,
                        shard_kb_ticks,
                    );
                } else if talent_kb_ticks > 0 {
                    self.push_unit_away(caster, v, Ab::SCATTERBLAST, from, 250, talent_kb_ticks);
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
            .ab_ticks(caster, SCATTERBLAST_DATA, "debuff_duration", level)
            .max(1);
        let ms_slow = self
            .ab_int(caster, SCATTERBLAST_DATA, "movement_slow_pct", level)
            .clamp(0, 100) as i16;
        let as_slow = self
            .ab_int(caster, SCATTERBLAST_DATA, "attack_slow_pct", level)
            .clamp(0, 500) as i16;
        let pb_dur_pct = self.ab_int(
            caster,
            SCATTERBLAST_DATA,
            "point_blank_debuff_duration_pct",
            level,
        );
        let slow_ticks = if point_blank {
            debuff_ticks * (100 + pb_dur_pct.max(0) as u32) / 100
        } else {
            debuff_ticks
        };
        self.apply_ability_mod(
            v,
            Mk::StatMod {
                effect: Ef::SNAPFIRE_SCATTERBLAST_SLOW,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -ms_slow,
                    attack_speed: -as_slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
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
        self.heal_with_cookie(caster, jumper, level);
        let facing = self
            .transform
            .get(jumper)
            .map_or(Angle::default(), |t| t.facing);
        let jump_dist = self.ab_int(
            caster,
            FIRESNAP_COOKIE_DATA,
            "jump_horizontal_distance",
            level,
        );
        let jump_ticks = self
            .ab_ticks(caster, FIRESNAP_COOKIE_DATA, "jump_duration", level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        let impact_radius = self.ab_int(caster, FIRESNAP_COOKIE_DATA, "impact_radius", level);
        let impact_damage = self.ab_int(caster, FIRESNAP_COOKIE_DATA, "impact_damage", level);
        let stun_ticks = self
            .ab_ticks(caster, FIRESNAP_COOKIE_DATA, "impact_stun_duration", level)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        let end_pos = clamp_to_map(point_ahead(uc.to, facing, rules::units(jump_dist)));
        self.forget_walk(jumper);
        self.snapfire.hops.retain(|h| h.jumper != jumper);
        if self.snapfire.hops.len() >= MAX_COOKIE_HOPS {
            self.snapfire.hops.remove(0);
        }
        self.snapfire.hops.push(CookieHop {
            caster,
            jumper,
            team: uc.side,
            start_pos: uc.to,
            end_pos,
            total_ticks: jump_ticks,
            elapsed_ticks: 0,
            impact_radius,
            impact_damage,
            damage_amp_bp: amp,
            stun_ticks,
            shard_glob: self.has_shard(caster),
        });
        true
    }

    fn heal_with_cookie(&mut self, caster: Entity, jumper: Entity, level: usize) {
        let heal_amt = self.ab_int(caster, FIRESNAP_COOKIE_DATA, "target_heal", level);
        if heal_amt > 0 {
            let healed = super::restoration::heal(
                jumper,
                Fixed::from_int(heal_amt),
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (caster, Inflictor::Ability(Ab::FIRESNAP_COOKIE)),
                    jumper,
                    healed.to_int(),
                    0,
                );
            }
        }
    }

    /// E — Lil' Shredder: grants +300 AS, +160..400 attack range, 1.0 BAT, and 5 (or 7 with L15
    /// talent) rapid-fire attacks that deal fixed + scaled damage and stack -0.5 armor debuffs.
    pub(crate) fn cast_lil_shredder(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self
            .ab_ticks(caster, LIL_SHREDDER_DATA, "AbilityDuration", level)
            .max(1);
        let attacks = self
            .ab_int(caster, LIL_SHREDDER_DATA, "buffed_attacks", level)
            .clamp(1, 30) as u8;
        let base_damage = self.ab_int(caster, LIL_SHREDDER_DATA, "damage", level);
        let damage_pct = self.ab_int(caster, LIL_SHREDDER_DATA, "damage_pct", level);
        let as_bonus = self
            .ab_int(caster, LIL_SHREDDER_DATA, "attack_speed_bonus", level)
            .clamp(0, 1000) as i16;
        let range_bonus = self
            .ab_int(caster, LIL_SHREDDER_DATA, "attack_range_bonus", level)
            .clamp(0, 2000) as i16;
        let armor_milli = self
            .ab_val(
                caster,
                LIL_SHREDDER_DATA,
                "armor_reduction_per_attack",
                level,
            )
            .0;
        let armor_tenths = -((armor_milli + 50) / 100).clamp(0, 100) as i16;
        let armor_ticks = self
            .ab_ticks(caster, LIL_SHREDDER_DATA, "armor_duration", level)
            .max(1);
        let extra_targets = self
            .ab_int(caster, LIL_SHREDDER_DATA, "extra_targets", level)
            .clamp(0, 8) as u8;

        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::SNAPFIRE_LIL_SHREDDER_BUFF,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    attack_speed: as_bonus,
                    attack_range: range_bonus,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::LIL_SHREDDER,
            Some(dur),
        );
        self.refresh_stats_of(caster);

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
        let dmg =
            st.base_damage + (i64::from(raw_attack_damage) * i64::from(st.damage_pct) / 100) as i32;
        if st.attacks_left <= 1 {
            self.snapfire.shredders.remove(idx);
            self.remove_modifiers_where(attacker, RemovalReason::Consumed, |h| {
                h.kind.effect_id() == Ef::SNAPFIRE_LIL_SHREDDER_BUFF
            });
            self.refresh_stats_of(attacker);
        } else {
            self.snapfire.shredders[idx].attacks_left -= 1;
        }
        Some((
            dmg.max(1),
            st.armor_tenths,
            st.armor_ticks,
            st.extra_targets,
        ))
    }

    /// Fires L20 Lil' Shredder extra-target projectiles at nearby visible enemies in attack range.
    pub(super) fn fire_lil_shredder_extra_targets(
        &mut self,
        attacker: Entity,
        primary: Entity,
        extra: u8,
        swing: super::actions::Swing,
        speed: Fixed,
    ) {
        if extra == 0 {
            return;
        }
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
                        let def = bota_core::kind_def(k);
                        def.selectable && def.target_class != bota_core::TargetClass::Ward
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

    /// On-attack-landed hook for Snapfire: applies stacking Lil' Shredder armor reduction debuff.
    pub(crate) fn on_attack_landed_snapfire(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        let HitEffect::LilShredder {
            armor_tenths,
            armor_ticks,
        } = fx
        else {
            return;
        };
        if !self.alive(on)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || self.is_debuff_immune(on)
            || self.stats.get(on).is_some_and(|s| s.spell_immune)
        {
            return;
        }
        let prev = self.modifiers.get(on).map_or(0, |m| {
            m.active()
                .find_map(|h| match h.kind {
                    Mk::Stacks { effect, stacks, .. }
                        if effect == Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF =>
                    {
                        Some(stacks)
                    }
                    _ => None,
                })
                .unwrap_or(0)
        });
        let next_stacks = prev.saturating_add(1).min(20);
        self.apply_ability_mod(
            on,
            Mk::Stacks {
                effect: Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF,
                dispel: CoreDispel::Basic,
                stacks: next_stacks,
                max_stacks: 20,
                per_stack: StatDelta {
                    armor_tenths,
                    ..StatDelta::ZERO
                },
            },
            Some(by),
            Ab::LIL_SHREDDER,
            Some(armor_ticks),
        );
        self.refresh_stats_of(on);
    }

    /// D — Gobble Up (Scepter-granted): swallows a friendly hero (non-self) or any creep within
    /// 150u for up to 3.0s until Spit Out is cast.
    pub(crate) fn cast_gobble_up(&mut self, caster: Entity, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::GOBBLE_UP, target, None, false) else {
            return false;
        };
        let on = uc.target;
        if on == caster || self.snapfire.gobbles.iter().any(|g| g.owner == caster) {
            return false;
        }
        let is_friendly = self.team.get(on) == Some(&uc.side);
        let Some(&kind) = self.kind.get(on) else {
            return false;
        };
        let valid = if kind == UnitKind::Hero {
            is_friendly && !self.blocks_ally_targeting(on)
        } else {
            bota_core::kind_def(kind).creep
                && !matches!(kind, UnitKind::Roshan | UnitKind::Tormentor)
        };
        if !valid {
            return false;
        }
        let belly_ticks = self
            .ab_ticks(caster, GOBBLE_UP_DATA, "max_time_in_belly", 0)
            .max(1);

        self.apply_ability_mod(
            on,
            Mk::StatMod {
                effect: Ef::SNAPFIRE_GOBBLE_UP_UNIT,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::OUT_OF_WORLD.and(ModFlags::STUNNED),
            },
            Some(caster),
            Ab::GOBBLE_UP,
            Some(belly_ticks + 5),
        );
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::SNAPFIRE_GOBBLE_UP_BELLY,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::GOBBLE_UP,
            Some(belly_ticks),
        );
        self.forget_walk(on);
        self.refresh_stats_of(on);
        self.refresh_stats_of(caster);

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

        let travel_ticks = self.magma_travel_ticks(caster, SPIT_CREEP_DATA, 0, from, to);
        let impact_radius = self.ab_int(caster, SPIT_CREEP_DATA, "impact_radius", 0);
        let burn_dps = self.ab_int(caster, SPIT_CREEP_DATA, "burn_damage", 0);
        let burn_interval = self
            .ab_ticks(caster, SPIT_CREEP_DATA, "burn_interval", 0)
            .max(1) as u16;
        let burn_ground_ticks = self
            .ab_ticks(caster, SPIT_CREEP_DATA, "burn_ground_duration", 0)
            .max(1);
        let burn_linger_ticks = self
            .ab_ticks(caster, SPIT_CREEP_DATA, "burn_linger_duration", 0)
            .max(1);
        let move_slow_pct = self
            .ab_int(caster, SPIT_CREEP_DATA, "move_slow_pct", 0)
            .clamp(0, 100) as i16;
        let stun_ticks = self
            .ab_ticks(caster, SPIT_CREEP_DATA, "stun_duration", 0)
            .max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        if self.snapfire.globs.len() >= MAX_MAGMA_GLOBS {
            let evicted = self.snapfire.globs.remove(0);
            if let Some(p) = evicted.passenger {
                self.release_gobble_unit(p, evicted.target_pos);
            }
        }
        self.snapfire.globs.push(MagmaGlob {
            owner: caster,
            team: side,
            target_pos: to,
            ticks_left: travel_ticks,
            impact_radius,
            impact_damage: burn_dps,
            damage_amp_bp: amp,
            stun_ticks,
            burn_dps,
            burn_interval,
            burn_ground_ticks,
            burn_linger_ticks,
            move_slow_pct,
            passenger: Some(belly.passenger),
            from_spit: true,
        });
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

        let min_r = rules::units(self.ab_int(caster, MORTIMER_KISSES_DATA, "min_range", level));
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
            .ab_ticks(caster, MORTIMER_KISSES_DATA, "AbilityDuration", level)
            .max(1);
        let count = self
            .ab_int(caster, MORTIMER_KISSES_DATA, "projectile_count", level)
            .clamp(1, 32) as u8;
        let interval = (dur_ticks / u32::from(count)).clamp(1, u32::from(u16::MAX)) as u16;
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        self.show_mortimer_channel(caster, dur_ticks);

        let chan = MortimerChannel {
            caster,
            team: side,
            target_pos: aim,
            level: level as u8,
            globs_left: count.saturating_sub(1),
            interval_ticks: interval,
            next_glob_in: interval,
            min_range: min_r,
            max_range: max_r,
            damage_amp_bp: amp,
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
            Mk::StatMod {
                effect: Ef::SNAPFIRE_MORTIMER_KISSES,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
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
            chan.next_glob_in = chan.interval_ticks;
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
        data: &bota_core::AbilityData,
        level: usize,
        from: Vec2,
        to: Vec2,
    ) -> u16 {
        let speed = self.ab_int(caster, data, "projectile_speed", level).max(1);
        let min_t = self
            .ab_ticks(caster, data, "min_lob_travel_time", level)
            .max(1);
        let max_t = self
            .ab_ticks(caster, data, "max_lob_travel_time", level)
            .max(min_t);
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
            MORTIMER_KISSES_DATA,
            level,
            from,
            chan.target_pos,
        );
        let impact_radius = self.ab_int(chan.caster, MORTIMER_KISSES_DATA, "impact_radius", level);
        let impact_damage = self.ab_int(
            chan.caster,
            MORTIMER_KISSES_DATA,
            "damage_per_impact",
            level,
        );
        let burn_dps = self.ab_int(chan.caster, MORTIMER_KISSES_DATA, "burn_damage", level);
        let burn_interval = self
            .ab_ticks(chan.caster, MORTIMER_KISSES_DATA, "burn_interval", level)
            .max(1) as u16;
        let burn_ground_ticks = self
            .ab_ticks(
                chan.caster,
                MORTIMER_KISSES_DATA,
                "burn_ground_duration",
                level,
            )
            .max(1);
        let burn_linger_ticks = self
            .ab_ticks(
                chan.caster,
                MORTIMER_KISSES_DATA,
                "burn_linger_duration",
                level,
            )
            .max(1);
        let move_slow_pct = self
            .ab_int(chan.caster, MORTIMER_KISSES_DATA, "move_slow_pct", level)
            .clamp(0, 100) as i16;

        if self.snapfire.globs.len() >= MAX_MAGMA_GLOBS {
            let evicted = self.snapfire.globs.remove(0);
            if let Some(p) = evicted.passenger {
                self.release_gobble_unit(p, evicted.target_pos);
            }
        }
        self.snapfire.globs.push(MagmaGlob {
            owner: chan.caster,
            team: chan.team,
            target_pos: chan.target_pos,
            ticks_left: travel_ticks,
            impact_radius,
            impact_damage,
            damage_amp_bp: chan.damage_amp_bp,
            stun_ticks: 0,
            burn_dps,
            burn_interval,
            burn_ground_ticks,
            burn_linger_ticks,
            move_slow_pct,
            passenger: None,
            from_spit: false,
        });
    }

    /// Per-tick Snapfire update: advances Firesnap Cookie hops, Gobble Up belly timers, and
    /// in-flight Mortimer Kisses / Spit Out magma globs.
    pub(crate) fn tick_snapfire(&mut self) {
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

    fn tick_snapfire_hops(&mut self) {
        if self.snapfire.hops.is_empty() {
            return;
        }
        let hops = std::mem::take(&mut self.snapfire.hops);
        let mut kept = Vec::with_capacity(hops.len());
        for mut hop in hops {
            if !self.alive(hop.jumper) {
                continue;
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
                t.pos = clamp_to_map(pos);
            }
            self.forget_walk(hop.jumper);

            if hop.elapsed_ticks >= hop.total_ticks {
                let land_pos = self.resolve_landing_for(hop.jumper, pos).at;
                if let Some(t) = self.transform.get_mut(hop.jumper) {
                    t.pos = land_pos;
                }
                let victims =
                    self.enemy_area_targets(hop.caster, land_pos, hop.impact_radius, true);
                for v in victims {
                    self.push_spell_hit(
                        Some(hop.caster),
                        Ab::FIRESNAP_COOKIE,
                        v,
                        hop.impact_damage,
                        Dk::Magical,
                        hop.damage_amp_bp,
                    );
                    if self.alive(v)
                        && !self.is_debuff_immune(v)
                        && !self.stats.get(v).is_some_and(|s| s.spell_immune)
                    {
                        self.apply_ability_mod(
                            v,
                            Mk::Stunned,
                            Some(hop.caster),
                            Ab::FIRESNAP_COOKIE,
                            Some(hop.stun_ticks),
                        );
                        self.refresh_stats_of(v);
                    }
                }
                if hop.shard_glob {
                    self.trigger_cookie_shard_glob(&hop, land_pos);
                }
            } else {
                kept.push(hop);
            }
        }
        self.snapfire.hops = kept;
    }

    fn trigger_cookie_shard_glob(&mut self, hop: &CookieHop, land_pos: Vec2) {
        let mult_pct = self
            .ab_int(
                hop.caster,
                FIRESNAP_COOKIE_DATA,
                "shard_damage_multiplier_tooltip",
                0,
            )
            .clamp(0, 200);
        let mk_lvl = usize::from(
            self.carried_level(hop.caster, Ab::MORTIMER_KISSES)
                .clamp(1, 3)
                - 1,
        );
        let impact_radius = self.ab_int(hop.caster, MORTIMER_KISSES_DATA, "impact_radius", mk_lvl);
        let impact_damage = self.ab_int(
            hop.caster,
            MORTIMER_KISSES_DATA,
            "damage_per_impact",
            mk_lvl,
        ) * mult_pct
            / 100;
        let burn_dps =
            self.ab_int(hop.caster, MORTIMER_KISSES_DATA, "burn_damage", mk_lvl) * mult_pct / 100;
        let burn_interval = self
            .ab_ticks(hop.caster, MORTIMER_KISSES_DATA, "burn_interval", mk_lvl)
            .max(1) as u16;
        let burn_ground_ticks = self
            .ab_ticks(
                hop.caster,
                MORTIMER_KISSES_DATA,
                "burn_ground_duration",
                mk_lvl,
            )
            .max(1);
        let burn_linger_ticks = self
            .ab_ticks(
                hop.caster,
                MORTIMER_KISSES_DATA,
                "burn_linger_duration",
                mk_lvl,
            )
            .max(1);
        let move_slow_pct = self
            .ab_int(hop.caster, MORTIMER_KISSES_DATA, "move_slow_pct", mk_lvl)
            .clamp(0, 100) as i16;
        if self.snapfire.globs.len() >= MAX_MAGMA_GLOBS {
            let evicted = self.snapfire.globs.remove(0);
            if let Some(p) = evicted.passenger {
                self.release_gobble_unit(p, evicted.target_pos);
            }
        }
        self.snapfire.globs.push(MagmaGlob {
            owner: hop.caster,
            team: hop.team,
            target_pos: land_pos,
            ticks_left: 1,
            impact_radius,
            impact_damage,
            damage_amp_bp: hop.damage_amp_bp,
            stun_ticks: 0,
            burn_dps: burn_dps.max(1),
            burn_interval,
            burn_ground_ticks,
            burn_linger_ticks,
            move_slow_pct,
            passenger: None,
            from_spit: false,
        });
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
                t.pos = opos;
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
            if let Some(t) = self.transform.get_mut(unit) {
                t.pos = clamp_to_map(at);
            }
            self.refresh_stats_of(unit);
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

    fn land_magma_glob(&mut self, g: MagmaGlob) {
        if let Some(p) = g.passenger {
            self.release_gobble_unit(p, g.target_pos);
        }
        let ability = if g.from_spit {
            Ab::SPIT_CREEP
        } else {
            Ab::MORTIMER_KISSES
        };
        let victims = self.enemy_area_targets(g.owner, g.target_pos, g.impact_radius, true);
        for v in victims {
            if g.impact_damage > 0 {
                self.push_spell_hit(
                    Some(g.owner),
                    ability,
                    v,
                    g.impact_damage,
                    Dk::Magical,
                    g.damage_amp_bp,
                );
            }
            if g.stun_ticks > 0
                && self.alive(v)
                && !self.is_debuff_immune(v)
                && !self.stats.get(v).is_some_and(|s| s.spell_immune)
            {
                self.apply_ability_mod(v, Mk::Stunned, Some(g.owner), ability, Some(g.stun_ticks));
                self.refresh_stats_of(v);
            }
        }
        let pulse_dmg = (i64::from(g.burn_dps) * i64::from(g.burn_interval)
            / i64::from(rules::TICKS_PER_SECOND))
        .max(1) as i32;
        let burn_slow = Mk::StatMod {
            effect: Ef::SNAPFIRE_MAGMA_BURN_SLOW,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                move_speed_pct: -g.move_slow_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.spawn_ground_zone(GroundZone {
            owner: g.owner,
            team: g.team,
            ability,
            center: g.target_pos,
            radius: g.impact_radius,
            remaining_ticks: g.burn_ground_ticks,
            interval_ticks: g.burn_interval,
            next_tick_in: 1,
            damage: pulse_dmg,
            damage_kind: Dk::Magical,
            damage_amp_bp: g.damage_amp_bp,
            is_heal: false,
            affect_enemies: true,
            affect_allies: false,
            pierces_bkb: false,
            heroes_only: false,
            modifier: Some(burn_slow),
            modifier_ticks: g.burn_linger_ticks,
            vision_radius: 0,
        });
    }

    pub(crate) fn teardown_snapfire(&mut self, entity: Entity, full: bool) {
        self.mortimer_kisses_ends(entity, Target::None);
        self.snapfire
            .hops
            .retain(|h| h.jumper != entity && (!full || h.caster != entity));
        self.snapfire.shredders.retain(|s| s.owner != entity);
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
