use dotaoss_core::heroes::huskar::data::{
    HUSKAR_BERSERKERS_BLOOD_V as BERSERKERS_BLOOD_V, HUSKAR_BURNING_SPEAR_V as BURNING_SPEAR_V,
    HUSKAR_INNER_FIRE_V as INNER_FIRE_V, HUSKAR_LIFE_BREAK_V as LIFE_BREAK_V,
};
use dotaoss_core::{
    Dispel as CoreDispel, Lv, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, isqrt64,
    move_towards, per_tick, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::huskar::{
    LIFE_BREAK_BREAK_DISTANCE, LIFE_BREAK_IMPACT_DISTANCE, LIFE_BREAK_MAX_TICKS,
};
use dotaoss_sim::game::{
    BerserkersShardPending, BurningSpearStack, CastCx, CastResult, CooldownAdjust, Dispel,
    DispelPower, Hit, HitEffect, LifeBreakLeap, MAX_BERSERKERS_SHARDS, MAX_BURNING_SPEARS,
    MAX_LIFE_BREAK_LEAPS, Modifier, RemovalReason, WENT_OFF, World, plain, push_bounded,
    retain_state,
};

#[dotaoss_derive::kit(HuskarKit)]
impl World {
    /// Pays a Huskar Magical health cost (`HEALTH_COST | NON_LETHAL |
    /// NO_SPELL_AMPLIFICATION | NO_SPELL_LIFESTEAL | IGNORES_BARRIERS`), reduced by MR.
    fn pay_huskar_health_cost(&mut self, caster: Entity, ability: Ab, cost: i32) {
        if cost > 0 && !self.wtf && self.alive(caster) {
            self.resolve_single_hit_now(Hit::health_cost(
                Some(caster),
                dotaoss_core::Credit::Ability(ability),
                caster,
                cost,
                Dk::Magical,
            ));
        }
    }

    /// Pays `cost` via Blood Magic (non-lethal Magical self-damage, mitigated by Magic Resistance,
    /// cannot deny self) when `unit` holds `AbilityId::BLOOD_MAGIC`; returns `true` if Blood Magic
    /// handled the cost.
    pub fn pay_blood_magic_cost(&mut self, unit: Entity, cost: i32) -> bool {
        if !self.has_blood_magic(unit) {
            return false;
        }
        self.pay_huskar_health_cost(unit, Ab::BLOOD_MAGIC, cost);
        true
    }

    /// Q — Inner Fire: pays flat HP cost (non-lethal Magical self-damage, reduced by Magic Resist,
    /// not amplified by Spell Amp), deals AoE Magical damage (hits BKB'd enemies mitigated by MR),
    /// and silences & knocks back non-BKB enemies.
    pub fn cast_inner_fire(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let origin = self.alive(caster).then(|| self.pos(caster)).flatten()?;
        let hp_cost = self.lv_int(caster, &INNER_FIRE_V.health_cost, level);
        self.pay_huskar_health_cost(caster, Ab::INNER_FIRE, hp_cost);
        let radius = self.lv_int(caster, &INNER_FIRE_V.radius, level);
        let damage = self.lv_int(caster, &INNER_FIRE_V.damage, level);
        let disarm_ticks = self
            .lv_ticks(caster, &INNER_FIRE_V.disarm_duration, level)
            .max(1);
        let max_kb = self.lv_int(caster, &INNER_FIRE_V.knockback_distance, level);
        let min_kb = self.lv_int(caster, &INNER_FIRE_V.min_knockback_distance, level);
        let knockback_ticks = |value: &Lv| self.lv_ticks(caster, value, level).max(1);
        let max_kb_ticks = knockback_ticks(&INNER_FIRE_V.knockback_duration);
        let min_kb_ticks = knockback_ticks(&INNER_FIRE_V.min_knockback_duration);

        for victim in
            self.enemy_area_targets(caster, origin, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            self.magic_hit(caster, Ab::INNER_FIRE, victim, damage);
            if self.alive(victim) {
                self.silence_with_inner_fire(caster, victim, disarm_ticks);
                if !self.blocks_instant_effect(victim, false)
                    && let Some(vpos) = self.pos(victim)
                {
                    let dist = Fixed {
                        raw: isqrt64((vpos - origin).length_squared()) as i32,
                    }
                    .to_int();
                    let kb_dist = (max_kb - dist).max(min_kb);
                    let kb_ticks =
                        (max_kb_ticks * kb_dist as u32 / max_kb.max(1) as u32).max(min_kb_ticks);
                    self.push_linear_away(
                        caster,
                        victim,
                        Ab::INNER_FIRE,
                        origin,
                        dotaoss_core::rules::units(kb_dist),
                        kb_ticks,
                    );
                }
            }
        }
        WENT_OFF
    }

    fn silence_with_inner_fire(&mut self, caster: Entity, victim: Entity, disarm_ticks: u32) {
        self.lay_stat_mod(
            victim,
            Mk::Marker {
                effect: Ef::HUSKAR_INNER_FIRE_DISARM,
            },
            caster,
            Ab::INNER_FIRE,
            disarm_ticks,
        );
    }

    fn pay_burning_spear_hp(&mut self, caster: Entity, level: usize) {
        let pct = self.lv(caster, &BURNING_SPEAR_V.max_health_cost, level).0;
        let max_hp = self.stats.get(caster).map_or(0, |s| s.max_hp.to_int());
        let cost = (i64::from(max_hp) * i64::from(pct) / 100_000) as i32;
        self.pay_huskar_health_cost(caster, Ab::BURNING_SPEAR, cost);
    }

    /// W — Manual cast of Burning Spear: obeys attack cooldown and target attackability, then
    /// launches an orb-empowered attack at cast_range (450).
    pub fn cast_burning_spear(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        let Target::Unit(id) = target else {
            return None;
        };
        let on = self.of_wire(id).filter(|&u| self.alive(u))?;
        let ready = self
            .action
            .get(caster)
            .is_some_and(|a| a.attack_cooldown == 0);
        let cast_r = self.ability_cast_range(caster, Ab::BURNING_SPEAR, level as u8 + 1, false);
        let atk_r = self
            .stats
            .get(caster)
            .map_or(0, |s| s.attack_range.to_int());
        let reach = rules::units(cast_r.max(atk_r) + rules::CAST_RANGE_MOTION_BUFFER);
        let ok = ready
            && self.alive(caster)
            && !self.disarmed(caster)
            && self.foes(caster, on)
            && self.can_see_of(caster, on)
            && self.open_to_attack_from(caster, on)
            && self.struck_by_area_spells(on)
            && self.within_reach(caster, on, reach);
        if ok {
            let cycle = self.attack_cycle_beats(caster);
            if let Some(action) = self.action.get_mut(caster) {
                action.attack_cooldown = cycle;
            }
            self.pay_burning_spear_hp(caster, level);
            self.launch_orb_attack(caster, on, HitEffect::BurningSpear { level: level as u8 });
        }
        plain(ok)
    }

    /// Consumes autocast Burning Spear HP cost on a normal attack when enabled and legal.
    pub fn maybe_consume_burning_spear(&mut self, by: Entity, on: Entity) -> HitEffect {
        let lvl = self.carried_level(by, Ab::BURNING_SPEAR);
        let ok = lvl > 0
            && !self.wears_illusion(by)
            && !self.silenced(by)
            && self.foes(by, on)
            && self.ability_auto_cast(by, Ab::BURNING_SPEAR)
            && self.struck_by_area_spells(on);
        if !ok {
            return HitEffect::None;
        }
        let idx = usize::from(lvl - 1);
        self.pay_burning_spear_hp(by, idx);
        HitEffect::BurningSpear { level: lvl - 1 }
    }

    /// Applies an independent stacking Burning Spear burn when an orb attack lands.
    /// Includes dormant application during Debuff Immunity. Roshan is excluded from the max-HP bonus.
    pub fn on_attack_landed_huskar(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        let HitEffect::BurningSpear { level } = fx else {
            return;
        };
        if !self.alive(on) || self.is_spell_blocked(on, false) {
            return;
        }
        let lvl = usize::from(level);
        let flat_dps = self.lv_int(by, &BURNING_SPEAR_V.burn_damage, lvl);
        let max_hp_pct_milli = self.lv(by, &BURNING_SPEAR_V.burn_damage_max_pct, lvl).0;
        let dur = self
            .lv_ticks(by, &BURNING_SPEAR_V.duration, lvl)
            .clamp(1, u32::from(u16::MAX)) as u16;

        let next_tick_in = self
            .huskar
            .burning_spears
            .iter()
            .find(|s| s.source == by && s.target == on)
            .map_or(rules::TICKS_PER_SECOND as u16, |s| s.next_tick_in);

        push_bounded(
            &mut self.huskar.burning_spears,
            MAX_BURNING_SPEARS,
            BurningSpearStack {
                source: by,
                target: on,
                flat_dps,
                max_hp_pct_milli,
                remaining_ticks: dur,
                total_ticks: dur,
                next_tick_in,
            },
        );
        self.sync_burning_spear_indicator(on, Some(by));
    }

    fn sync_burning_spear_indicator(&mut self, target: Entity, latest_source: Option<Entity>) {
        let (count, max_rem, max_total, src) = self
            .huskar
            .burning_spears
            .iter()
            .filter(|s| s.target == target)
            .fold((0u16, 0u16, 0u16, latest_source), |(c, r, t, s), st| {
                (
                    c.saturating_add(1),
                    r.max(st.remaining_ticks),
                    t.max(st.total_ticks),
                    s.or(Some(st.source)),
                )
            });
        if count == 0 {
            self.remove_effect(target, RemovalReason::Expired, Ef::HUSKAR_BURNING_SPEAR);
            return;
        }
        let mut modifier = Modifier::from_delta(
            Mk::stacks_mod(
                Ef::HUSKAR_BURNING_SPEAR,
                CoreDispel::No,
                count,
                MAX_BURNING_SPEARS as u16,
                StatDelta::ZERO,
            ),
            src,
            Some(Inflictor::Ability(Ab::BURNING_SPEAR)),
            Some(u32::from(max_rem)),
        );
        modifier.modifier = modifier.modifier.with_ticks_total(u32::from(max_total));
        self.put_modifier(target, modifier);
    }

    /// E — Berserker's Blood active (Aghanim's Shard — Cauterize): pays 30% current HP
    /// (non-lethal), immediately applies a Basic Dispel (counting dispelled debuffs), and after
    /// `activation_delay` (3s) heals the consumed HP plus `3%` max HP per dispelled debuff.
    pub fn cast_berserkers_blood(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) || self.lv_int(caster, &BERSERKERS_BLOOD_V.activatable, level) <= 0 {
            return None;
        }
        let consumed_hp = self.pay_berserkers_blood_cost(caster, level);
        let dispelled_debuffs = self
            .dispel_count(caster, Dispel::Debuffs, DispelPower::Basic)
            .min(usize::from(u8::MAX)) as u8;
        let delay = self
            .lv_ticks(caster, &BERSERKERS_BLOOD_V.activation_delay, level)
            .clamp(1, u32::from(u16::MAX));
        let heal_pct = self
            .lv_int(
                caster,
                &BERSERKERS_BLOOD_V.activation_heal_pct_per_debuff,
                level,
            )
            .clamp(0, 100) as u8;
        let cd_ticks = self.cooldown_after_rate(
            caster,
            self.lv_ticks(caster, &BERSERKERS_BLOOD_V.activation_cooldown, level),
        );
        self.lay_mod(
            caster,
            Mk::Marker {
                effect: Ef::HUSKAR_BERSERKERS_BLOOD_SHARD,
            },
            caster,
            Ab::BERSERKERS_BLOOD,
            delay,
        );
        self.huskar.shard_cleanses.retain(|p| p.unit != caster);
        push_bounded(
            &mut self.huskar.shard_cleanses,
            MAX_BERSERKERS_SHARDS,
            BerserkersShardPending {
                unit: caster,
                remaining_ticks: delay as u16,
                consumed_hp,
                dispelled_debuffs,
                heal_pct_per_debuff: heal_pct,
            },
        );
        self.ensure_stats(caster);
        Some(CooldownAdjust::Set(cd_ticks))
    }

    fn pay_berserkers_blood_cost(&mut self, caster: Entity, level: usize) -> Fixed {
        let cost_pct = self.lv_int(caster, &BERSERKERS_BLOOD_V.activation_healthcost_pct, level);
        if cost_pct <= 0 || self.wtf {
            return Fixed::ZERO;
        }
        let Some(before) = self.health.get(caster).map(|hp| hp.hp) else {
            return Fixed::ZERO;
        };
        let raw_cost = (i64::from(before.to_int()) * i64::from(cost_pct) / 100) as i32;
        if raw_cost <= 0 {
            return Fixed::ZERO;
        }
        let mitigated = self.stats.get(caster).map_or(raw_cost, |s| {
            dotaoss_core::Damage::whole(raw_cost)
                .resisted(s.magic_resist)
                .floor()
        });
        let consumed = Fixed::from_int(dotaoss_core::bite(before, mitigated, true));
        self.pay_huskar_health_cost(caster, Ab::BERSERKERS_BLOOD, raw_cost);
        consumed
    }

    /// R — Life Break: applies a Basic Dispel to caster, grants Debuff Immunity + free pathing,
    /// and leaps toward the enemy target at `charge_speed` (1200 u/s).
    pub fn cast_life_break(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let uc = self.unit_aimed(cast)?;
        let speed = self
            .lv_int(caster, &LIFE_BREAK_V.charge_speed, level)
            .max(1);
        let dmg_milli = self.lv(caster, &LIFE_BREAK_V.health_damage, level).0;
        let cost_milli = self.lv(caster, &LIFE_BREAK_V.health_cost_percent, level).0;
        let slow_ticks = self
            .lv_ticks(caster, &LIFE_BREAK_V.ability_duration, level)
            .clamp(1, u32::from(u16::MAX)) as u16;
        // Basic dispel on self at cast start.
        self.dispel(caster, Dispel::Debuffs, DispelPower::Basic);
        self.lay_stat_mod(
            caster,
            Mk::stat_mod(
                Ef::HUSKAR_LIFE_BREAK_CHARGE,
                self.laid_stat(Ef::HUSKAR_LIFE_BREAK_CHARGE, caster, level)
                    .delta,
                ModFlags::FREE_PATHING,
            ),
            caster,
            Ab::LIFE_BREAK,
            u32::from(LIFE_BREAK_MAX_TICKS),
        );
        self.huskar.leaps.retain(|l| l.caster != caster);
        if self.huskar.leaps.len() >= MAX_LIFE_BREAK_LEAPS {
            let dropped = self.huskar.leaps.remove(0);
            self.end_life_break_charge(dropped.caster);
        }
        let reflected = self.is_reflecting_cast();
        self.huskar.leaps.push(LifeBreakLeap {
            caster,
            target: uc.target,
            level: level as u8,
            speed_per_tick: per_tick(rules::units(speed)),
            remaining_ticks: LIFE_BREAK_MAX_TICKS,
            reflected,
            dmg_milli,
            cost_milli,
            slow_ticks,
        });
        self.forget_walk(caster);
        WENT_OFF
    }

    /// Per-tick Huskar update: ticks Burning Spear stacks, Shard delayed cleanses, and Life Break
    /// leaps.
    #[inline(never)]
    pub fn tick_huskar(&mut self) {
        self.tick_burning_spears();
        self.tick_berserkers_shard();
        self.tick_life_break_leaps();
    }

    fn burning_spear_stack_damage(&self, st: &BurningSpearStack) -> dotaoss_core::Damage {
        let flat = dotaoss_core::Damage::whole(st.flat_dps.max(0));
        let pct = if self.kind.get(st.target) == Some(&UnitKind::Roshan) {
            dotaoss_core::Damage::ZERO
        } else {
            let target_max_hp = self.stats.get(st.target).map_or(Fixed::ZERO, |s| s.max_hp);
            dotaoss_core::Damage::fixed(target_max_hp)
                .ratio(i64::from(st.max_hp_pct_milli.max(0)), 100_000)
        };
        flat.saturating_add(pct)
    }

    fn tick_burning_spears(&mut self) {
        if self.huskar.burning_spears.is_empty() {
            return;
        }
        let stacks = std::mem::take(&mut self.huskar.burning_spears);
        let mut kept = Vec::with_capacity(stacks.len());
        let mut touched_targets: Vec<Entity> = Vec::new();
        let mut pending_hits: Vec<(Entity, Entity, dotaoss_core::Damage)> = Vec::new();
        for mut st in stacks {
            if !self.alive(st.target) {
                continue;
            }
            if st.next_tick_in <= 1 {
                if !self.is_spell_blocked(st.target, false) {
                    let tick_damage = self.burning_spear_stack_damage(&st);
                    if let Some((_, _, total)) = pending_hits
                        .iter_mut()
                        .find(|(src, tgt, _)| *src == st.source && *tgt == st.target)
                    {
                        *total = total.saturating_add(tick_damage);
                    } else if tick_damage > dotaoss_core::Damage::ZERO {
                        pending_hits.push((st.source, st.target, tick_damage));
                    }
                }
                st.next_tick_in = rules::TICKS_PER_SECOND as u16;
            } else {
                st.next_tick_in -= 1;
            }
            st.remaining_ticks = st.remaining_ticks.saturating_sub(1);
            if st.remaining_ticks > 0 {
                kept.push(st);
            } else if !touched_targets.contains(&st.target) {
                touched_targets.push(st.target);
            }
        }
        self.huskar.burning_spears = kept;
        for (source, target, tick_damage) in pending_hits {
            self.hits.push_back(Hit::spell_damage(
                Some(source),
                dotaoss_core::Credit::Ability(Ab::BURNING_SPEAR),
                target,
                tick_damage,
                Dk::Magical,
            ));
        }
        for target in touched_targets {
            if self.entities.contains(target) {
                self.sync_burning_spear_indicator(target, None);
            }
        }
    }

    fn tick_berserkers_shard(&mut self) {
        retain_state!(self.huskar.shard_cleanses, |item| {
            if !self.alive(item.unit) {
                return false;
            }
            if item.remaining_ticks > 1 {
                item.remaining_ticks -= 1;
                return true;
            }
            // Cauterize delayed heal: always restores consumed HP + 3% max HP per dispelled debuff.
            let max_hp = self.stats.get(item.unit).map_or(Fixed::ZERO, |s| s.max_hp);
            let bonus_pct =
                (i64::from(item.dispelled_debuffs) * i64::from(item.heal_pct_per_debuff)).min(100);
            let bonus_heal = Fixed {
                raw: (i64::from(max_hp.raw) * bonus_pct / 100) as i32,
            };
            let heal_amt = item.consumed_hp + bonus_heal;
            if heal_amt > Fixed::ZERO {
                self.heal_from_ability(item.unit, item.unit, Ab::BERSERKERS_BLOOD, heal_amt);
            }
            self.ensure_stats(item.unit);
            false
        });
    }

    fn tick_life_break_leaps(&mut self) {
        if self.huskar.leaps.is_empty() {
            return;
        }
        let leaps = std::mem::take(&mut self.huskar.leaps);
        let mut kept = Vec::with_capacity(leaps.len());
        let break_r = rules::units(LIFE_BREAK_BREAK_DISTANCE);
        let impact_r = rules::units(LIFE_BREAK_IMPACT_DISTANCE);
        for mut leap in leaps {
            if leap.remaining_ticks == 0
                || !self.alive(leap.caster)
                || self.life_break_interrupted(leap.caster)
            {
                self.end_life_break_charge(leap.caster);
                continue;
            }
            let (Some(cpos), Some(tpos)) = (self.pos(leap.caster), self.pos(leap.target)) else {
                self.end_life_break_charge(leap.caster);
                continue;
            };
            if !self.alive(leap.target)
                || !cpos.within(tpos, break_r)
                || self
                    .stats
                    .get(leap.target)
                    .is_some_and(|s| s.out_of_world || s.invulnerable)
            {
                self.end_life_break_charge(leap.caster);
                continue;
            }
            let next = clamp_to_map(move_towards(cpos, tpos, leap.speed_per_tick));
            if let Some(t) = self.transform.get_mut(leap.caster) {
                t.step_to(next);
            }
            self.note_forced_step(leap.caster);
            self.forget_walk(leap.caster);
            if next.within(tpos, impact_r) {
                self.end_life_break_charge(leap.caster);
                self.land_life_break(leap);
                continue;
            }
            leap.remaining_ticks -= 1;
            if leap.remaining_ticks > 0 {
                kept.push(leap);
            } else {
                self.end_life_break_charge(leap.caster);
            }
        }
        // Leaps begun while these resolved (a Lotus Orb's reflection) go on after them, each
        // caster leaping once; one dropped by the bound ends its charge as any other does.
        let begun = std::mem::take(&mut self.huskar.leaps);
        kept.retain(|held| begun.iter().all(|leap| leap.caster != held.caster));
        kept.extend(begun);
        let excess = kept.len().saturating_sub(MAX_LIFE_BREAK_LEAPS);
        for dropped in kept.drain(..excess) {
            self.end_life_break_charge(dropped.caster);
        }
        self.huskar.leaps = kept;
    }

    /// A disable that reaches past the leap's debuff immunity stops the motion, as any Dota
    /// motion controller is stopped: a stun, a hex, a cyclone or leaving the world.
    fn life_break_interrupted(&self, caster: Entity) -> bool {
        self.held(caster)
            || self.hexed(caster)
            || self.is_cycloned(caster)
            || self.is_out_of_world(caster)
    }

    fn end_life_break_charge(&mut self, caster: Entity) {
        if self.entities.contains(caster) {
            self.remove_stat_effect(
                caster,
                RemovalReason::Consumed,
                Ef::HUSKAR_LIFE_BREAK_CHARGE,
            );
            if self.alive(caster)
                && !self.is_cycloned(caster)
                && !self.is_out_of_world(caster)
                && let Some(pos) = self.pos(caster)
            {
                self.land_forced_move(caster, pos);
            }
        }
    }

    fn land_life_break(&mut self, leap: LifeBreakLeap) {
        if !self.alive(leap.target)
            || self.is_out_of_world(leap.target)
            || self.stats.get(leap.target).is_some_and(|s| s.invulnerable)
        {
            return;
        }
        let source_team = self
            .team
            .get(leap.caster)
            .copied()
            .unwrap_or(dotaoss_proto::Team::Neutral);
        if self.check_ability_spell_shield(
            leap.caster,
            leap.target,
            Ab::LIFE_BREAK,
            leap.level.saturating_add(1),
            source_team,
            leap.reflected,
        ) {
            return;
        }
        self.on_unit_spell_impact(leap.caster, leap.target, Ab::LIFE_BREAK);
        let lvl = usize::from(leap.level);

        self.deal_life_break_damage(&leap);

        if self.alive(leap.target) {
            self.lay_mod(
                leap.target,
                self.laid_mod(Ef::HUSKAR_LIFE_BREAK_SLOW, leap.caster, lvl),
                leap.caster,
                Ab::LIFE_BREAK,
                u32::from(leap.slow_ticks).max(1),
            );
            // The Scepter that taunts is the one he holds as he lands.
            let taunt_ticks = self.lv_ticks(leap.caster, &LIFE_BREAK_V.taunt_duration, lvl);
            if taunt_ticks > 0 {
                self.lay_mod(
                    leap.target,
                    Mk::Taunted {
                        effect: Ef::HUSKAR_LIFE_BREAK_TAUNT,
                    },
                    leap.caster,
                    Ab::LIFE_BREAK,
                    taunt_ticks,
                );
            }
            self.ensure_stats(leap.target);
        }
        if !leap.reflected
            && self.alive(leap.caster)
            && self.may_attack_on_order(leap.caster, leap.target)
            && let Some(last_seen) = self.pos(leap.target)
        {
            self.set_order(
                leap.caster,
                dotaoss_sim::game::UnitOrder::Attack {
                    target: leap.target,
                    last_seen,
                },
            );
            self.set_target(leap.caster, leap.target);
        }
    }

    fn deal_life_break_damage(&mut self, leap: &LifeBreakLeap) {
        if self.kind.get(leap.target) != Some(&dotaoss_proto::UnitKind::Roshan) {
            let target_hp = self.health.get(leap.target).map_or(0, |h| h.hp.to_int());
            let target_dmg =
                (i64::from(target_hp) * i64::from(leap.dmg_milli) / 1000).max(0) as i32;
            if target_dmg > 0 {
                let mut hit = Hit::spell_damage(
                    Some(leap.caster),
                    dotaoss_core::Credit::Ability(Ab::LIFE_BREAK),
                    leap.target,
                    target_dmg,
                    Dk::Magical,
                );
                hit = hit.with_pierces_immunity(true);
                self.resolve_single_hit_now(hit);
            }
        }

        let caster_hp = self.health.get(leap.caster).map_or(0, |h| h.hp.to_int());
        let self_dmg = (i64::from(caster_hp) * i64::from(leap.cost_milli) / 1000).max(0) as i32;
        self.pay_huskar_health_cost(leap.caster, Ab::LIFE_BREAK, self_dmg);
    }

    /// Cleans up Huskar runtime state on death, reincarnation, ResetHero, or despawn.
    #[inline(never)]
    pub fn teardown_huskar(&mut self, entity: Entity, full: bool) {
        self.huskar.shard_cleanses.retain(|p| p.unit != entity);
        let mut ended_casters = Vec::new();
        self.huskar.leaps.retain(|l| {
            let drop = l.caster == entity || l.target == entity;
            if drop && l.caster != entity {
                ended_casters.push(l.caster);
            }
            !drop
        });
        for caster in ended_casters {
            if self.entities.contains(caster) {
                self.remove_effect(
                    caster,
                    RemovalReason::Teardown,
                    Ef::HUSKAR_LIFE_BREAK_CHARGE,
                );
            }
        }
        let mut affected: Vec<Entity> = Vec::new();
        self.huskar.burning_spears.retain(|st| {
            let drop = st.target == entity || (full && st.source == entity);
            if drop && st.target != entity && !affected.contains(&st.target) {
                affected.push(st.target);
            }
            !drop
        });
        for target in affected {
            if self.entities.contains(target) {
                self.sync_burning_spear_indicator(target, None);
            }
        }
    }
}
