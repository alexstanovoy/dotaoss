use dotaoss_core::heroes::broodmother::data::{
    BROODMOTHER_INCAPACITATING_BITE_V, BROODMOTHER_INSATIABLE_HUNGER_V, BROODMOTHER_POISON_STING_V,
    BROODMOTHER_SPAWN_SPIDERITE_V, BROODMOTHER_SPAWN_SPIDERLINGS_V, BROODMOTHER_SPIDERS_MILK_V,
    BROODMOTHER_SPIN_WEB_V, BROODMOTHER_STICKY_SNARE_V,
};
use dotaoss_core::heroes::broodmother::{SPIDERLING_UNITS, WEB_UNIT};
use dotaoss_core::{
    Laying, ModFlags, ModifierKind, StatDelta, clamp_to_map, percent_to_bp, rules,
    segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Inflictor, Period, Target, Team, UnitKind, Vec2,
};
use dotaoss_sim::game::systems::broodmother::{
    HungerClock, MAX_SNARES_PER_OWNER, MAX_SPIDERLING_MARKS_PER_VICTIM, MAX_WEBS_PER_OWNER,
    SNARE_TRIGGER_RADIUS, Spiderling, SpiderlingMark, SpiderlingPayload, SpinWebZone,
    StickySnareWire, brood_debuff, hunger_kind, hunger_modifier,
};
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::{
    CastCx, CastResult, Entity, Hit, Modifier, StatBonus, TrackingPayload, TrackingProjectile,
    WENT_OFF, World, retain_state,
};

#[dotaoss_derive::kit(BroodmotherKit)]
impl World {
    pub fn cast_insatiable_hunger(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let data = &BROODMOTHER_INSATIABLE_HUNGER_V;
        let damage_bp = self
            .laid_stat(EffectId::INSATIABLE_HUNGER, caster, level)
            .delta
            .damage_bp;
        let lifesteal = self.lv_int(caster, &data.lifesteal_pct, level);
        let bat_cut_ms = self.lv(caster, &data.bat_bonus, level).0.max(0) as u32;
        let duration = self.lv_ticks(caster, &data.duration, level);
        self.put_modifier(
            caster,
            hunger_modifier(
                caster,
                damage_bp,
                lifesteal,
                bat_cut_ms,
                duration + rules::AURA_LINGER_TICKS,
            ),
        );
        self.broodmother
            .active_hungers
            .retain(|clock| clock.caster != caster);
        self.broodmother.active_hungers.push(HungerClock {
            caster,
            level: level as u8,
            started: self.tick,
            ends_at: self.tick + duration,
        });
        self.ensure_stats(caster);
        WENT_OFF
    }

    /// W — Spin Web: charge-based permanent web zone granting unobstructed movement and
    /// movement speed to Broodmother and her spiders; evicts oldest past `count`.
    pub fn cast_spin_web(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let Target::Pos(aim) = target else {
            return None;
        };
        let aim = clamp_to_map(aim);
        let range = self.touches_spin_web(caster, aim).then_some(0);
        let (_, aim, team) =
            self.validate_point_cast(caster, AbilityId::SPIN_WEB, Target::Pos(aim), range)?;
        let cd = self.consume_ability_charge(caster, AbilityId::SPIN_WEB)?;
        let max_webs = self
            .lv_int(caster, &BROODMOTHER_SPIN_WEB_V.count, level)
            .clamp(1, MAX_WEBS_PER_OWNER as i32) as usize;
        let radius = self.lv_aoe(caster, &BROODMOTHER_SPIN_WEB_V.radius, level);

        let entity = self.spawn_timed_summon(
            caster,
            AbilityId::SPIN_WEB,
            &WEB_UNIT,
            aim,
            0,
            None,
            max_webs,
        );
        self.give_summon_spell(entity, AbilityId::DESTROY_SPIN_WEB, 0);
        self.broodmother.webs.push(SpinWebZone {
            entity,
            destroyed: false,
            owner: caster,
            team,
            center: aim,
            radius,
        });
        Some(cd)
    }

    pub fn cast_destroy_spin_web(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let web = self
            .broodmother
            .webs
            .iter_mut()
            .find(|w| w.entity == caster && !w.destroyed)?;
        web.destroyed = true;
        WENT_OFF
    }

    fn snare_placement(&self, caster: Entity, target: Target) -> Option<(Vec2, Vec2, Team)> {
        let Target::Vector { start, end } = target else {
            return None;
        };
        let (start, end) = (clamp_to_map(start), clamp_to_map(end));
        let width = self.lv_aoe(caster, &BROODMOTHER_STICKY_SNARE_V.width, 0);
        if start == end || !start.within(end, rules::units(width)) {
            return None;
        }
        // Dota 7.42a build 6997: Sticky Snare can be placed on bare ground within cast range,
        // or anywhere touching a Spin Web with global range.
        let range = self.snare_touches_spin_web(caster, start, end).then_some(0);
        let (_, _, team) =
            self.validate_point_cast(caster, AbilityId::STICKY_SNARE, Target::Pos(start), range)?;
        Some((start, end, team))
    }

    /// Scepter — Spinner's Snare: charge-based tripwire line that arms after `formation_delay`
    /// and roots, reveals, and deals Magical DoT to enemy heroes crossing it.
    pub fn cast_sticky_snare(&mut self, cast: CastCx) -> CastResult {
        let (caster, target) = (cast.caster, cast.target);
        let (a, b, team) = self.snare_placement(caster, target)?;
        let cd = self.consume_ability_charge(caster, AbilityId::STICKY_SNARE)?;
        let max_snares = self
            .lv_int(caster, &BROODMOTHER_STICKY_SNARE_V.count, 0)
            .clamp(1, MAX_SNARES_PER_OWNER as i32) as usize;
        let arm_ticks = self
            .lv_ticks(caster, &BROODMOTHER_STICKY_SNARE_V.formation_delay, 0)
            .min(u32::from(u16::MAX)) as u16;
        let root_ticks = self.lv_ticks(caster, &BROODMOTHER_STICKY_SNARE_V.root_duration, 0);
        let dps = self.lv_int(caster, &BROODMOTHER_STICKY_SNARE_V.damage_per_second, 0);

        let existing = self
            .broodmother
            .snares
            .iter()
            .filter(|s| s.owner == caster)
            .count();
        if existing >= max_snares
            && let Some(oldest) = self
                .broodmother
                .snares
                .iter()
                .position(|s| s.owner == caster)
        {
            self.broodmother.snares.remove(oldest);
        }
        self.broodmother.snares.push(StickySnareWire {
            owner: caster,
            team,
            a,
            b,
            arm_ticks,
            root_ticks,
            dps,
            closing_at: None,
            caught: Vec::new(),
        });
        Some(cd)
    }

    /// R — Spawn Spiderlings: launches a tracking projectile that deals Magical damage,
    /// slows the target, and marks it so dying spawns controllable Spiderlings.
    pub fn cast_spawn_spiderlings(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let data = &BROODMOTHER_SPAWN_SPIDERLINGS_V;
        let speed = self.lv_int(caster, &data.projectile_speed, level).max(1);
        let payload = SpiderlingPayload {
            level: level.min(2) as u8,
            damage: self.lv_int(caster, &data.damage, level),
            reflected: self.is_reflecting_cast(),
            count: self.lv_int(caster, &data.count, level).clamp(1, 8) as u8,
            summon_ticks: self.lv_ticks(caster, &data.spiderling_duration, level),
            health_bonus: self.lv_int(caster, &data.hp_bonus, level),
            mark_ticks: self.lv_ticks(caster, &data.buff_duration, level),
            slow_ticks: self.lv_ticks(caster, &data.slow_duration, level),
            slow_pct: -self
                .laid_stat(EffectId::SPAWN_SPIDERLINGS_SLOW, caster, level)
                .delta
                .move_speed_pct(),
        };
        self.spawn_tracking_projectile(
            uc.from,
            uc.side,
            TrackingProjectile {
                owner: caster,
                target: uc.target,
                last_pos: uc.to,
                speed,
                disjointable: true,
                payload: TrackingPayload::Spiderlings(payload),
            },
        );
        WENT_OFF
    }

    pub fn on_spawn_spiderlings_impact(
        &mut self,
        missile: Entity,
        proj: TrackingProjectile,
        payload: SpiderlingPayload,
    ) {
        let (owner, victim) = (proj.owner, proj.target);
        self.emit_projectile_landed(missile, &proj, proj.last_pos);
        let source_team = self
            .team
            .get(missile)
            .copied()
            .or_else(|| self.team.get(owner).copied())
            .unwrap_or(Team::Neutral);
        if !self.alive(victim)
            || self.is_spell_blocked(victim, false)
            || self.resolve_projectile_spell_shield(
                missile,
                owner,
                victim,
                AbilityId::SPAWN_SPIDERLINGS,
                source_team,
                payload.reflected,
            )
        {
            return;
        }
        if self.entities.contains(owner) {
            self.record_spiderling_mark(owner, victim, payload);
        }
        self.lay_stat_mod(
            victim,
            ModifierKind::stat_mod(
                EffectId::SPAWN_SPIDERLINGS_SLOW,
                StatDelta {
                    move_speed_bp: percent_to_bp(-payload.slow_pct),
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            owner,
            AbilityId::SPAWN_SPIDERLINGS,
            payload.slow_ticks,
        );
        let mut hit = Hit::spell_damage(
            Some(owner),
            dotaoss_core::Credit::Ability(AbilityId::SPAWN_SPIDERLINGS),
            victim,
            payload.damage,
            DamageKind::Magical,
        );
        hit.reflected = payload.reflected;
        self.hits.push_back(hit);
    }

    fn record_spiderling_mark(
        &mut self,
        owner: Entity,
        victim: Entity,
        payload: SpiderlingPayload,
    ) {
        let debuff = brood_debuff(EffectId::SPAWN_SPIDERLINGS, StatDelta::ZERO);
        self.put_independent_modifier(
            victim,
            Modifier::from_delta(
                debuff,
                Some(owner),
                Some(Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS)),
                Some(payload.mark_ticks),
            ),
            MAX_SPIDERLING_MARKS_PER_VICTIM,
        );
        let actual_ticks = self
            .modifiers
            .get(victim)
            .and_then(|mods| {
                mods.iter()
                    .rev()
                    .find(|held| {
                        held.source == Some(owner)
                            && held.kind.effect_id() == EffectId::SPAWN_SPIDERLINGS
                    })?
                    .ticks_left
                    .get()
            })
            .unwrap_or(payload.mark_ticks);
        let existing = self
            .broodmother
            .spiderling_marks
            .iter()
            .filter(|mark| mark.victim == victim)
            .count();
        if existing >= MAX_SPIDERLING_MARKS_PER_VICTIM
            && let Some(oldest) = self
                .broodmother
                .spiderling_marks
                .iter()
                .position(|mark| mark.victim == victim)
        {
            self.broodmother.spiderling_marks.remove(oldest);
        }
        self.broodmother.spiderling_marks.push(SpiderlingMark {
            victim,
            owner,
            payload,
            expires_at: self.tick.saturating_add(actual_ticks),
        });
    }

    pub fn on_attack_landed_broodmother(&mut self, by: Entity, on: Entity) {
        if !self.alive(on) || !self.foes(by, on) || self.structure(on) || self.wears_illusion(by) {
            return;
        }
        if self.passive_active(by, AbilityId::INCAPACITATING_BITE) {
            self.apply_incapacitating_bite(by, on);
        }
        self.apply_spiderling_sting(by, on);
    }

    fn apply_incapacitating_bite(&mut self, by: Entity, on: Entity) {
        let bite_lvl = self.carried_level(by, AbilityId::INCAPACITATING_BITE);
        if bite_lvl == 0 {
            return;
        }
        let idx = usize::from(bite_lvl - 1);
        let dur = self.lv_ticks(by, &BROODMOTHER_INCAPACITATING_BITE_V.duration, idx);
        let damage = self.lv_int(by, &BROODMOTHER_INCAPACITATING_BITE_V.attack_damage, idx);
        let kind = brood_debuff(
            EffectId::INCAPACITATING_BITE,
            self.laid_stat(EffectId::INCAPACITATING_BITE, by, idx).delta,
        );
        self.put_stat_modifier(
            on,
            Modifier::from_delta(
                kind,
                Some(by),
                Some(Inflictor::Ability(AbilityId::INCAPACITATING_BITE)),
                Some(dur),
            )
            .with_cached_radius(Some(damage)),
        );
    }

    fn apply_spiderling_sting(&mut self, by: Entity, on: Entity) {
        let Some(&Spiderling { level, .. }) = self
            .broodmother
            .spiderlings
            .iter()
            .find(|spider| spider.unit == by)
        else {
            return;
        };
        let debuff = brood_debuff(
            EffectId::SPIDERLING_POISON_STING,
            Self::effect_stat(
                EffectId::SPIDERLING_POISON_STING,
                &Laying::unbonused(usize::from(level)),
            )
            .delta,
        );
        let duration = if self.is_hero(on) {
            dotaoss_core::ticks_of_ms(BROODMOTHER_POISON_STING_V.duration_hero.first().0)
        } else {
            dotaoss_core::ticks_of_ms(BROODMOTHER_POISON_STING_V.duration.first().0)
        };
        self.lay_stat_mod(on, debuff, by, AbilityId::SPAWN_SPIDERLINGS, duration);
    }

    #[inline(never)]
    pub fn on_unit_death_broodmother(&mut self, fallen: Entity, killer: Option<Entity>) {
        let Some(pos) = self.pos(fallen) else { return };
        if self.structure(fallen) || self.kind.get(fallen) == Some(&UnitKind::Ward) {
            return;
        }
        if !self.spawn_spiderlings_on_death(fallen, pos) {
            self.spawn_spiderite_on_death(fallen, pos);
        }
        self.broodmother
            .spiderling_marks
            .retain(|mark| mark.victim != fallen);
        if let Some(killer) = killer {
            self.trigger_spiders_milk(killer, fallen, pos);
        }
    }

    fn active_mark(&self, victim: Entity, owner: Entity, effect: EffectId) -> bool {
        self.modifiers.get(victim).is_some_and(|mods| {
            mods.active().any(|held| {
                held.source == Some(owner)
                    && held.kind.effect_id() == effect
                    && !dotaoss_sim::game::modifier_suppressed_by_immunity(
                        held,
                        dotaoss_sim::game::has_debuff_immunity(mods),
                    )
            })
        })
    }

    fn active_mark_count(&self, victim: Entity, owner: Entity, effect: EffectId) -> usize {
        self.modifiers.get(victim).map_or(0, |mods| {
            let immune = dotaoss_sim::game::has_debuff_immunity(mods);
            mods.active()
                .filter(|held| {
                    held.source == Some(owner)
                        && held.kind.effect_id() == effect
                        && !dotaoss_sim::game::modifier_suppressed_by_immunity(held, immune)
                })
                .count()
        })
    }

    fn spawn_spiderlings_on_death(&mut self, fallen: Entity, pos: Vec2) -> bool {
        let mut counts: Vec<(Entity, usize)> = Vec::new();
        let mut due: Vec<SpiderlingMark> = Vec::new();
        for &mark in &self.broodmother.spiderling_marks {
            if mark.victim != fallen || !self.entities.contains(mark.owner) {
                continue;
            }
            let cap = self.active_mark_count(fallen, mark.owner, EffectId::SPAWN_SPIDERLINGS);
            let used = match counts.iter_mut().find(|(owner, _)| *owner == mark.owner) {
                Some((_, count)) => count,
                None => {
                    counts.push((mark.owner, 0));
                    &mut counts.last_mut().expect("just pushed").1
                }
            };
            if *used < cap {
                *used += 1;
                due.push(mark);
            }
        }
        if due.is_empty() {
            return false;
        }
        for mark in due {
            self.hatch_spiderling_brood(mark.owner, mark.payload, pos);
        }
        true
    }

    fn hatch_spiderling_brood(&mut self, owner: Entity, payload: SpiderlingPayload, pos: Vec2) {
        let level = usize::from(payload.level);
        for index in 0..i32::from(payload.count) {
            let offset = (index - i32::from(payload.count) / 2) * 35;
            let at = clamp_to_map(Vec2 {
                x: pos.x + rules::units(offset),
                y: pos.y + rules::units(if index % 2 == 0 { 25 } else { -25 }),
            });
            let spider = self.spawn_timed_summon(
                owner,
                AbilityId::SPAWN_SPIDERLINGS,
                &SPIDERLING_UNITS[level],
                at,
                payload.summon_ticks,
                None,
                0,
            );
            self.broodmother.spiderlings.push(Spiderling {
                unit: spider,
                owner,
                level: payload.level,
            });
            if payload.health_bonus > 0 {
                self.stat_bonus.insert(
                    spider,
                    StatBonus {
                        max_hp: payload.health_bonus,
                        damage: 0,
                        ..Default::default()
                    },
                );
                self.ensure_stats(spider);
                self.fill_pools(spider);
            }
        }
    }

    /// In Dota 7.42a build 7029 (verified live via `broodmother_spiderling_kill_spawns_new_spiderling`,
    /// 4/4 pass on `vscript_oracle.py`), Valve merged Spiderites into Spiderlings: killing a unit
    /// marked by `broodmother_spawn_spiderite` spawns a full 325-HP `npc_dota_broodmother_spiderling`
    /// (with `hp_bonus` and `spiderite_duration`) rather than legacy `npc_dota_broodmother_spiderite`.
    fn spawn_spiderite_on_death(&mut self, fallen: Entity, pos: Vec2) {
        let Some(owner) = self.modifiers.get(fallen).and_then(|mods| {
            mods.active().filter_map(|held| held.source).find(|&owner| {
                self.entities.contains(owner)
                    && self.active_mark(fallen, owner, EffectId::SPAWN_SPIDERITE_DEBUFF)
            })
        }) else {
            return;
        };
        let level = usize::from(
            self.carried_level(owner, AbilityId::SPAWN_SPIDERLINGS)
                .saturating_sub(1),
        )
        .min(SPIDERLING_UNITS.len() - 1);
        let data = &BROODMOTHER_SPAWN_SPIDERLINGS_V;
        let summon_ticks =
            dotaoss_core::ticks_of_ms(BROODMOTHER_SPAWN_SPIDERITE_V.spiderite_duration.first().0)
                .max(1);
        let health_bonus = self.lv_int(owner, &data.hp_bonus, level);
        let spider = self.spawn_timed_summon(
            owner,
            AbilityId::SPAWN_SPIDERLINGS,
            &SPIDERLING_UNITS[level],
            clamp_to_map(pos),
            summon_ticks,
            None,
            0,
        );
        self.broodmother.spiderlings.push(Spiderling {
            unit: spider,
            owner,
            level: level as u8,
        });
        if health_bonus > 0 {
            self.stat_bonus.insert(
                spider,
                StatBonus {
                    max_hp: health_bonus,
                    damage: 0,
                    ..Default::default()
                },
            );
            self.ensure_stats(spider);
            self.fill_pools(spider);
        }
    }

    fn trigger_spiders_milk(&mut self, killer: Entity, fallen: Entity, pos: Vec2) {
        let holder = self.controlling_hero(killer).unwrap_or(killer);
        if !self.alive(holder)
            || !self.passive_active(holder, AbilityId::SPIDERS_MILK)
            || self.wears_illusion(holder)
            || self.wears_illusion(fallen)
            || !self.foes(holder, fallen)
            || self.carried_level(holder, AbilityId::SPIDERS_MILK) == 0
            || !self.controls_unit(holder, killer)
        {
            return;
        }
        let data = &BROODMOTHER_SPIDERS_MILK_V;
        let radius = self.lv_int(holder, &data.kill_heal_aoe, 0);
        let killer_near = killer == holder
            || self
                .pos(holder)
                .zip(self.pos(killer))
                .is_some_and(|(at, killer_pos)| {
                    at.within(
                        killer_pos,
                        self.ability_reach(holder, AbilityId::SPIDERS_MILK, radius),
                    )
                });
        if !killer_near {
            return;
        }
        let max_hp = self
            .stats
            .get(fallen)
            .map_or(dotaoss_proto::Fixed::ZERO, |s| s.max_hp);
        let pct_milli = self.lv(holder, &data.kill_heal_heroes, 0).0;
        let keep = if self.is_hero_or_creep_hero(fallen) {
            100
        } else {
            100 - self.lv_int(holder, &data.kill_creeps_penalty, 0)
        };
        let heal = dotaoss_core::Damage::fixed(max_hp)
            .ratio(i64::from(pct_milli) * i64::from(keep), 10_000_000);
        let (amount, fraction) = Modifier::split_damage_amount(heal);
        let duration = self.lv_ticks(holder, &data.kill_heal_duration, 0);
        let interval = self.lv_ticks(holder, &data.tick_rate, 0) as u16;
        if amount == 0 && fraction == 0 {
            return;
        }
        for unit in self.allies_in_radius(holder, pos, radius, true) {
            if self.controls_unit(holder, unit) {
                self.put_independent_modifier(
                    unit,
                    Modifier::from_delta(
                        ModifierKind::periodic(
                            EffectId::SPIDERS_MILK_HEAL,
                            period_of(interval),
                            amount,
                            DamageKind::Magical,
                            true,
                            false,
                            self.tick,
                            dotaoss_core::PeriodicStats::ZERO,
                            ModFlags::NONE,
                        ),
                        Some(holder),
                        Some(Inflictor::Ability(AbilityId::SPIDERS_MILK)),
                        Some(duration),
                    )
                    .with_damage_fraction(fraction),
                    16,
                );
            }
        }
    }

    /// Per-tick pass for Broodmother: charge restoration, Spin Web buff updates,
    /// Insatiable Hunger Shard ramp & spider aura, and Spinner's Snare tripwires.
    #[inline(never)]
    pub fn tick_broodmother(&mut self) {
        self.tick_spin_webs();
        self.expire_spiderling_marks();
        self.tick_insatiable_hunger();
        self.tick_sticky_snares();
    }

    fn expire_spiderling_marks(&mut self) {
        let tick = self.tick;
        let modifiers = &self.modifiers;
        let mut kept: Vec<(Entity, Entity, usize)> = Vec::new();
        let mut keep_flags = vec![false; self.broodmother.spiderling_marks.len()];
        for (idx, mark) in self.broodmother.spiderling_marks.iter().enumerate().rev() {
            if tick >= mark.expires_at {
                continue;
            }
            let active = modifiers.get(mark.victim).map_or(0, |mods| {
                mods.active()
                    .filter(|held| {
                        held.source == Some(mark.owner)
                            && held.kind.effect_id() == EffectId::SPAWN_SPIDERLINGS
                    })
                    .count()
            });
            let seen = match kept
                .iter_mut()
                .find(|(v, o, _)| *v == mark.victim && *o == mark.owner)
            {
                Some((_, _, count)) => count,
                None => {
                    kept.push((mark.victim, mark.owner, 0));
                    &mut kept.last_mut().expect("just pushed").2
                }
            };
            if *seen < active {
                *seen += 1;
                keep_flags[idx] = true;
            }
        }
        let mut flags = keep_flags.into_iter();
        self.broodmother
            .spiderling_marks
            .retain(|_| flags.next().unwrap_or(false));
    }

    fn tick_spin_webs(&mut self) {
        if self.broodmother.webs.is_empty() {
            return;
        }
        let mut webs = std::mem::take(&mut self.broodmother.webs);
        webs.retain(|web| {
            if web.destroyed && self.entities.contains(web.entity) {
                self.despawn(web.entity);
            }
            self.alive(web.entity)
        });
        let mut owners = Vec::new();
        for web in &webs {
            if !owners.contains(&web.owner) {
                owners.push(web.owner);
            }
        }
        for owner in owners {
            self.apply_web_buff_to_group(owner, &webs);
        }
        self.broodmother.webs = webs;
    }

    fn apply_web_buff_to_group(&mut self, owner: Entity, webs: &[SpinWebZone]) {
        if self.alive(owner) {
            self.apply_spin_web_if_inside(owner, owner, webs);
        }
        let units: Vec<_> = webs
            .iter()
            .filter(|web| web.owner == owner)
            .flat_map(|web| self.allies_in_radius(owner, web.center, web.radius, false))
            .filter(|&unit| {
                self.controls_unit(owner, unit)
                    && (self.wears_illusion(unit)
                        || self.timed_summons.0.iter().any(|summon| {
                            summon.owner == owner
                                && summon.entity == unit
                                && summon.ability == AbilityId::SPAWN_SPIDERLINGS
                        }))
            })
            .collect();
        for unit in units {
            self.apply_spin_web_if_inside(unit, owner, webs);
        }
    }

    fn apply_spin_web_if_inside(&mut self, unit: Entity, owner: Entity, webs: &[SpinWebZone]) {
        let Some(pos) = self.pos(unit) else {
            return;
        };
        if !webs
            .iter()
            .any(|w| w.owner == owner && pos.within(w.center, rules::units(w.radius)))
        {
            return;
        }
        let web_lvl = self.carried_level(owner, AbilityId::SPIN_WEB);
        if web_lvl == 0 {
            return;
        }
        let idx = usize::from(web_lvl - 1);
        let break_cap = self.lv_int(owner, &BROODMOTHER_SPIN_WEB_V.break_move_cap, idx) > 0;
        let mut flags = ModFlags::FREE_PATHING;
        if break_cap {
            flags = flags.and(ModFlags::UNBOUNDED_SPEED);
        }
        self.lay_stat_mod(
            unit,
            ModifierKind::stat_mod(
                EffectId::SPIN_WEB,
                self.laid_stat(EffectId::SPIN_WEB, owner, idx).delta,
                flags,
            ),
            owner,
            AbilityId::SPIN_WEB,
            dotaoss_data::measured::SPIN_WEB_LINGER.ticks() + 1,
        );
    }

    fn tick_insatiable_hunger(&mut self) {
        let mut hungers = std::mem::take(&mut self.broodmother.active_hungers);
        hungers.retain(|&clock| self.advance_hunger(clock));
        self.broodmother.active_hungers = hungers;
    }

    fn advance_hunger(&mut self, clock: HungerClock) -> bool {
        let caster = clock.caster;
        let level = usize::from(clock.level);
        if self.tick >= clock.ends_at {
            return false;
        }
        let Some(held) = self
            .modifiers
            .get(caster)
            .and_then(|mods| {
                mods.active().find(|held| {
                    held.kind.effect_id() == EffectId::INSATIABLE_HUNGER
                        && held.source == Some(caster)
                })
            })
            .copied()
        else {
            return false;
        };
        let ModifierKind::StatMod { .. } = held.kind else {
            return false;
        };
        let delta = self.modifiers.delta(&held);
        let data = &BROODMOTHER_INSATIABLE_HUNGER_V;
        let interval = self.lv_ticks(caster, &data.shard_damage_tick_interval, level);
        let step = self.lv_int(caster, &data.shard_damage_per_tick, level) as i16;
        let extra = *self.modifiers.extra(&held);
        let lifesteal = extra.cached_radius.unwrap_or(0);
        if interval > 0
            && self.tick > clock.started
            && beats(self.tick - clock.started, period_of(interval))
        {
            let next = hunger_kind(delta.damage_bp.saturating_add(percent_to_bp(step)));
            let mut carried = self.modifiers.input_from(held).with_delta(next.delta);
            carried.modifier.set_kind(next.kind);
            self.modifiers.put_raw(caster, carried);
            self.ensure_stats(caster);
        }
        self.share_hunger_with_spiders(caster, level, lifesteal);
        true
    }

    fn share_hunger_with_spiders(&mut self, caster: Entity, level: usize, lifesteal: i32) {
        let Some(pos) = self.pos(caster) else { return };
        let radius = self.lv_int(caster, &BROODMOTHER_INSATIABLE_HUNGER_V.aura_radius, level);
        let bat_cut_ms = self
            .lv(caster, &BROODMOTHER_INSATIABLE_HUNGER_V.bat_bonus, level)
            .0
            .max(0) as u32;
        let units: Vec<_> = self
            .broodmother
            .spiderlings
            .iter()
            .filter_map(|&Spiderling { unit, owner, .. }| {
                (owner == caster
                    && self.alive(unit)
                    && self.pos(unit).is_some_and(|at| {
                        at.within(
                            pos,
                            self.ability_reach(caster, AbilityId::INSATIABLE_HUNGER, radius),
                        )
                    }))
                .then_some(unit)
            })
            .collect();
        for unit in units {
            let linger = rules::AURA_LINGER_TICKS;
            self.put_stat_modifier(
                unit,
                hunger_modifier(caster, 0, lifesteal, bat_cut_ms, linger),
            );
        }
    }

    fn tick_sticky_snares(&mut self) {
        retain_state!(self.broodmother.snares, |snare| {
            if snare.closing_at.is_some_and(|tick| self.tick >= tick) {
                return false;
            }
            if snare.arm_ticks > 0 {
                snare.arm_ticks -= 1;
            } else {
                self.catch_snare_victims(snare);
            }
            true
        });
    }

    fn catch_snare_victims(&mut self, snare: &mut StickySnareWire) {
        let radius = i64::from(rules::units(SNARE_TRIGGER_RADIUS).raw).pow(2);
        let mut victims = Vec::new();
        for seat in &self.seats {
            self.for_each_seat_body(
                seat.slot,
                seat.unit,
                dotaoss_sim::game::BodyFilter {
                    bear: true,
                    ..dotaoss_sim::game::BodyFilter::HEROES
                },
                |unit| {
                    if !self.wears_illusion(unit)
                        && self.team.get(unit) != Some(&snare.team)
                        && !self.is_debuff_immune(unit)
                        && !self.is_spell_blocked(unit, false)
                        && !snare.caught.contains(&unit)
                        && self.pos(unit).is_some_and(|at| {
                            segment_distance_squared(at, snare.a, snare.b) <= radius
                        })
                    {
                        victims.push(unit);
                    }
                },
            );
        }
        for victim in victims {
            if snare.closing_at.is_none() {
                snare.closing_at = Some(self.tick + rules::TICKS_PER_SECOND * 2);
            }
            snare.caught.push(victim);
            self.apply_snare(snare, victim);
        }
    }

    fn apply_snare(&mut self, snare: &StickySnareWire, victim: Entity) {
        self.lay_stat_mod(
            victim,
            ModifierKind::periodic(
                EffectId::STICKY_SNARE_ROOT,
                Period::SECOND,
                snare.dps,
                DamageKind::Magical,
                false,
                true,
                self.tick,
                dotaoss_core::PeriodicStats::ZERO,
                ModFlags::NONE,
            ),
            snare.owner,
            AbilityId::STICKY_SNARE,
            snare.root_ticks,
        );
    }

    /// Cleans Broodmother runtime state on `ResetHero` / despawn.
    #[inline(never)]
    pub fn clear_broodmother_state(&mut self, entity: Entity, full: bool) {
        self.broodmother
            .active_hungers
            .retain(|clock| clock.caster != entity);
        let was_spider_owner = self
            .broodmother
            .spiderlings
            .iter()
            .any(|spider| spider.owner == entity);
        self.broodmother
            .spiderlings
            .retain(|spider| spider.unit != entity && (!full || spider.owner != entity));
        self.broodmother
            .webs
            .retain(|web| web.entity != entity && (!full || web.owner != entity));
        if full {
            let had_marks = self
                .broodmother
                .spiderling_marks
                .iter()
                .any(|mark| mark.owner == entity);
            self.broodmother
                .spiderling_marks
                .retain(|mark| mark.owner != entity && mark.victim != entity);
            self.broodmother
                .snares
                .retain(|snare| snare.owner != entity);
            if had_marks
                || was_spider_owner
                || self.has_ability_slot(entity, AbilityId::SPAWN_SPIDERLINGS)
            {
                self.clear_sourced_spider_marks(entity);
            }
        }
    }

    fn clear_sourced_spider_marks(&mut self, owner: Entity) {
        for unit in self.entities.iter().collect::<Vec<_>>() {
            self.remove_modifiers_where(unit, dotaoss_sim::game::RemovalReason::Teardown, |held| {
                held.source == Some(owner)
                    && matches!(
                        held.kind.effect_id(),
                        EffectId::SPAWN_SPIDERLINGS
                            | EffectId::SPAWN_SPIDERITE_DEBUFF
                            | EffectId::SPAWN_SPIDERLINGS_SLOW
                    )
            });
        }
    }
}
