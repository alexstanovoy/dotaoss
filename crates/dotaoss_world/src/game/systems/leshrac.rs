//! Leshrac (`npc_dota_hero_leshrac`) abilities: Split Earth, Diabolic Edict, Lightning Storm,
//! Nihilism (Scepter), Defilement (innate), and Pulse Nova.

use dotaoss_core::{ModFlags, ModifierKind as Mk, StatDelta, kind_def, percent_to_bp, rules};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Target, UnitKind, Vec2,
};

use crate::engine::Entity;
use crate::game::{
    AreaQuery, CastOrigin, CooldownAdjust, DiabolicEdict, Dispel, DispelPower, LightningStormChain,
    MAX_EDICTS, MAX_LIGHTNING_CHAINS, MAX_PULSE_NOVAS, Pierce, PulseNovaState, Purpose,
    RemovalReason, SplitEarthPulse, World, level_of,
};
use dotaoss_core::heroes::leshrac::data::{
    LESHRAC_DIABOLIC_EDICT_V as DIABOLIC_EDICT_V,
    LESHRAC_GREATER_LIGHTNING_STORM_V as GREATER_LIGHTNING_STORM_V,
    LESHRAC_LIGHTNING_STORM_V as LIGHTNING_STORM_V, LESHRAC_PULSE_NOVA_V as PULSE_NOVA_V,
    LESHRAC_SPLIT_EARTH_V as SPLIT_EARTH_V,
};

impl World {
    /// Whether `unit` currently has Pulse Nova toggled on.
    pub(crate) fn is_pulse_nova_on(&self, unit: Entity) -> bool {
        self.modifiers.get(unit).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::LESHRAC_PULSE_NOVA)
        })
    }

    /// Q — Split Earth: delayed AoE tree destruction, Magical damage (hits BKB), and Stun
    /// (attaches dormantly through BKB per Dota 7.42). Aghanim's Shard repeats 2 expanding
    /// pulses at 5s intervals.
    pub(crate) fn cast_split_earth(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some((_, to, side)) = self.validate_point_cast(caster, Ab::SPLIT_EARTH, target, None)
        else {
            return false;
        };
        let delay = self.lv_ticks(caster, &SPLIT_EARTH_V.delay, level).max(1);
        let radius = self.lv_int(caster, &SPLIT_EARTH_V.radius, level);
        let damage = self.lv_int(caster, &SPLIT_EARTH_V.ability_damage, level);
        let stun_ticks = self.lv_ticks(caster, &SPLIT_EARTH_V.duration, level).max(1);
        let repeats = self
            .lv_int(caster, &SPLIT_EARTH_V.shard_max_count, level)
            .clamp(0, 8) as u8;
        let repeat_delay = self.lv_ticks(caster, &SPLIT_EARTH_V.shard_secondary_delay, level);
        let radius_increase = self.lv_int(caster, &SPLIT_EARTH_V.shard_radius_increase, level);

        self.register_owned_record(SplitEarthPulse {
            owner: caster,
            team: side,
            center: to,
            radius,
            damage,
            stun_ticks,
            delay_left: delay,
            repeats_left: repeats,
            repeat_delay,
            radius_increase,
        });
        true
    }

    /// W — Diabolic Edict: periodic Pure-damage explosions around the caster that pierce BKB,
    /// damage enemy structures, and persist at Leshrac's death position if he is killed.
    pub(crate) fn cast_diabolic_edict(&mut self, caster: Entity, level: usize) -> bool {
        let Some((pos, side)) = self
            .alive(caster)
            .then(|| self.pos(caster).zip(self.team.get(caster).copied()))
            .flatten()
        else {
            return false;
        };
        let total_ticks = self
            .lv_ticks(caster, &DIABOLIC_EDICT_V.ability_duration, level)
            .max(1);
        let num_explosions = self
            .lv_int(caster, &DIABOLIC_EDICT_V.num_explosions, level)
            .clamp(1, 200) as u16;
        let radius = self.lv_int(caster, &DIABOLIC_EDICT_V.radius, level);
        let damage = self.lv_int(caster, &DIABOLIC_EDICT_V.damage, level);
        let targets = self
            .lv_int(caster, &DIABOLIC_EDICT_V.targets, level)
            .clamp(1, 8) as u8;

        self.apply_ability_mod(
            caster,
            Mk::stat_mod_stackable(Ef::LESHRAC_DIABOLIC_EDICT, StatDelta::ZERO, ModFlags::NONE),
            Some(caster),
            Ab::DIABOLIC_EDICT,
            Some(total_ticks),
        );

        if self.leshrac.edicts.len() >= MAX_EDICTS {
            self.leshrac.edicts.remove(0);
        }
        self.leshrac.edicts.push(DiabolicEdict {
            owner: caster,
            team: side,
            last_pos: pos,
            radius,
            damage,
            targets,
            num_explosions,
            total_ticks,
            elapsed: 0,
            fired: 0,
        });
        true
    }

    /// E — Lightning Storm: chain-jumping Magical damage (hits BKB) + 75% movement slow
    /// (attaches dormantly through BKB per Dota 7.42). Linken's/Lotus handled on primary via
    /// `BlockTiming::Cast`.
    pub(crate) fn cast_lightning_storm(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        self.start_lightning_storm(caster, level, target, false)
    }

    pub(crate) fn on_cast_lightning_storm(
        &mut self,
        caster: Entity,
        target: Target,
    ) -> Option<crate::game::CooldownAdjust> {
        let level = level_of(self, caster, Ab::LIGHTNING_STORM);
        crate::game::plain(self.cast_lightning_storm(caster, level, target))
    }

    /// A Lightning Storm its first target blocked still jumps on to the others.
    pub(crate) fn on_blocked_lightning_storm(&mut self, caster: Entity, target: Target) {
        let level = level_of(self, caster, Ab::LIGHTNING_STORM);
        self.start_lightning_storm(caster, level, target, true);
    }

    fn start_lightning_storm(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
        primary_blocked: bool,
    ) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, Ab::LIGHTNING_STORM, target, None, false)
        else {
            return false;
        };
        let damage = self.lv_int(caster, &LIGHTNING_STORM_V.damage, level);
        let jump_count = self
            .lv_int(caster, &LIGHTNING_STORM_V.jump_count, level)
            .clamp(1, 32) as u8;
        let radius = self.lv_int(caster, &LIGHTNING_STORM_V.radius, level);
        let jump_delay = self.lv(caster, &LIGHTNING_STORM_V.jump_delay, level).secs();
        let slow_pct = -self
            .laid_stat(Ef::LESHRAC_LIGHTNING_STORM_SLOW, caster, level)
            .delta
            .move_speed_pct();
        let slow_ticks = self.lv_ticks(caster, &LIGHTNING_STORM_V.slow_duration, level);

        if self.leshrac.chains.len() >= MAX_LIGHTNING_CHAINS {
            self.leshrac.chains.remove(0);
        }
        let origin = self.running_cast_origin(Some(caster));
        self.leshrac.chains.push(LightningStormChain {
            owner: caster,
            team: uc.side,
            at: uc.to,
            struck: vec![uc.target],
            primary_blocked,
            jumps_left: jump_count,
            radius,
            jump_delay: jump_delay.0,
            wait: 0,
            damage,
            origin,
            slow_pct,
            slow_ticks,
        });
        true
    }

    fn strike_lightning_storm_unit(
        &mut self,
        origin: CastOrigin,
        caster: Entity,
        victim: Entity,
        damage: i32,
        slow_pct: i16,
        slow_ticks: u32,
    ) {
        self.push_late_spell_hit(
            origin,
            Some(caster),
            Ab::LIGHTNING_STORM,
            victim,
            damage,
            Dk::Magical,
        );
        // Dota 7.42: non-piercing slow attaches dormantly through BKB (only spell-immune couriers
        // are excluded) so any remaining duration activates if BKB expires early.
        if self.alive(victim) && !self.is_spell_blocked(victim, false) && slow_ticks > 0 {
            self.apply_ability_stat_mod(
                victim,
                Mk::stat_mod(
                    Ef::LESHRAC_LIGHTNING_STORM_SLOW,
                    StatDelta {
                        move_speed_bp: percent_to_bp(-slow_pct),
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                Some(caster),
                Ab::LIGHTNING_STORM,
                Some(slow_ticks),
            );
        }
    }

    /// D (Scepter) — Nihilism (Dota 7.42 rework): 4s aura around Leshrac that continuously
    /// Basic-Dispels Leshrac and nearby enemy units while Disarming non-Debuff-Immune enemies
    /// inside the radius (with zero linger duration on exit or expiry).
    pub(crate) fn cast_nihilism(&mut self, caster: Entity) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let duration = self
            .lv_ticks(caster, &GREATER_LIGHTNING_STORM_V.duration, 0)
            .max(1);
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        self.apply_ability_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::LESHRAC_NIHILISM,
                self.laid_stat(Ef::LESHRAC_NIHILISM, caster, 0).delta,
                ModFlags::NONE,
            ),
            Some(caster),
            Ab::GREATER_LIGHTNING_STORM,
            Some(duration),
        );
        true
    }

    /// R — Pulse Nova toggle: turning OFF costs 0 mana and triggers the VPK 1.0s cooldown;
    /// turning ON immediately emits an AoE Magical pulse around the caster.
    pub(crate) fn toggle_pulse_nova(
        &mut self,
        caster: Entity,
        level: usize,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        if self.is_pulse_nova_on(caster) {
            self.turn_off_pulse_nova(caster);
            return Some(CooldownAdjust::None);
        }
        let resistance = Mk::stat_mod(
            Ef::LESHRAC_PULSE_NOVA,
            self.laid_stat(Ef::LESHRAC_PULSE_NOVA, caster, level).delta,
            ModFlags::NONE,
        );
        self.apply_ability_stat_mod(caster, resistance, Some(caster), Ab::PULSE_NOVA, None);
        self.emit_pulse_nova_wave(caster, level);

        let lightning_interval =
            self.lv_ticks(caster, &LIGHTNING_STORM_V.pulse_nova_lightning_interval, 0);
        let next_lightning = if lightning_interval > 0 {
            self.tick.saturating_add(lightning_interval)
        } else {
            0
        };
        self.leshrac.pulse_novas.retain(|p| p.owner != caster);
        if self.leshrac.pulse_novas.len() >= MAX_PULSE_NOVAS {
            self.leshrac.pulse_novas.remove(0);
        }
        self.leshrac.pulse_novas.push(PulseNovaState {
            owner: caster,
            level: level as u8,
            next_pulse_tick: self.tick.saturating_add(rules::TICKS_PER_SECOND),
            next_lightning_tick: next_lightning,
        });
        Some(CooldownAdjust::None)
    }

    fn turn_off_pulse_nova(&mut self, caster: Entity) {
        self.remove_modifiers_where(caster, RemovalReason::Consumed, |h| {
            h.kind.effect_id() == Ef::LESHRAC_PULSE_NOVA
        });
        self.leshrac.pulse_novas.retain(|p| p.owner != caster);
        self.ensure_stats(caster);
    }

    fn emit_pulse_nova_wave(&mut self, caster: Entity, level: usize) {
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let radius = self.lv_int(caster, &PULSE_NOVA_V.radius, level);
        let damage = self.lv_int(caster, &PULSE_NOVA_V.damage, level);
        for victim in self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), true) {
            self.push_spell_hit(Some(caster), Ab::PULSE_NOVA, victim, damage, Dk::Magical);
        }
    }

    /// Per-tick Leshrac update: Split Earth detonations, Diabolic Edict explosions,
    /// Lightning Storm chain jumps, Nihilism aura, and Pulse Nova drain/waves.
    #[inline(never)]
    pub(crate) fn tick_leshrac(&mut self) {
        self.tick_split_earths();
        self.tick_diabolic_edicts();
        self.tick_lightning_chains();
        self.tick_nihilism_auras();
        self.tick_pulse_novas();
    }

    fn tick_split_earths(&mut self) {
        self.advance_owned_records(Self::advance_split_earth);
    }

    fn advance_split_earth(&mut self, pulse: &mut SplitEarthPulse) -> bool {
        if pulse.delay_left > 1 {
            pulse.delay_left -= 1;
            return true;
        }
        let tree_r = self.ability_reach_units(pulse.owner, Ab::SPLIT_EARTH, pulse.radius);
        self.fell_trees_along(pulse.center, pulse.center, tree_r, pulse.owner);
        self.land_split_earth(
            pulse.owner,
            pulse.center,
            pulse.radius,
            pulse.damage,
            pulse.stun_ticks,
        );
        if pulse.repeats_left > 0 && pulse.repeat_delay > 0 {
            self.spawn_ground_zone(crate::game::GroundZone {
                damage: pulse.damage,
                modifier_ticks: pulse.stun_ticks,
                fells_trees: true,
                ..crate::game::GroundZone::new(
                    pulse.owner,
                    pulse.team,
                    Ab::SPLIT_EARTH,
                    pulse.center,
                    pulse.radius.saturating_add(pulse.radius_increase),
                    pulse.repeat_delay,
                )
                .with_impact(
                    self.tick,
                    crate::game::GroundImpactPayload::SplitEarth {
                        repeats_left: pulse.repeats_left - 1,
                        interval: pulse.repeat_delay,
                        radius_increase: pulse.radius_increase,
                    },
                )
            });
        }
        false
    }

    pub(super) fn land_split_earth(
        &mut self,
        owner: Entity,
        center: Vec2,
        radius: i32,
        damage: i32,
        stun_ticks: u32,
    ) {
        for victim in self.enemy_area_targets(owner, center, crate::game::Radius::aoe(radius), true)
        {
            self.push_spell_hit(Some(owner), Ab::SPLIT_EARTH, victim, damage, Dk::Magical);
            // The stun attaches dormantly through Avatar.
            if self.alive(victim) && !self.is_spell_blocked(victim, false) {
                self.apply_ability_mod(
                    victim,
                    Mk::Stunned,
                    Some(owner),
                    Ab::SPLIT_EARTH,
                    Some(stun_ticks),
                );
            }
        }
    }

    fn tick_diabolic_edicts(&mut self) {
        if self.leshrac.edicts.is_empty() {
            return;
        }
        let edicts = std::mem::take(&mut self.leshrac.edicts);
        let mut kept = Vec::with_capacity(edicts.len());
        for mut edict in edicts {
            // Diabolic Edict persists at Leshrac's death position if he is killed.
            if self.alive(edict.owner)
                && let Some(pos) = self.pos(edict.owner)
            {
                edict.last_pos = pos;
            }
            edict.elapsed = edict.elapsed.saturating_add(1);
            // The first goes off with the cast, each other an even share of the time later.
            let explosions = u64::from(edict.num_explosions);
            let begun = u64::from(edict.elapsed) * explosions / u64::from(edict.total_ticks.max(1));
            let due = (begun + 1).min(explosions) as u16;
            while edict.fired < due {
                edict.fired += 1;
                let center = edict.last_pos;
                let reach = self.ability_reach(edict.owner, Ab::DIABOLIC_EDICT, edict.radius);
                let mut pool: Vec<Entity> = self
                    .entities
                    .iter()
                    .filter(|&other| {
                        self.alive(other)
                            && self.team.get(other).is_some_and(|&t| t != edict.team)
                            && self.kind.get(other).is_some_and(|&k| {
                                let def = kind_def(k);
                                (def.struck_by_area_spells || def.structure) && def.selectable
                            })
                            && !self
                                .stats
                                .get(other)
                                .is_some_and(|s| s.invulnerable || s.out_of_world)
                            && self.pos(other).is_some_and(|p| {
                                let hull = self.hull.get(other).map_or(Fixed::ZERO, |h| h.bound);
                                p.within(center, reach + hull)
                            })
                    })
                    .collect();
                let count = usize::from(edict.targets).min(pool.len());
                for _ in 0..count {
                    let pick = self.rng.global(Purpose::Accuracy).below(pool.len() as u32) as usize;
                    let victim = pool.swap_remove(pick);
                    let mut hit = crate::game::Hit::spell_damage(
                        Some(edict.owner),
                        Some(dotaoss_proto::Inflictor::Ability(Ab::DIABOLIC_EDICT)),
                        victim,
                        edict.damage,
                        Dk::Pure,
                    );
                    hit = hit.with_pierces_immunity(true);
                    self.hits.push_back(hit);
                }
            }
            if edict.elapsed < edict.total_ticks {
                kept.push(edict);
            }
        }
        self.leshrac.edicts = kept;
    }

    fn tick_lightning_chains(&mut self) {
        if self.leshrac.chains.is_empty() {
            return;
        }
        let mut chains = std::mem::take(&mut self.leshrac.chains);
        chains.retain_mut(|chain| {
            // Count from the cast so the 250 ms jumps fall at ticks 8, 15, 23, ...
            chain.wait += 1;
            let first = dotaoss_core::Ms(chain.jump_delay).ticks().max(1);
            if chain.wait < first {
                return true;
            }
            // Only the primary is fixed at cast time. Each bounce selects a
            // visible enemy when that strike is due.
            let victim = if chain.wait == first {
                let primary = chain.struck[0];
                if self.is_spell_blocked(primary, false) {
                    return false;
                }
                primary
            } else {
                let jump = chain.struck.len() as u32 + 1;
                if chain.wait < dotaoss_core::Ms(chain.jump_delay * jump).ticks() {
                    return true;
                }
                let reach = self.ability_reach(chain.owner, Ab::LIGHTNING_STORM, chain.radius);
                let query = AreaQuery::enemies(chain.team, chain.at, reach, Pierce::Bkb)
                    .seen_by(chain.team)
                    .nearest();
                let Some(next) = self
                    .area_targets(query)
                    .into_iter()
                    .find(|e| !chain.struck.contains(e))
                else {
                    return false;
                };
                chain.struck.push(next);
                next
            };
            chain.at = self.pos(victim).unwrap_or(chain.at);
            if !(chain.wait == first && chain.primary_blocked) {
                self.strike_lightning_storm_unit(
                    chain.origin,
                    chain.owner,
                    victim,
                    chain.damage,
                    chain.slow_pct,
                    chain.slow_ticks,
                );
            }
            chain.jumps_left -= 1;
            chain.jumps_left > 0
        });
        self.leshrac.chains = chains;
    }

    fn tick_nihilism_auras(&mut self) {
        // Strip previous tick's Nihilism disarm first so leaving radius or Nihilism expiry has
        // zero linger duration.
        let previously_disarmed: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| self.wears_effect(e, Ef::LESHRAC_NIHILISM_DEBUFF))
            .collect();
        for victim in &previously_disarmed {
            self.remove_modifiers_where(*victim, RemovalReason::Expired, |h| {
                h.kind.effect_id() == Ef::LESHRAC_NIHILISM_DEBUFF
            });
        }

        let carriers: Vec<(Entity, Vec2)> = self
            .entities
            .iter()
            .filter(|&e| self.alive(e) && self.wears_effect(e, Ef::LESHRAC_NIHILISM))
            .filter_map(|e| self.pos(e).map(|p| (e, p)))
            .collect();
        let mut touched = previously_disarmed;
        for (caster, pos) in carriers {
            // Continuous Basic Dispel on non-invulnerable caster and nearby non-invulnerable enemies.
            if !self.stats.get(caster).is_some_and(|s| s.invulnerable) {
                self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
            }
            let radius = self.lv_int(caster, &GREATER_LIGHTNING_STORM_V.radius, 0);
            for victim in
                self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), false)
            {
                if !self.blocks_instant_effect(victim, false) {
                    self.dispel(victim, Dispel::Buffs, DispelPower::Basic);
                }
                self.apply_ability_mod(
                    victim,
                    Mk::state(Ef::LESHRAC_NIHILISM_DEBUFF, ModFlags::DISARMED),
                    Some(caster),
                    Ab::GREATER_LIGHTNING_STORM,
                    Some(2),
                );
                if !touched.contains(&victim) {
                    touched.push(victim);
                }
            }
        }
        for unit in touched {
            self.ensure_stats(unit);
        }
    }

    fn tick_pulse_novas(&mut self) {
        if self.leshrac.pulse_novas.is_empty() {
            return;
        }
        let novas = std::mem::take(&mut self.leshrac.pulse_novas);
        let mut kept = Vec::with_capacity(novas.len());
        for mut nova in novas {
            if !self.alive(nova.owner) || !self.is_pulse_nova_on(nova.owner) {
                self.remove_modifiers_where(nova.owner, RemovalReason::Teardown, |h| {
                    h.kind.effect_id() == Ef::LESHRAC_PULSE_NOVA
                });
                continue;
            }
            // Its waves are read live, at the rank and with the talents he has now. The resistance
            // it holds him in stays what it was as it was toggled on.
            let lvl = level_of(self, nova.owner, Ab::PULSE_NOVA);
            nova.level = u8::try_from(lvl).unwrap_or(u8::MAX);
            if self.tick >= nova.next_pulse_tick {
                let drain = if self.wtf {
                    0
                } else {
                    self.cost_after_rate(
                        nova.owner,
                        self.lv_int(nova.owner, &PULSE_NOVA_V.mana_cost_per_second, lvl),
                    )
                };
                let cur_mana = self.mana.get(nova.owner).map_or(0, |m| m.mana.to_int());
                if cur_mana < drain {
                    self.remove_stat_modifiers_where(nova.owner, RemovalReason::Consumed, |h| {
                        h.kind.effect_id() == Ef::LESHRAC_PULSE_NOVA
                    });
                    continue;
                }
                self.spend_mana(nova.owner, Fixed::from_int(drain));
                self.emit_pulse_nova_wave(nova.owner, lvl);
                nova.next_pulse_tick = self.tick.saturating_add(rules::TICKS_PER_SECOND);
            }
            self.tick_pulse_nova_lightning(&mut nova, lvl);
            kept.push(nova);
        }
        self.leshrac.pulse_novas = kept;
    }

    fn tick_pulse_nova_lightning(&mut self, nova: &mut PulseNovaState, lvl: usize) {
        let lightning_interval = self.lv_ticks(
            nova.owner,
            &LIGHTNING_STORM_V.pulse_nova_lightning_interval,
            0,
        );
        if lightning_interval > 0 {
            if nova.next_lightning_tick == 0 {
                nova.next_lightning_tick = self.tick.saturating_add(lightning_interval);
            } else if self.tick >= nova.next_lightning_tick {
                let ls_carried = self.carried_level(nova.owner, Ab::LIGHTNING_STORM);
                if ls_carried > 0
                    && let Some(pos) = self.pos(nova.owner)
                {
                    let radius = self.lv_int(nova.owner, &PULSE_NOVA_V.radius, lvl);
                    let mut candidates = self.enemy_area_targets(
                        nova.owner,
                        pos,
                        crate::game::Radius::aoe(radius),
                        true,
                    );
                    let hero = |e: &Entity| self.kind.get(*e) == Some(&UnitKind::Hero);
                    if candidates.iter().any(hero) {
                        candidates.retain(hero);
                    }
                    if !candidates.is_empty() {
                        let idx = self
                            .rng
                            .global(Purpose::Accuracy)
                            .below(candidates.len() as u32)
                            as usize;
                        let victim = candidates[idx];
                        let ls_lvl = usize::from(ls_carried - 1);
                        let dmg = self.lv_int(nova.owner, &LIGHTNING_STORM_V.damage, ls_lvl);
                        let slow_pct = self
                            .lv_int(nova.owner, &LIGHTNING_STORM_V.movespeed_slow, ls_lvl)
                            .clamp(0, 100) as i16;
                        let slow_ticks =
                            self.lv_ticks(nova.owner, &LIGHTNING_STORM_V.slow_duration, ls_lvl);
                        self.strike_lightning_storm_unit(
                            CastOrigin::Primary,
                            nova.owner,
                            victim,
                            dmg,
                            slow_pct,
                            slow_ticks,
                        );
                    }
                }
                nova.next_lightning_tick = self.tick.saturating_add(lightning_interval);
            }
        }
    }

    /// Cleans up Leshrac state on death, reincarnation, or `ResetHero`.
    /// Active ground Split Earth pulses, in-flight Lightning Storm chains, and Diabolic Edict
    /// persist through death/reincarnation and are cleared only on `full` (`Reset | Despawn`).
    #[inline(never)]
    pub(crate) fn teardown_leshrac(&mut self, entity: Entity, full: bool) {
        self.leshrac.pulse_novas.retain(|p| p.owner != entity);
        self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
            matches!(
                h.kind.effect_id(),
                Ef::LESHRAC_PULSE_NOVA | Ef::LESHRAC_NIHILISM
            )
        });
        if full {
            self.remove_modifiers_where(entity, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::LESHRAC_DIABOLIC_EDICT
            });
            self.leshrac.edicts.retain(|e| e.owner != entity);
            self.leshrac.chains.retain(|c| c.owner != entity);
        }
    }
}
