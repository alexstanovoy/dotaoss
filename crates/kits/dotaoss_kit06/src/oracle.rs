use dotaoss_core::heroes::oracle::data::{
    ORACLE_DIVINERS_DECK_V, ORACLE_FALSE_PROMISE_V, ORACLE_FATES_EDICT_V, ORACLE_FORTUNES_END_V,
    ORACLE_PURIFYING_FLAMES_V, ORACLE_RAIN_OF_DESTINY_V,
};
use dotaoss_core::{BarrierKind, Dispel as CoreDispel, ModFlags, ModifierKind, StatDelta, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, Team, Vec2};
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::systems::oracle::{
    CARD_COUNT, CARD_DEATH, CARD_THE_FOOL, CARD_THE_LOVERS, CARD_THE_TOWER, CARD_THE_WORLD,
    ConstantPurge, DivinersDeckState, FortunesEndChannel, MAX_CONSTANT_PURGE_TARGETS,
    MAX_DIVINERS_DECKS, MAX_ORACLE_CHANNELS, PromiseSettlement, RainOfDestinyZone,
    diviners_next_effect, is_diviners_deck_effect, is_diviners_next_effect, roll_next_tarot_card,
};
use dotaoss_sim::game::{
    CastCx, CastResult, Dispel, DispelPower, Entity, FortunesEndImpact, Hit, Landed, Modifier,
    ModifierRuntime, Purpose, RemovalReason, Stream, TrackingPayload, TrackingProjectile, WENT_OFF,
    World, push_bounded, wire_id,
};

#[dotaoss_derive::kit(OracleKit)]
impl World {
    /// Q — Fortune's End: starts channeling on an ally or enemy unit.
    pub fn fortunes_end_begins(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let uc = self.unit_aimed(cast)?;
        let level = self.carried_level(caster, AbilityId::FORTUNES_END).max(1);
        let instance = self.current_cast_instance();
        self.oracle
            .channels
            .retain(|c| !(c.caster == caster && c.instance == instance));
        if self.oracle.channels.len() < MAX_ORACLE_CHANNELS {
            self.oracle.channels.push(FortunesEndChannel {
                caster,
                instance,
                target: uc.target,
                level,
                started_tick: self.tick,
            });
        }
        WENT_OFF
    }

    /// Q — Fortune's End: per-tick channel maintenance.
    pub fn fortunes_end_holds(&mut self, caster: Entity, _target: Target) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let instance = self.current_cast_instance();
        self.oracle.channels.iter().any(|channel| {
            channel.caster == caster && channel.instance == instance && self.alive(channel.target)
        })
    }

    /// Q — Fortune's End: releases a shared `TrackingProjectile` bolt on channel end/cancel.
    pub fn fortunes_end_release(&mut self, caster: Entity, _target: Target) {
        let instance = self.current_cast_instance();
        let Some(idx) = self
            .oracle
            .channels
            .iter()
            .position(|c| c.caster == caster && c.instance == instance)
        else {
            return;
        };
        let ch = self.oracle.channels.remove(idx);
        let lvl_idx = usize::from(ch.level.saturating_sub(1)).min(3);
        let data = &ORACLE_FORTUNES_END_V;
        let max_ch = self.lv_ticks(caster, &data.channel_time, lvl_idx).max(1);
        let min_root = self.lv_ticks(caster, &data.minimum_purge_duration, lvl_idx);
        let max_root = self.lv_ticks(caster, &data.maximum_purge_duration, lvl_idx);
        let elapsed = self.tick.saturating_sub(ch.started_tick).min(max_ch);
        let span = max_root.saturating_sub(min_root);
        let root_ticks =
            min_root + ((u64::from(span) * u64::from(elapsed)) / u64::from(max_ch)) as u32;
        let speed = self.lv_int(caster, &data.bolt_speed, lvl_idx).max(1);
        let dmg = self.lv_int(caster, &data.damage, lvl_idx);
        let radius = self.lv_int(caster, &data.radius, lvl_idx);
        let purge_constantly = self.lv_int(caster, &data.purge_constantly, lvl_idx) > 0;
        let from = self.pos(caster).unwrap_or(Vec2::ZERO);
        let source_team = self.team.get(caster).copied().unwrap_or(Team::Neutral);
        self.spawn_tracking_projectile(
            from,
            source_team,
            TrackingProjectile {
                owner: caster,
                target: ch.target,
                last_pos: self.pos(ch.target).unwrap_or(from),
                speed,
                disjointable: false,
                payload: TrackingPayload::FortunesEnd(FortunesEndImpact {
                    damage: dmg,
                    root_ticks,
                    radius,
                    purge_constantly,
                    reflected: self.running_reflected_cast(),
                    source_team,
                }),
            },
        );
    }

    /// Resolves a Fortune's End `TrackingProjectile` arrival: Basic Dispel debuffs on allies in
    /// AoE, Magical nuke + Basic Dispel buffs + Root on enemies in AoE.
    pub fn impact_fortunes_end_projectile(
        &mut self,
        missile: Entity,
        proj: TrackingProjectile,
        impact: FortunesEndImpact,
    ) {
        let ability = AbilityId::FORTUNES_END;
        let impact_pos = if self.alive(proj.target) {
            self.pos(proj.target).unwrap_or(proj.last_pos)
        } else {
            proj.last_pos
        };
        self.emit_projectile_landed(missile, &proj, impact_pos);
        // A bolt that a spell block stops spares those around its target too.
        if self.alive(proj.target)
            && !self.is_out_of_world(proj.target)
            && self.resolve_projectile_spell_shield(
                missile,
                proj.owner,
                proj.target,
                ability,
                impact.source_team,
                impact.reflected,
            )
        {
            return;
        }
        let reach = self.ability_reach(proj.owner, AbilityId::FORTUNES_END, impact.radius);
        let candidates = self.candidates();
        let mut targets: Vec<_> = self
            .near(proj.owner, impact_pos, reach, &candidates)
            .filter(|&target| self.fortunes_end_reaches(target, impact_pos, reach))
            .collect();
        targets.sort_unstable();
        for target in targets {
            if self.team.get(target) == Some(&impact.source_team) {
                self.dispel(target, Dispel::Debuffs, DispelPower::Basic);
                if impact.purge_constantly && impact.root_ticks > 0 {
                    self.record_constant_purge(target, true, impact.root_ticks);
                }
            } else {
                self.apply_fortunes_end_enemy(
                    Hit {
                        reflected: impact.reflected,
                        ..Hit::spell_damage(
                            Some(proj.owner),
                            dotaoss_core::Credit::Ability(ability),
                            target,
                            impact.damage,
                            DamageKind::Magical,
                        )
                    },
                    impact.root_ticks,
                    impact.purge_constantly,
                );
            }
        }
    }

    fn fortunes_end_reaches(&self, target: Entity, center: Vec2, reach: Fixed) -> bool {
        self.alive(target)
            && !self.is_out_of_world(target)
            && self.kind.get(target).is_some_and(|&kind| {
                let def = dotaoss_core::kind_def(kind);
                def.struck_by_area_spells && def.selectable
            })
            && self.pos(target).is_some_and(|pos| {
                let hull = self.hull.get(target).map_or(Fixed::ZERO, |hull| hull.bound);
                pos.within(center, reach + hull)
            })
    }

    fn apply_fortunes_end_enemy(&mut self, hit: Hit, root_ticks: u32, purge_constantly: bool) {
        let enemy = hit.target;
        let caster = hit.source;
        self.hits.push_back(hit);
        if !self.blocks_instant_effect(enemy, false) {
            self.dispel(enemy, Dispel::Buffs, DispelPower::Basic);
        }
        if root_ticks > 0 {
            let root_mod = ModifierKind::state(EffectId::ORACLE_FORTUNES_END, ModFlags::NONE);
            self.put_modifier(
                enemy,
                Modifier::from_delta(
                    root_mod,
                    caster,
                    Some(Inflictor::Ability(AbilityId::FORTUNES_END)),
                    Some(root_ticks),
                )
                .with_extra(dotaoss_sim::game::ModifierExtra {
                    runtime: purge_constantly.then_some(ModifierRuntime::FortunesEndPurge),
                    ..Default::default()
                }),
            );
            if purge_constantly {
                self.record_constant_purge(enemy, false, root_ticks);
            }
            self.ensure_stats(enemy);
        }
    }

    fn record_constant_purge(&mut self, target: Entity, ally: bool, ticks: u32) {
        let until_tick = self.tick.saturating_add(ticks);
        if let Some(entry) = self
            .oracle
            .constant_purge_targets
            .iter_mut()
            .find(|p| p.target == target && p.ally == ally)
        {
            entry.until_tick = entry.until_tick.max(until_tick);
            return;
        }
        if self.oracle.constant_purge_targets.len() < MAX_CONSTANT_PURGE_TARGETS {
            self.oracle.constant_purge_targets.push(ConstantPurge {
                target,
                ally,
                until_tick,
            });
        }
    }

    /// W — Fate's Edict: disarms and grants 100% Magic Resistance to either an ally or an enemy.
    pub fn cast_fates_edict(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let idx = level.min(3);
        let dur = self.lv_ticks(caster, &ORACLE_FATES_EDICT_V.duration, idx);
        let effect = EffectId::ORACLE_FATES_EDICT;
        let mod_kind = ModifierKind::stat_mod(
            effect,
            self.laid_stat(effect, caster, idx).delta,
            ModFlags::NONE,
        );
        self.lay_stat_mod(uc.target, mod_kind, caster, AbilityId::FATES_EDICT, dur);
        WENT_OFF
    }

    /// E — Purifying Flames: instant Magical nuke (non-lethal on allies, +25% enemy damage with
    /// L15L talent) followed by stackable healing every 0.1 seconds.
    pub fn cast_purifying_flames(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let on = uc.target;
        let ally = !self.foes(caster, on);
        let idx = level.min(3);
        let data = &ORACLE_PURIFYING_FLAMES_V;
        let base_dmg = self.lv_int(caster, &data.damage, idx);
        let dmg = if ally {
            base_dmg
        } else {
            let mult_milli = self.lv(caster, &data.damage_modifier, idx).0.max(1000);
            ((i64::from(base_dmg) * i64::from(mult_milli)) / 1000) as i32
        };
        let heal_per_sec = self.lv_int(caster, &data.heal_per_second, idx);
        let dur = self.lv_ticks(caster, &data.duration, idx);
        self.hits.push_back(Hit {
            spares: ally,
            reflected: self.running_reflected_cast(),
            ..Hit::spell_damage(
                Some(caster),
                dotaoss_core::Credit::Ability(AbilityId::PURIFYING_FLAMES),
                on,
                dmg,
                DamageKind::Magical,
            )
        });
        let interval = self.lv_ticks(caster, &data.tick_rate, idx).max(1);
        self.lay_stat_mod(
            on,
            ModifierKind::periodic(
                EffectId::ORACLE_PURIFYING_FLAMES,
                period_of(interval),
                Fixed::from_ratio(
                    heal_per_sec * interval as i32,
                    rules::TICKS_PER_SECOND as i32,
                )
                .raw,
                DamageKind::Magical,
                true,
                false,
                self.tick,
                dotaoss_core::PeriodicStats::ZERO,
                ModFlags::NONE,
            ),
            caster,
            AbilityId::PURIFYING_FLAMES,
            dur,
        );
        WENT_OFF
    }

    /// D — Rain of Destiny (Aghanim's Shard): ground zone healing allies (+15% heal amp) and
    /// damaging enemies (-15% heal amp) every second.
    pub fn cast_rain_of_destiny(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let (_, aim, _) = self.point_aimed(cast)?;
        let data = &ORACLE_RAIN_OF_DESTINY_V;
        let radius = self.lv_int(caster, &data.radius, 0);
        let duration = self.lv_ticks(caster, &data.duration, 0);
        let tick_rate = self.lv_ticks(caster, &data.tick_rate, 0).max(1);
        let dmg_per_sec = self.lv_int(caster, &data.damage, 0);
        let heal_amp = self
            .laid_stat(EffectId::ORACLE_RAIN_OF_DESTINY, caster, 0)
            .delta
            .heal_amp_pct;
        let team = self.team.get(caster).copied().unwrap_or(Team::Radiant);
        let zone = RainOfDestinyZone {
            caster,
            team,
            center: aim,
            radius,
            remaining_ticks: duration,
            tick_rate,
            elapsed_ticks: 0,
            dmg_per_sec,
            heal_amp,
        };
        self.register_owned_record(zone);
        self.pulse_rain_of_destiny_auras(caster, aim, radius, heal_amp);
        self.beat_rain_of_destiny(zone);
        WENT_OFF
    }

    fn pulse_rain_of_destiny_auras(
        &mut self,
        caster: Entity,
        center: Vec2,
        radius: i32,
        heal_amp: i16,
    ) {
        for ally in self.allies_in_radius(caster, center, radius, true) {
            self.lay_stat_mod(
                ally,
                ModifierKind::stat_mod(
                    EffectId::ORACLE_RAIN_OF_DESTINY,
                    StatDelta {
                        heal_amp_pct: heal_amp,
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                caster,
                AbilityId::RAIN_OF_DESTINY,
                rules::AURA_LINGER_TICKS,
            );
        }
        for enemy in
            self.enemy_area_targets(caster, center, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            self.lay_stat_mod(
                enemy,
                ModifierKind::stat_mod(
                    EffectId::ORACLE_RAIN_OF_DESTINY,
                    StatDelta {
                        heal_amp_pct: -heal_amp,
                        ..StatDelta::ZERO
                    },
                    ModFlags::NONE,
                ),
                caster,
                AbilityId::RAIN_OF_DESTINY,
                rules::AURA_LINGER_TICKS,
            );
        }
    }

    /// R — False Promise: friendly-hero-only Strong Dispel + delays all incoming damage and
    /// doubles all delayed healing until expiry.
    pub fn cast_false_promise(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let on = uc.target;
        let idx = level.min(2);
        self.dispel(on, Dispel::Debuffs, DispelPower::Strong);
        self.apply_false_promise_buff(caster, on, idx);
        WENT_OFF
    }

    fn apply_false_promise_buff(&mut self, caster: Entity, on: Entity, idx: usize) {
        let data = &ORACLE_FALSE_PROMISE_V;
        let dur = self.lv_ticks(caster, &data.duration, idx);
        let heal_amp_pct = self.lv_int(caster, &data.heal_amp_pct, idx);
        let mut ledger = self
            .modifiers
            .promise_ledger(on)
            .copied()
            .unwrap_or_default();
        ledger.healing_bonus_pct = heal_amp_pct;
        self.put_modifier(
            on,
            Modifier::from_delta(
                self.laid_mod(EffectId::ORACLE_FALSE_PROMISE, caster, idx),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::FALSE_PROMISE)),
                Some(dur),
            )
            .with_extra(dotaoss_sim::game::ModifierExtra {
                runtime: Some(ModifierRuntime::FalsePromise(ledger)),
                ..Default::default()
            }),
        );
        if let Some(index) = self
            .oracle
            .false_promises
            .iter()
            .position(|fp| fp.target == on)
            && let Some(active) = self.modifiers.promise_ledger(on)
        {
            *active = self.oracle.false_promises.remove(index).ledger;
            active.healing_bonus_pct = heal_amp_pct;
        }
        self.ensure_stats(on);
    }

    pub fn on_false_promise_expired(&mut self, target: Entity, removed: &Modifier) {
        if let Some(ModifierRuntime::FalsePromise(ledger)) = self.modifiers.runtime(removed)
            && (ledger.healing > 0 || ledger.lethal_damage > 0 || ledger.nonlethal_damage > 0)
        {
            let health = self.health.get(target).map_or(Fixed::ZERO, |pool| pool.hp);
            self.oracle.false_promises.push(PromiseSettlement {
                target,
                caster: removed.source,
                health,
                ledger,
            });
        }
    }

    pub fn settle_false_promises(&mut self) {
        let mut pending = std::mem::take(&mut self.oracle.false_promises);
        pending.retain(|&promise| {
            if !self.alive(promise.target) {
                return false;
            }
            if self.is_out_of_world(promise.target)
                || self
                    .stats
                    .get(promise.target)
                    .is_some_and(|s| s.invulnerable)
            {
                if let Some(pool) = self.health.get_mut(promise.target) {
                    pool.hp = pool.hp.min(promise.health);
                }
                return true;
            }
            self.settle_false_promise(promise);
            false
        });
        self.oracle.false_promises = pending;
    }

    fn settle_false_promise(&mut self, promise: PromiseSettlement) {
        let PromiseSettlement {
            target,
            caster,
            ledger,
            ..
        } = promise;
        let healing = ledger
            .healing
            .saturating_mul(i64::from(100 + ledger.healing_bonus_pct))
            / 100;
        let net = healing
            .saturating_sub(ledger.lethal_damage)
            .saturating_sub(ledger.nonlethal_damage);
        if net > 0 {
            self.heal_false_promise(target, caster, net);
        } else if net < 0 {
            let lethal = ledger.lethal_damage.saturating_sub(healing);
            let has_lethal_damage = self
                .health
                .get(target)
                .is_some_and(|pool| lethal >= i64::from(pool.hp.raw));
            self.hits.push_back(Hit {
                spell: false,
                removal: true,
                spares: !has_lethal_damage,
                ..Hit::spell_damage(
                    ledger.attacker.or(caster),
                    dotaoss_core::Credit::from_option(
                        ledger.inflictor,
                        dotaoss_core::Credit::Ability(AbilityId::FALSE_PROMISE),
                    ),
                    target,
                    Fixed {
                        raw: net.saturating_neg().min(i64::from(i32::MAX)) as i32,
                    },
                    DamageKind::Pure,
                )
                .unamplified()
                .with_effect(dotaoss_sim::game::HitEffect::PromiseSettlement)
            });
        }
    }

    fn heal_false_promise(&mut self, target: Entity, caster: Option<Entity>, net: i64) {
        let restored = Fixed {
            raw: net.min(i64::from(i32::MAX)) as i32,
        };
        // The settlement is the caster's heal: the caster's outgoing amplification raises it
        // (Dota 7.42a, build 6997: Holy Locket's raises Sven's settled heal to 1311).
        let route = dotaoss_sim::game::systems::restoration::HealRoute {
            scaling: dotaoss_sim::game::systems::restoration::Scaling::Settled,
            pending: dotaoss_sim::game::systems::restoration::Pending::PromiseSettlement,
            ..dotaoss_sim::game::systems::restoration::HealRoute::heal(caster, None)
        };
        let gained = dotaoss_sim::game::systems::restoration::heal(
            target,
            restored,
            route,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if gained > Fixed::ZERO
            && let Some(caster) = caster
        {
            self.tell_healed(
                (caster, Inflictor::Ability(AbilityId::FALSE_PROMISE)),
                target,
                gained.to_int(),
                0,
            );
        }
    }

    fn apply_diviners_card(&mut self, unit: Entity, card: u8, next_card: u8, duration: u32) {
        self.remove_modifiers_where(unit, RemovalReason::Teardown, |h| {
            is_diviners_deck_effect(h.kind.effect_id())
        });
        let data = &ORACLE_DIVINERS_DECK_V;
        let kind = match card {
            CARD_DEATH => self.laid_mod(EffectId::ORACLE_DECK_DEATH, unit, 0),
            CARD_THE_FOOL => ModifierKind::state(EffectId::ORACLE_DECK_THE_FOOL, ModFlags::NONE),
            CARD_THE_WORLD => ModifierKind::state(EffectId::ORACLE_DECK_THE_WORLD, ModFlags::NONE),
            CARD_THE_LOVERS => self.laid_mod(EffectId::ORACLE_DECK_THE_LOVERS, unit, 0),
            _ => {
                let barrier = self.lv_int(unit, &data.barrier_amount, 0).max(1);
                ModifierKind::Barrier {
                    effect: EffectId::ORACLE_DECK_THE_TOWER,
                    kind: BarrierKind::All,
                    dispel: CoreDispel::No,
                    remaining: barrier,
                }
                .into()
            }
        };
        self.lay_stat_mod(unit, kind, unit, AbilityId::DIVINERS_DECK, duration);
        self.sync_diviners_next_card(unit, next_card);
    }

    fn sync_diviners_next_card(&mut self, unit: Entity, next_card: u8) {
        let wanted = diviners_next_effect(next_card);
        if self.has_effect(unit, wanted) {
            return;
        }
        self.remove_modifiers_where(unit, RemovalReason::Teardown, |h| {
            is_diviners_next_effect(h.kind.effect_id())
        });
        self.put_modifier(
            unit,
            Modifier::new(
                ModifierKind::Marker { effect: wanted },
                Some(unit),
                Some(Inflictor::Ability(AbilityId::DIVINERS_DECK)),
                None,
            ),
        );
    }

    /// Damage hook for Oracle: resets Diviner's Deck (The Tower) barrier restore timer.
    #[inline(never)]
    pub fn on_damage_oracle(&mut self, felt: &[Landed]) {
        if self.oracle.decks.is_empty() {
            return;
        }
        let restore_ticks = ORACLE_DIVINERS_DECK_V
            .barrier_restore_time
            .at(0)
            .secs()
            .ticks();
        for blow in felt {
            if blow.amount <= 0 && blow.dealt_damage == dotaoss_core::Damage::ZERO {
                continue;
            }
            if let Some(deck) = self
                .oracle
                .decks
                .iter_mut()
                .find(|d| d.unit == blow.target && d.current_card == CARD_THE_TOWER)
            {
                deck.tower_cd_ticks = restore_ticks;
            }
        }
    }

    /// Per-tick pass for Oracle.
    #[inline(never)]
    pub fn tick_oracle(&mut self) {
        self.tick_oracle_constant_purge();
        self.tick_oracle_rain_zones();
        self.tick_oracle_hero_passives();
    }

    fn tick_oracle_constant_purge(&mut self) {
        if self.oracle.constant_purge_targets.is_empty() {
            return;
        }
        let mut targets = std::mem::take(&mut self.oracle.constant_purge_targets);
        let now = self.tick;
        targets.retain(|p| {
            if !self.alive(p.target) {
                return false;
            }
            if p.ally {
                now < p.until_tick
            } else {
                self.modifiers.get(p.target).is_some_and(|m| {
                    m.active().any(|h| {
                        h.kind.effect_id() == EffectId::ORACLE_FORTUNES_END
                            && self.modifiers.runtime(h) == Some(ModifierRuntime::FortunesEndPurge)
                    })
                })
            }
        });
        for &p in &targets {
            if p.ally {
                self.dispel(p.target, Dispel::Debuffs, DispelPower::Basic);
            } else if !self.blocks_instant_effect(p.target, false) {
                self.dispel(p.target, Dispel::Buffs, DispelPower::Basic);
            }
        }
        self.oracle.constant_purge_targets = targets;
    }

    fn tick_oracle_rain_zones(&mut self) {
        let mut pulses = Vec::new();
        self.advance_owned_records(|_, zone: &mut RainOfDestinyZone| {
            if zone.remaining_ticks == 0 {
                return false;
            }
            zone.remaining_ticks -= 1;
            zone.elapsed_ticks += 1;
            pulses.push((*zone, beats(zone.elapsed_ticks, period_of(zone.tick_rate))));
            zone.remaining_ticks > 0
        });
        for (z, do_dmg) in pulses {
            self.pulse_rain_of_destiny_auras(z.caster, z.center, z.radius, z.heal_amp);
            if do_dmg {
                self.beat_rain_of_destiny(z);
            }
        }
    }

    /// One beat of a rain: it wounds the enemies in it and heals the allies.
    fn beat_rain_of_destiny(&mut self, z: RainOfDestinyZone) {
        if z.dmg_per_sec <= 0 {
            return;
        }
        for enemy in self.enemy_area_targets(
            z.caster,
            z.center,
            dotaoss_sim::game::Radius::aoe(z.radius),
            true,
        ) {
            self.magic_hit(z.caster, AbilityId::RAIN_OF_DESTINY, enemy, z.dmg_per_sec);
        }
        for ally in self.allies_in_radius(z.caster, z.center, z.radius, true) {
            let healed = dotaoss_sim::game::systems::restoration::heal_from(
                Some(z.caster),
                ally,
                Fixed::from_int(z.dmg_per_sec),
                None,
                &self.stats,
                &mut self.health,
                &mut self.modifiers,
            );
            if healed > Fixed::ZERO {
                self.tell_healed(
                    (z.caster, Inflictor::Ability(AbilityId::RAIN_OF_DESTINY)),
                    ally,
                    healed.to_int(),
                    0,
                );
            }
        }
    }

    fn tick_oracle_hero_passives(&mut self) {
        for hero in self.kit_carrying_heroes() {
            if !self.alive(hero) {
                continue;
            }
            if self.has_ability_or_innate(hero, AbilityId::PROGNOSTICATE)
                && !self.has_effect(hero, EffectId::ORACLE_PROGNOSTICATE)
            {
                self.apply_ability_mod(
                    hero,
                    ModifierKind::state(EffectId::ORACLE_PROGNOSTICATE, ModFlags::NONE),
                    Some(hero),
                    AbilityId::PROGNOSTICATE,
                    None,
                );
            }
            self.tick_diviners_deck_for(hero);
        }
    }

    fn diviners_deck_stream(&self, hero: Entity) -> Stream {
        self.rng
            .for_unit_at_tick(Purpose::DivinersDeck, wire_id(hero), self.tick)
    }

    fn tick_diviners_deck_for(&mut self, hero: Entity) {
        let active = self.carried_level(hero, AbilityId::DIVINERS_DECK) > 0
            && self.lv_int(hero, &ORACLE_DIVINERS_DECK_V.enabled, 0) > 0;
        if !active {
            if let Some(pos) = self.oracle.decks.iter().position(|d| d.unit == hero) {
                self.oracle.decks.remove(pos);
                self.remove_stat_modifiers_where(hero, RemovalReason::Teardown, |h| {
                    is_diviners_deck_effect(h.kind.effect_id())
                        || is_diviners_next_effect(h.kind.effect_id())
                });
            }
            return;
        }
        let dur = self
            .lv_ticks(hero, &ORACLE_DIVINERS_DECK_V.duration, 0)
            .max(1);
        let Some(pos) = self.oracle.decks.iter().position(|d| d.unit == hero) else {
            let mut cards = self.diviners_deck_stream(hero);
            let cur = cards.below(CARD_COUNT) as u8;
            let next = roll_next_tarot_card(&mut cards, cur);
            push_bounded(
                &mut self.oracle.decks,
                MAX_DIVINERS_DECKS,
                DivinersDeckState {
                    unit: hero,
                    current_card: cur,
                    next_card: next,
                    ticks_left: dur,
                    tower_cd_ticks: 0,
                },
            );
            self.apply_diviners_card(hero, cur, next, dur);
            return;
        };
        if self.oracle.decks[pos].ticks_left <= 1 {
            let new_cur = self.oracle.decks[pos].next_card;
            let new_next = roll_next_tarot_card(&mut self.diviners_deck_stream(hero), new_cur);
            let d = &mut self.oracle.decks[pos];
            d.current_card = new_cur;
            d.next_card = new_next;
            d.ticks_left = dur;
            d.tower_cd_ticks = 0;
            self.apply_diviners_card(hero, new_cur, new_next, dur);
        } else {
            self.oracle.decks[pos].ticks_left -= 1;
            let d = &mut self.oracle.decks[pos];
            if d.current_card == CARD_THE_TOWER && d.tower_cd_ticks > 0 {
                d.tower_cd_ticks -= 1;
                if d.tower_cd_ticks == 0 {
                    let left = d.ticks_left;
                    let next_card = d.next_card;
                    self.apply_diviners_card(hero, CARD_THE_TOWER, next_card, left);
                }
            }
            self.restore_stripped_diviners_card(hero, pos);
        }
    }

    /// Death strips the drawn card's buff while the deck keeps the draw and its clock: the card
    /// goes back on for the time it still has. The Tower's barrier, broken and waiting on its
    /// restore timer, stays off until that timer brings it back.
    fn restore_stripped_diviners_card(&mut self, hero: Entity, pos: usize) {
        let deck = self.oracle.decks[pos];
        let restoring_tower = deck.current_card == CARD_THE_TOWER && deck.tower_cd_ticks > 0;
        let held = self.modifiers.get(hero).is_some_and(|on| {
            on.active()
                .any(|h| is_diviners_deck_effect(h.kind.effect_id()))
        });
        if !held && !restoring_tower {
            self.apply_diviners_card(hero, deck.current_card, deck.next_card, deck.ticks_left);
        } else {
            self.sync_diviners_next_card(hero, deck.next_card);
        }
    }

    /// Exhaustive teardown of Oracle runtime state on Death, Reincarnation, Reset, or Despawn.
    #[inline(never)]
    pub fn teardown_oracle(&mut self, entity: Entity, full: bool) {
        self.oracle.channels.retain(|c| c.caster != entity);
        self.oracle.false_promises.retain(|fp| fp.target != entity);
        self.oracle
            .constant_purge_targets
            .retain(|p| p.target != entity);
        if full {
            self.oracle.decks.retain(|d| d.unit != entity);
        }
    }
}
