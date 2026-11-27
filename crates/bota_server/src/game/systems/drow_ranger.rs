//! Drow Ranger (`npc_dota_hero_drow_ranger`) abilities: Frost Arrows, Gust, Multishot,
//! Glacier (Shard), Precision Aura (innate), and Marksmanship.

use bota_core::heroes::drow_ranger::{
    FROST_ARROWS_DATA, GLACIER_DATA, GUST_DATA, MARKSMANSHIP_DATA, MULTISHOT_DATA,
    PRECISION_AURA_DATA,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind as Mk, Odds, StatDelta, facing_towards, isqrt64,
    kind_def, move_towards, per_tick, point_ahead, rules, segment_distance_squared,
};
use bota_proto::{
    AbilityId as Ab, Angle, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
    Vec2,
};

use crate::engine::Entity;
use crate::game::{
    CooldownAdjust, DrowGlacier, DrowGustWave, Hit, HitEffect, MAX_DROW_GLACIERS,
    MAX_DROW_GLACIERS_PER_OWNER, MAX_DROW_GUSTS, MAX_MULTISHOT_ARROWS, MAX_MULTISHOT_CHANNELS,
    MultishotArrow, MultishotChannel, MultishotWaveHits, PseudoRandom, Purpose, RemovalReason,
    World, wire_id,
};

use super::strike::Boost;

impl World {
    fn valid_frost_arrow_target(&self, on: Entity) -> bool {
        self.kind
            .get(on)
            .is_some_and(|&k| kind_def(k).struck_by_area_spells)
    }

    /// Q — Manual cast of Frost Arrows (`drow_ranger_frost_arrows`): orb-empowered attack.
    pub(crate) fn cast_frost_arrows(&mut self, c: Entity, lvl: usize, tgt: Target) -> bool {
        let Target::Unit(id) = tgt else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let reach = self.stats.get(c).map_or(Fixed::ZERO, |s| s.attack_range)
            + rules::units(rules::CAST_RANGE_MOTION_BUFFER);
        let ok = self.attack_ready(c)
            && self.alive(c)
            && !self.disarmed(c)
            && self.foes(c, on)
            && self.can_see_of(c, on)
            && self.valid_frost_arrow_target(on)
            && self.open_to_attack_from(c, on)
            && !self.attack_immune(on)
            && self.within_reach(c, on, reach);
        if ok {
            let fx = HitEffect::FrostArrows {
                level: lvl as u8,
                scepter: self.has_scepter(c),
                ignore_base_armor: false,
            };
            self.set_orb_attack_cooldown(c);
            self.launch_orb_attack(c, on, fx);
        }
        ok
    }

    /// Consumes autocast Frost Arrows mana on a normal attack if enabled, ready, and legal.
    pub(crate) fn maybe_consume_frost_arrows(&mut self, by: Entity, on: Entity) -> HitEffect {
        let ab = Ab::FROST_ARROWS;
        let lvl = self.carried_level(by, ab);
        if lvl == 0 {
            return HitEffect::None;
        }
        let cost = self.ability_mana_cost(by, ab, lvl);
        let has_mp = self.mana.get(by).is_some_and(|m| m.mana.to_int() >= cost);
        let ok = !self.wears_illusion(by)
            && !self.silenced(by)
            && self.foes(by, on)
            && self.ability_auto_cast(by, ab)
            && self.valid_frost_arrow_target(on)
            && has_mp;
        if !ok {
            return HitEffect::None;
        }
        if let Some(m) = self.mana.get_mut(by) {
            m.mana -= Fixed::from_int(cost);
        }
        HitEffect::FrostArrows {
            level: lvl - 1,
            scepter: self.has_scepter(by),
            ignore_base_armor: false,
        }
    }

    /// Hooks into `land_strikes`: applies Frost Arrows bonus physical damage, slow, and Scepter
    /// Hypothermia stacks.
    pub(crate) fn on_attack_landed_drow_ranger(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        let HitEffect::FrostArrows { level, scepter, .. } = fx else {
            return;
        };
        let lvl = usize::from(level);
        let base_bonus = self.ab_int(by, FROST_ARROWS_DATA, "damage", lvl);
        let hypo_stacks = self.hypothermia_stacks_of(on);
        let hypo_bonus_per = if scepter {
            self.ab_int(by, FROST_ARROWS_DATA, "shard_bonus_damage_per_stack", lvl)
        } else {
            0
        };
        let total_bonus = base_bonus.saturating_add(hypo_stacks.saturating_mul(hypo_bonus_per));
        if total_bonus > 0 && self.alive(on) {
            let amp = self.outgoing_damage_amp_bp(Some(by), Dk::Physical);
            let mut hit = Hit::spell(
                Some(by),
                Some(Inflictor::Ability(Ab::FROST_ARROWS)),
                on,
                total_bonus,
                Dk::Physical,
                amp,
            );
            hit.spell = false;
            self.hits.push_back(hit);
        }
        self.apply_frost_arrows_debuffs(by, on, lvl, scepter);
    }

    fn hypothermia_stacks_of(&self, unit: Entity) -> i32 {
        self.modifiers
            .get(unit)
            .and_then(|m| {
                m.active().find_map(|h| match h.kind {
                    Mk::Stacks {
                        effect: Ef::FROST_ARROWS_HYPOTHERMIA,
                        stacks,
                        ..
                    } => Some(i32::from(stacks)),
                    _ => None,
                })
            })
            .unwrap_or(0)
    }

    fn apply_frost_arrows_debuffs(
        &mut self,
        caster: Entity,
        on: Entity,
        lvl: usize,
        scepter: bool,
    ) {
        if !self.alive(on)
            || self.is_debuff_immune(on)
            || self.stats.get(on).is_some_and(|s| s.spell_immune)
        {
            return;
        }
        let slow_pct = self
            .ab_int(
                caster,
                FROST_ARROWS_DATA,
                "frost_arrows_movement_speed",
                lvl,
            )
            .clamp(-100, 0) as i16;
        let dur = self
            .ab_ticks(caster, FROST_ARROWS_DATA, "AbilityDuration", lvl)
            .max(1);
        self.apply_ability_mod(
            on,
            Mk::StatMod {
                effect: Ef::FROST_ARROWS_SLOW,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: slow_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::FROST_ARROWS,
            Some(dur),
        );
        if scepter {
            let max_stacks = self
                .ab_int(caster, FROST_ARROWS_DATA, "shard_max_stacks", lvl)
                .clamp(0, 255) as u16;
            let regen_cut = self
                .ab_int(
                    caster,
                    FROST_ARROWS_DATA,
                    "shard_regen_reduction_pct_per_stack",
                    lvl,
                )
                .clamp(0, 100) as i16;
            let stack_dur = self
                .ab_ticks(caster, FROST_ARROWS_DATA, "shard_stack_duration", lvl)
                .max(1);
            if max_stacks > 0 {
                self.add_modifier_stacks(
                    on,
                    Some(caster),
                    Some(Inflictor::Ability(Ab::FROST_ARROWS)),
                    Ef::FROST_ARROWS_HYPOTHERMIA,
                    CoreDispel::Basic,
                    1,
                    max_stacks,
                    StatDelta {
                        heal_amp_pct: -regen_cut,
                        ..StatDelta::ZERO
                    },
                    Some(stack_dur),
                );
            }
        }
        self.refresh_stats_of(on);
    }

    /// Triggers Scepter Hypothermia burst when an afflicted unit dies or its stacks expire.
    pub(crate) fn burst_hypothermia(&mut self, host: Entity, caster: Entity, stacks: u16) {
        if stacks == 0 {
            return;
        }
        let Some(center) = self.pos(host) else {
            return;
        };
        let lvl = usize::from(self.carried_level(caster, Ab::FROST_ARROWS).max(1) - 1);
        let radius = self.ab_int(caster, FROST_ARROWS_DATA, "shard_burst_radius", lvl);
        let dmg_per = self.ab_int(
            caster,
            FROST_ARROWS_DATA,
            "shard_burst_damage_per_stack",
            lvl,
        );
        let burst_dmg = i32::from(stacks).saturating_mul(dmg_per);
        let slow_pct = self
            .ab_int(caster, FROST_ARROWS_DATA, "shard_burst_move_slow_pct", lvl)
            .clamp(0, 100) as i16;
        let slow_dur = self.ab_ticks(caster, FROST_ARROWS_DATA, "shard_burst_slow_duration", lvl);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Magical);

        for enemy in self.enemy_area_targets(caster, center, radius, true) {
            if burst_dmg > 0 {
                self.push_spell_hit(
                    Some(caster),
                    Ab::FROST_ARROWS,
                    enemy,
                    burst_dmg,
                    Dk::Magical,
                    amp,
                );
            }
            if slow_pct > 0
                && slow_dur > 0
                && self.alive(enemy)
                && !self.is_debuff_immune(enemy)
                && !self.stats.get(enemy).is_some_and(|s| s.spell_immune)
            {
                self.apply_ability_mod(
                    enemy,
                    Mk::StatMod {
                        effect: Ef::FROST_ARROWS_HYPOTHERMIA_SLOW,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -slow_pct,
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(caster),
                    Ab::FROST_ARROWS,
                    Some(slow_dur),
                );
                self.refresh_stats_of(enemy);
            }
        }
    }

    /// Hooks into `bury_entity`: detonates Hypothermia stacks on death before teardown removes them.
    pub(crate) fn on_unit_death_drow_ranger(&mut self, fallen: Entity) {
        let hypo = self.modifiers.get(fallen).and_then(|m| {
            m.active().find_map(|h| match h.kind {
                Mk::Stacks {
                    effect: Ef::FROST_ARROWS_HYPOTHERMIA,
                    stacks,
                    ..
                } => Some((h.source, stacks)),
                _ => None,
            })
        });
        if let Some((Some(caster), stacks)) = hypo {
            self.remove_modifiers_where(fallen, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::FROST_ARROWS_HYPOTHERMIA
            });
            self.burst_hypothermia(fallen, caster, stacks);
        }
    }

    /// W — Gust (`drow_ranger_wave_of_silence`): linear wave silencing, revealing, and knocking
    /// back non-BKB enemies; grants self move speed bonus with L20R talent.
    pub(crate) fn cast_gust(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some((from, to, side)) = self.validate_point_cast(caster, Ab::GUST, target, Some(0))
        else {
            return false;
        };
        let dir = self.unit_dir(caster, from, to);
        let speed = self.ab_int(caster, GUST_DATA, "wave_speed", level).max(1);
        let width = self.ab_int(caster, GUST_DATA, "wave_width", level);
        let length = self.ab_int(caster, GUST_DATA, "wave_length", level).max(1);
        let silence_ticks = self
            .ab_ticks(caster, GUST_DATA, "silence_duration", level)
            .max(1);
        let kb_dist_max = self.ab_int(caster, GUST_DATA, "knockback_distance_max", level);
        let kb_ticks_max = self
            .ab_ticks(caster, GUST_DATA, "knockback_duration", level)
            .max(1);
        let kb_ticks_min = self
            .ab_ticks(caster, GUST_DATA, "knockback_duration_min", level)
            .max(1);
        let reveals_invis = self.ab_int(caster, GUST_DATA, "gust_reveals_invis", level) > 0;
        let bonus_ms = self
            .ab_int(caster, GUST_DATA, "bonus_movespeed", level)
            .clamp(0, 200) as i16;

        if bonus_ms > 0 {
            self.apply_ability_mod(
                caster,
                Mk::StatMod {
                    effect: Ef::GUST_SELF_BUFF,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: bonus_ms,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Ab::GUST,
                Some(silence_ticks),
            );
            self.refresh_stats_of(caster);
        }

        if self.drow_ranger.gusts.len() >= MAX_DROW_GUSTS {
            self.drow_ranger.gusts.remove(0);
        }
        self.drow_ranger.gusts.push(DrowGustWave {
            owner: caster,
            team: side,
            origin: from,
            pos: from,
            dir,
            distance_left: rules::units(length),
            speed_per_tick: per_tick(rules::units(speed)),
            width,
            silence_ticks,
            kb_dist_max,
            kb_ticks_min,
            kb_ticks_max,
            wave_length: length,
            reveals_invis,
            hit: Vec::new(),
        });
        true
    }

    /// E — Multishot (`drow_ranger_multishot`): channeled cone volley of Frost-Arrow-enhanced arrows.
    pub(crate) fn multishot_begins(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let level_1 = self.carried_level(caster, Ab::MULTISHOT);
        if level_1 == 0 {
            return None;
        }
        let level = usize::from(level_1 - 1);
        let (from, to, side) = self.validate_point_cast(caster, Ab::MULTISHOT, target, Some(0))?;
        let aim_facing = if to == from {
            self.transform
                .get(caster)
                .map_or(Angle::default(), |t| t.facing)
        } else {
            facing_towards(from, to)
        };
        if let Some(t) = self.transform.get_mut(caster) {
            t.facing = aim_facing;
        }
        self.multishot_ends(caster, target);

        let wave_count = self
            .ab_int(caster, MULTISHOT_DATA, "wave_count", level)
            .clamp(1, 16) as u8;
        let arrows_per_wave = self
            .ab_int(caster, MULTISHOT_DATA, "arrow_count_per_wave", level)
            .clamp(1, 16) as u8;
        let arrow_damage_pct = self.ab_int(caster, MULTISHOT_DATA, "arrow_damage_pct", level);
        let arrow_width = self.ab_int(caster, MULTISHOT_DATA, "arrow_width", level);
        let arrow_speed = self
            .ab_int(caster, MULTISHOT_DATA, "arrow_speed", level)
            .max(1);
        let range_base = self.ab_int(caster, MULTISHOT_DATA, "arrow_range_base", level);
        let range_mult = self
            .ab_val(caster, MULTISHOT_DATA, "arrow_range_multiplier", level)
            .0;
        let atk_range = self
            .stats
            .get(caster)
            .map_or(625, |s| s.attack_range.to_int());
        let arrow_range = (range_base + (atk_range * range_mult) / 1000).max(1);
        let arrow_angle_deg = self
            .ab_int(caster, MULTISHOT_DATA, "arrow_angle", level)
            .clamp(1, 180) as u16;
        let channel_ticks = MULTISHOT_DATA
            .channel
            .get(level)
            .or_else(|| MULTISHOT_DATA.channel.first())
            .map_or(52, |ms| ms.ticks())
            .max(1);
        let wave_interval = (channel_ticks / u32::from(wave_count)).max(1) as u16;
        let frost_level = self.carried_level(caster, Ab::FROST_ARROWS);
        let scepter = self.has_scepter(caster);

        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::MULTISHOT_CHANNEL,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            Ab::MULTISHOT,
            Some(channel_ticks),
        );

        let mut ch = MultishotChannel {
            caster,
            team: side,
            aim_facing,
            level: level as u8,
            waves_left: wave_count,
            wave_interval,
            next_wave_in: 0,
            arrows_per_wave,
            arrow_angle_deg,
            arrow_speed,
            arrow_width,
            arrow_range,
            arrow_damage_pct,
            frost_level,
            scepter,
            next_wave_seq: 0,
        };
        // Fire the first wave immediately on cast.
        self.fire_multishot_wave(&mut ch);
        if ch.waves_left > 0 {
            if self.drow_ranger.multishots.len() >= MAX_MULTISHOT_CHANNELS {
                self.drow_ranger.multishots.remove(0);
            }
            self.drow_ranger.multishots.push(ch);
        }
        Some(CooldownAdjust::None)
    }

    pub(crate) fn multishot_during(&mut self, caster: Entity, _target: Target) -> bool {
        let Some(idx) = self
            .drow_ranger
            .multishots
            .iter()
            .position(|c| c.caster == caster)
        else {
            return true;
        };
        let mut ch = self.drow_ranger.multishots[idx];
        if !self.alive(caster) {
            self.drow_ranger.multishots.remove(idx);
            return false;
        }
        if ch.next_wave_in <= 1 {
            self.fire_multishot_wave(&mut ch);
            if ch.waves_left == 0 {
                self.drow_ranger.multishots.remove(idx);
                return true;
            }
        } else {
            ch.next_wave_in -= 1;
        }
        self.drow_ranger.multishots[idx] = ch;
        true
    }

    pub(crate) fn multishot_ends(&mut self, caster: Entity, _target: Target) {
        self.drow_ranger.multishots.retain(|c| c.caster != caster);
        self.remove_modifiers_where(caster, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::MULTISHOT_CHANNEL && h.source == Some(caster)
        });
    }

    fn fire_multishot_wave(&mut self, ch: &mut MultishotChannel) {
        if ch.waves_left == 0 {
            return;
        }
        let Some(origin) = self.pos(ch.caster) else {
            ch.waves_left = 0;
            return;
        };
        ch.waves_left -= 1;
        ch.next_wave_in = ch.wave_interval;
        self.drow_ranger.wave_seq = self.drow_ranger.wave_seq.wrapping_add(1);
        let wave_id = self.drow_ranger.wave_seq;
        let atk_dmg = self.stats.get(ch.caster).map_or(0, |s| s.damage);
        let dmg = (i64::from(atk_dmg) * i64::from(ch.arrow_damage_pct) / 100).max(1) as i32;
        let amp = self.outgoing_damage_amp_bp(Some(ch.caster), Dk::Physical);
        let count = i32::from(ch.arrows_per_wave).max(1);
        let total_brads = i32::from(ch.arrow_angle_deg) * 65_536 / 360;
        let step_brads = if count > 1 {
            total_brads / (count - 1)
        } else {
            0
        };
        let start_offset = -total_brads / 2;

        for i in 0..count {
            let offset = if count > 1 {
                start_offset + step_brads * i
            } else {
                0
            };
            let angle = Angle {
                brads: ch.aim_facing.brads.wrapping_add(offset as u16),
            };
            let dir = point_ahead(Vec2::ZERO, angle, Fixed::ONE);
            if self.drow_ranger.arrows.len() >= MAX_MULTISHOT_ARROWS {
                self.drow_ranger.arrows.remove(0);
            }
            self.drow_ranger.arrows.push(MultishotArrow {
                owner: ch.caster,
                team: ch.team,
                wave_id,
                pos: origin,
                dir,
                distance_left: rules::units(ch.arrow_range),
                speed_per_tick: per_tick(rules::units(ch.arrow_speed)),
                width: ch.arrow_width,
                damage: dmg,
                damage_amp_bp: amp,
                frost_level: ch.frost_level,
                scepter: ch.scepter,
            });
        }
    }

    /// D — Glacier (`drow_ranger_glacier`, Aghanim's Shard): raises a temporary ice hill granting
    /// bonus attack range, bonus attack damage, true high-ground vision & uphill-miss advantage,
    /// knocking back nearby enemies, and blocking pathing behind Drow.
    pub(crate) fn cast_glacier(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) || !self.has_shard(caster) {
            return false;
        }
        let Some(tf) = self.transform.get(caster).copied() else {
            return false;
        };
        let Some(side) = self.team.get(caster).copied() else {
            return false;
        };
        let dur = self
            .ab_ticks(caster, GLACIER_DATA, "shard_duration", 0)
            .max(1);
        let ramp_r = self.ab_int(caster, GLACIER_DATA, "ramp_radius", 0);
        let atk_range_bonus = self
            .ab_int(caster, GLACIER_DATA, "attack_range_bonus", 0)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let dmg_bonus = self
            .ab_int(caster, GLACIER_DATA, "damage_bonus", 0)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let kb_dist = self.ab_int(caster, GLACIER_DATA, "knockback_distance", 0);
        let kb_ticks = self
            .ab_ticks(caster, GLACIER_DATA, "knockback_duration", 0)
            .max(1);
        let wall_dist = self.ab_int(caster, GLACIER_DATA, "shard_distance", 0);
        let wall_width = self.ab_int(caster, GLACIER_DATA, "shard_width", 0);

        // Knock back enemies standing on the glacier hill.
        for enemy in self.enemy_area_targets(caster, tf.pos, ramp_r, true) {
            if !self.is_debuff_immune(enemy)
                && !self.stats.get(enemy).is_some_and(|s| s.spell_immune)
            {
                self.push_unit_away(caster, enemy, Ab::GLACIER, tf.pos, kb_dist, kb_ticks);
            }
        }

        // Ice wall sits directly behind Drow's facing direction.
        let behind = Angle {
            brads: tf.facing.brads.wrapping_add(32_768),
        };
        let wall_center =
            bota_core::clamp_to_map(point_ahead(tf.pos, behind, rules::units(wall_dist)));

        self.track_drow_glacier(DrowGlacier {
            owner: caster,
            team: side,
            center: tf.pos,
            wall_center,
            wall_radius: rules::units(wall_width / 2),
            ramp_radius: rules::units(ramp_r),
            attack_range_bonus: atk_range_bonus,
            damage_bonus: dmg_bonus,
            remaining_ticks: dur,
        });
        // Immediately grant hilltop buff on cast tick so stats update right away.
        let caster_ranged = self
            .def
            .get(caster)
            .is_some_and(|d| d.0.projectile_speed.is_some());
        self.apply_glacier_hilltop_buff(
            caster,
            caster,
            if caster_ranged { atk_range_bonus } else { 0 },
            dmg_bonus,
        );
        self.refresh_stats_of(caster);
        true
    }

    fn track_drow_glacier(&mut self, glacier: DrowGlacier) {
        let owner_count = self
            .drow_ranger
            .glaciers
            .iter()
            .filter(|g| g.owner == glacier.owner)
            .count();
        if owner_count >= MAX_DROW_GLACIERS_PER_OWNER
            && let Some(pos) = self
                .drow_ranger
                .glaciers
                .iter()
                .position(|g| g.owner == glacier.owner)
        {
            self.drow_ranger.glaciers.remove(pos);
        }
        if self.drow_ranger.glaciers.len() >= MAX_DROW_GLACIERS {
            self.drow_ranger.glaciers.remove(0);
        }
        self.drow_ranger.glaciers.push(glacier);
    }

    fn apply_glacier_hilltop_buff(
        &mut self,
        unit: Entity,
        owner: Entity,
        attack_range: i16,
        damage_pct: i16,
    ) {
        self.apply_ability_mod(
            unit,
            Mk::StatMod {
                effect: Ef::GLACIER_HILLTOP,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    attack_range,
                    damage_pct,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(owner),
            Ab::GLACIER,
            Some(2),
        );
    }

    /// Returns whether `unit`'s Marksmanship is currently active (learned, not broken, no enemy
    /// hero within `disable_range`).
    pub(crate) fn is_marksmanship_active(&self, unit: Entity) -> bool {
        let lvl = self.carried_level(unit, Ab::MARKSMANSHIP);
        if lvl == 0 || self.broken(unit) || !self.alive(unit) {
            return false;
        }
        let Some((pos, side)) = self.pos(unit).zip(self.team.get(unit).copied()) else {
            return false;
        };
        let disable_r = rules::units(self.ab_int(
            unit,
            MARKSMANSHIP_DATA,
            "disable_range",
            usize::from(lvl - 1),
        ));
        !self.entities.iter().any(|e| {
            e != unit
                && self.alive(e)
                && self.is_hero(e)
                && !self.wears_illusion(e)
                && self
                    .team
                    .get(e)
                    .is_some_and(|&t| t != side && t != bota_proto::Team::Neutral)
                && !self.is_out_of_world(e)
                && self.pos(e).is_some_and(|p| p.within(pos, disable_r))
        })
    }

    /// Rolls Marksmanship proc on attack: deterministic PRD chance for True Strike, bonus
    /// physical damage, and ignoring target's positive base armor.
    pub(crate) fn apply_marksmanship(&mut self, atk: Entity, on: Entity, boost: &mut Boost) {
        if self.wears_illusion(atk)
            || !self.foes(atk, on)
            || self.structure(on)
            || matches!(self.kind.get(on), Some(UnitKind::Ward | UnitKind::Courier))
            || !self.is_marksmanship_active(atk)
        {
            return;
        }
        let lvl = self.carried_level(atk, Ab::MARKSMANSHIP);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let chance_pct = self
            .ab_int(atk, MARKSMANSHIP_DATA, "chance", idx)
            .clamp(0, 100) as u8;
        let slot_idx = self
            .abilities
            .get(atk)
            .and_then(|b| b.slots.iter().position(|s| s.id == Ab::MARKSMANSHIP))
            .unwrap_or(4);
        let rng = &self.rng;
        let bank = self.prd.get_or_insert_with(atk, Default::default);
        let prd = bank.crit.at(slot_idx, || {
            PseudoRandom::new(rng.for_unit(Purpose::Crit, wire_id(atk), slot_idx as u8))
        });
        if prd.roll(Odds::percent(chance_pct)) {
            let bonus_dmg = self.ab_int(atk, MARKSMANSHIP_DATA, "bonus_damage", idx);
            boost.accurate = true;
            boost.marksmanship_bonus = boost.marksmanship_bonus.saturating_add(bonus_dmg);
            boost.ignore_base_armor = true;
        }
    }

    /// Per-tick Drow Ranger update: advances Gust waves, Multishot arrows, Glacier hills,
    /// Precision Aura (innate), and Marksmanship active indicator.
    pub(crate) fn tick_drow_ranger(&mut self) {
        self.tick_drow_gusts();
        self.tick_multishot_arrows();
        self.tick_drow_glaciers();
        self.tick_drow_passives();
    }

    fn tick_drow_gusts(&mut self) {
        if self.drow_ranger.gusts.is_empty() {
            return;
        }
        let gusts = std::mem::take(&mut self.drow_ranger.gusts);
        let mut kept = Vec::with_capacity(gusts.len());
        for mut w in gusts {
            if w.distance_left <= Fixed::ZERO {
                continue;
            }
            let prev = w.pos;
            let step = w.speed_per_tick.min(w.distance_left).max(Fixed::EPSILON);
            let next = bota_core::clamp_to_map(Vec2 {
                x: Fixed {
                    raw: prev.x.raw
                        + ((i64::from(w.dir.x.raw) * i64::from(step.raw)) >> Fixed::FRAC_BITS)
                            as i32,
                },
                y: Fixed {
                    raw: prev.y.raw
                        + ((i64::from(w.dir.y.raw) * i64::from(step.raw)) >> Fixed::FRAC_BITS)
                            as i32,
                },
            });
            w.pos = next;
            w.distance_left = (w.distance_left - step).max(Fixed::ZERO);

            let reach = self.widened_of(w.owner, w.width);
            let candidates = self.take_entity_snapshot();
            for other in candidates.iter().copied() {
                if w.hit.contains(&other) || !self.valid_area_enemy(w.team, other, true) {
                    continue;
                }
                let Some(vpos) = self.pos(other) else {
                    continue;
                };
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                if segment_distance_squared(vpos, prev, next) > (reach + hull).squared_raw() {
                    continue;
                }
                w.hit.push(other);
                if self.is_debuff_immune(other)
                    || self.stats.get(other).is_some_and(|s| s.spell_immune)
                {
                    continue;
                }
                let flags = if w.reveals_invis {
                    ModFlags::SILENCED.and(ModFlags::REVEALED)
                } else {
                    ModFlags::SILENCED
                };
                self.apply_ability_mod(
                    other,
                    Mk::StatMod {
                        effect: Ef::GUST_SILENCE,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags,
                    },
                    Some(w.owner),
                    Ab::GUST,
                    Some(w.silence_ticks),
                );
                self.refresh_stats_of(other);

                // Knockback scales inversely with distance from cast origin.
                let dist_int = isqrt64(vpos.distance_squared(w.origin)) >> Fixed::FRAC_BITS;
                let max_len = i64::from(w.wave_length.max(1));
                let factor_bp =
                    ((max_len - dist_int.min(max_len)) * 10_000 / max_len).clamp(0, 10_000);
                let kb_dist = (i64::from(w.kb_dist_max) * factor_bp / 10_000).max(50) as i32;
                let kb_ticks = w.kb_ticks_min
                    + ((u64::from(w.kb_ticks_max.saturating_sub(w.kb_ticks_min))
                        * factor_bp as u64)
                        / 10_000) as u32;
                self.push_unit_away(w.owner, other, Ab::GUST, w.origin, kb_dist, kb_ticks.max(1));
            }
            self.recycle_entity_snapshot(candidates);
            if w.distance_left > Fixed::ZERO {
                kept.push(w);
            }
        }
        self.drow_ranger.gusts = kept;
    }

    fn tick_multishot_arrows(&mut self) {
        if self.drow_ranger.arrows.is_empty() {
            self.drow_ranger.wave_hits.clear();
            return;
        }
        let arrows = std::mem::take(&mut self.drow_ranger.arrows);
        let mut kept = Vec::with_capacity(arrows.len());
        for mut arrow in arrows {
            if arrow.distance_left <= Fixed::ZERO {
                continue;
            }
            let prev = arrow.pos;
            let step = arrow
                .speed_per_tick
                .min(arrow.distance_left)
                .max(Fixed::EPSILON);
            let next = bota_core::clamp_to_map(Vec2 {
                x: Fixed {
                    raw: prev.x.raw
                        + ((i64::from(arrow.dir.x.raw) * i64::from(step.raw)) >> Fixed::FRAC_BITS)
                            as i32,
                },
                y: Fixed {
                    raw: prev.y.raw
                        + ((i64::from(arrow.dir.y.raw) * i64::from(step.raw)) >> Fixed::FRAC_BITS)
                            as i32,
                },
            });
            arrow.pos = next;
            arrow.distance_left = (arrow.distance_left - step).max(Fixed::ZERO);

            let reach = rules::units(arrow.width);
            let candidates = self.take_entity_snapshot();
            let mut hit_target: Option<(i64, u32, Entity)> = None;
            for other in candidates.iter().copied() {
                if !self.valid_area_enemy(arrow.team, other, true) {
                    continue;
                }
                let Some(vpos) = self.pos(other) else {
                    continue;
                };
                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                if segment_distance_squared(vpos, prev, next) <= (reach + hull).squared_raw() {
                    let d2 = vpos.distance_squared(prev);
                    if hit_target.is_none_or(|(bd2, bidx, _)| (d2, other.index().0) < (bd2, bidx)) {
                        hit_target = Some((d2, other.index().0, other));
                    }
                }
            }
            self.recycle_entity_snapshot(candidates);

            if let Some((_, _, victim)) = hit_target {
                let already_hit_in_wave = self
                    .drow_ranger
                    .wave_hits
                    .iter()
                    .find(|wh| wh.owner == arrow.owner && wh.wave_id == arrow.wave_id)
                    .is_some_and(|wh| wh.victims.contains(&victim));
                if !already_hit_in_wave {
                    if let Some(wh) = self
                        .drow_ranger
                        .wave_hits
                        .iter_mut()
                        .find(|wh| wh.owner == arrow.owner && wh.wave_id == arrow.wave_id)
                    {
                        wh.victims.push(victim);
                    } else {
                        self.drow_ranger.wave_hits.push(MultishotWaveHits {
                            owner: arrow.owner,
                            wave_id: arrow.wave_id,
                            victims: vec![victim],
                        });
                    }
                    let mut hit = Hit::spell(
                        Some(arrow.owner),
                        Some(Inflictor::Ability(Ab::MULTISHOT)),
                        victim,
                        arrow.damage,
                        Dk::Physical,
                        arrow.damage_amp_bp,
                    );
                    hit.pierces_immunity = true;
                    self.hits.push_back(hit);
                    if arrow.frost_level > 0 {
                        self.apply_frost_arrows_debuffs(
                            arrow.owner,
                            victim,
                            usize::from(arrow.frost_level - 1),
                            arrow.scepter,
                        );
                    }
                }
                // Arrow is blocked by the first enemy hit.
                continue;
            }
            if arrow.distance_left > Fixed::ZERO {
                kept.push(arrow);
            }
        }
        self.drow_ranger.arrows = kept;
        let live_waves: Vec<(Entity, u32)> = self
            .drow_ranger
            .arrows
            .iter()
            .map(|a| (a.owner, a.wave_id))
            .collect();
        self.drow_ranger
            .wave_hits
            .retain(|wh| live_waves.contains(&(wh.owner, wh.wave_id)));
    }

    fn tick_drow_glaciers(&mut self) {
        if self.drow_ranger.glaciers.is_empty() {
            return;
        }
        let glaciers = std::mem::take(&mut self.drow_ranger.glaciers);
        let mut kept = Vec::with_capacity(glaciers.len());
        let mut buffs: Vec<(Entity, Entity, i16, i16)> = Vec::new();
        for mut g in glaciers {
            if g.remaining_ticks == 0 {
                continue;
            }
            g.remaining_ticks -= 1;
            // High-ground flying vision around the Glacier hill.
            self.add_fow_viewer(g.team, g.center, 400, 2);
            for e in self.entities.iter() {
                if self.alive(e)
                    && self.team.get(e) == Some(&g.team)
                    && self.is_hero(e)
                    && self
                        .pos(e)
                        .is_some_and(|p| p.within(g.center, g.ramp_radius))
                {
                    let ranged = self
                        .def
                        .get(e)
                        .is_some_and(|d| d.0.projectile_speed.is_some());
                    let range_bonus = if ranged { g.attack_range_bonus } else { 0 };
                    let dmg_pct = if e == g.owner { g.damage_bonus } else { 0 };
                    if range_bonus > 0 || dmg_pct > 0 {
                        buffs.push((e, g.owner, range_bonus, dmg_pct));
                    }
                }
            }
            if g.remaining_ticks > 0 {
                kept.push(g);
            }
        }
        self.drow_ranger.glaciers = kept;
        for (unit, owner, atk_range, dmg) in buffs {
            self.apply_glacier_hilltop_buff(unit, owner, atk_range, dmg);
        }
    }

    /// Blocks non-flying enemy pathing through the Glacier ice wall behind Drow.
    pub(crate) fn enforce_drow_glaciers(&mut self) {
        if self.drow_ranger.glaciers.is_empty() {
            return;
        }
        let glaciers = self.drow_ranger.glaciers.clone();
        let candidates = self.take_entity_snapshot();
        for g in &glaciers {
            for &e in candidates.iter() {
                if !self.alive(e)
                    || self.team.get(e) == Some(&g.team)
                    || self.pathing_flight(e)
                    || self.structure(e)
                {
                    continue;
                }
                let Some(pos) = self.pos(e) else {
                    continue;
                };
                let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                let min_dist = g.wall_radius + hull;
                if pos.within(g.wall_center, min_dist) {
                    let pushed = if pos == g.wall_center {
                        point_ahead(g.wall_center, Angle::default(), min_dist)
                    } else {
                        move_towards(g.wall_center, pos, min_dist)
                    };
                    if let Some(t) = self.transform.get_mut(e) {
                        t.pos = bota_core::clamp_to_map(pushed);
                    }
                }
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// Refreshes Precision Aura (innate) and Marksmanship active indicator every tick.
    fn tick_drow_passives(&mut self) {
        let mut agi_grants: Vec<(Entity, Entity, i16)> = Vec::new();
        let mut marks_active: Vec<Entity> = Vec::new();
        for index in 0..self.seats.len() {
            let Some(hero) = self.seats[index].unit else {
                continue;
            };
            if !self.alive(hero) || self.wears_illusion(hero) {
                continue;
            }
            if self.carried_level(hero, Ab::PRECISION_AURA) > 0 && !self.broken(hero) {
                let agi_pct = self.ab_int(hero, PRECISION_AURA_DATA, "trueshot_agi_bonus", 0);
                let cur_agi = self
                    .stats
                    .get(hero)
                    .map_or(0, |s| s.attributes.agility.to_int());
                let prev_aura_agi = self
                    .modifiers
                    .get(hero)
                    .and_then(|m| {
                        m.active().find_map(|h| match h.kind {
                            Mk::StatMod {
                                effect: Ef::PRECISION_AURA_BUFF,
                                delta,
                                ..
                            } => Some(i32::from(delta.agi_delta)),
                            _ => None,
                        })
                    })
                    .unwrap_or(0);
                let agi_without_aura = (cur_agi - prev_aura_agi).max(0);
                let self_agi = ((i64::from(agi_without_aura) * i64::from(agi_pct)) / 100)
                    .clamp(0, i64::from(i16::MAX)) as i16;
                if self_agi > 0 {
                    agi_grants.push((hero, hero, self_agi));
                }
                let allies_pct = self.ab_int(
                    hero,
                    PRECISION_AURA_DATA,
                    "trueshot_agi_bonus_allies_pct",
                    0,
                );
                let ally_agi =
                    (i32::from(self_agi) * allies_pct / 100).clamp(0, i32::from(i16::MAX)) as i16;
                if ally_agi > 0
                    && let Some(pos) = self.pos(hero)
                {
                    let radius = self.ab_int(hero, PRECISION_AURA_DATA, "radius", 0);
                    for ally in self.allies_in_radius(hero, pos, radius, false) {
                        if ally != hero
                            && self.is_hero(ally)
                            && self
                                .def
                                .get(ally)
                                .is_some_and(|d| d.0.projectile_speed.is_some())
                        {
                            agi_grants.push((ally, hero, ally_agi));
                        }
                    }
                }
            }
            if self.is_marksmanship_active(hero) {
                marks_active.push(hero);
            }
        }
        for (target, owner, agi) in agi_grants {
            self.apply_ability_mod(
                target,
                Mk::StatMod {
                    effect: Ef::PRECISION_AURA_BUFF,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta {
                        agi_delta: agi,
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(owner),
                Ab::PRECISION_AURA,
                Some(2),
            );
        }
        for hero in marks_active {
            self.apply_ability_mod(
                hero,
                Mk::StatMod {
                    effect: Ef::MARKSMANSHIP_ACTIVE,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(hero),
                Ab::MARKSMANSHIP,
                Some(2),
            );
        }
    }

    fn unit_dir(&self, caster: Entity, from: Vec2, to: Vec2) -> Vec2 {
        let fallback = self
            .transform
            .get(caster)
            .map_or(Angle::default(), |t| t.facing);
        if to == from {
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
        }
    }

    pub(crate) fn teardown_drow_ranger(&mut self, entity: Entity, full: bool) {
        self.multishot_ends(entity, Target::None);
        if full {
            self.drow_ranger.gusts.retain(|g| g.owner != entity);
            self.drow_ranger.arrows.retain(|a| a.owner != entity);
            self.drow_ranger.wave_hits.retain(|w| w.owner != entity);
            self.drow_ranger.glaciers.retain(|g| g.owner != entity);
        }
    }
}
