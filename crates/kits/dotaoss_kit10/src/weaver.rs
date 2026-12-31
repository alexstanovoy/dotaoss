use dotaoss_core::heroes::weaver::SWARM_BEETLE_UNIT;
use dotaoss_core::heroes::weaver::data::{
    WEAVER_GEMINATE_ATTACK_V, WEAVER_SHUKUCHI_V, WEAVER_THE_SWARM_V, WEAVER_THREADS_OF_FATE_V,
};
use dotaoss_core::heroes::weaver::data::{WEAVER_THE_SWARM, WEAVER_TIME_LAPSE_ALLY};
use dotaoss_core::{
    ItemPotency, Laying, Lv, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map, move_towards,
    per_tick, point_ahead, point_along, rules,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, FlightEnd, Inflictor,
    RelocationCause, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::{beats, period_of_ms};
use dotaoss_sim::game::systems::weaver::{
    FateThread, GeminateStrike, HeroTimeHistory, MAX_GEMINATE_QUEUE, MAX_SHUKUCHI_CASTS,
    MAX_SHUKUCHI_HITS, MAX_SWARM_BEETLES, MAX_WEAVER_THREADS, ShukuchiCast, SwarmBeetle,
    TIME_LAPSE_HISTORY_TICKS, TimeLapseSample,
};
use dotaoss_sim::game::{
    CastCx, CastResult, CooldownAdjust, Dispel, DispelPower, HitEffect, InstantAttackSpec, Landed,
    Modifier, RemovalReason, WENT_OFF, World, retain_state,
};
use std::collections::VecDeque;

#[dotaoss_derive::kit(WeaverKit)]
impl World {
    /// Launches twelve beetles in a spread across the cast direction.
    pub fn cast_the_swarm(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        let idx = level.min(3);
        let data = &WEAVER_THE_SWARM;
        let range = data.cast_range[0];
        let (from, to, team) = self.point_aimed(cast)?;
        let facing = self
            .transform
            .get(caster)
            .map_or(Default::default(), |t| t.facing);
        let (x, y, facing) =
            dotaoss_sim::game::systems::ground_wave::unit_dir_milli(from, to, facing);
        let dest = if from == to {
            point_ahead(from, facing, rules::units(range))
        } else {
            point_along(from, to, rules::units(range))
        };
        let count = self
            .lv_int(caster, &WEAVER_THE_SWARM_V.count, idx)
            .clamp(1, 24);
        let radius = self.lv_int(caster, &WEAVER_THE_SWARM_V.spawn_radius, idx);
        let speed = self.lv_int(caster, &WEAVER_THE_SWARM_V.speed, idx).max(1);
        let beetle = self.swarm_beetle(caster, idx);
        for index in 0..count {
            let lateral = (index * 2 + 1 - count) * radius / count;
            let offset = Vec2 {
                x: Fixed::from_ratio(-y * lateral, 1000),
                y: Fixed::from_ratio(x * lateral, 1000),
            };
            if self.weaver.beetles.len() >= MAX_SWARM_BEETLES {
                let evicted = self.weaver.beetles.remove(0);
                self.cleanup_swarm_beetle(evicted);
            }
            let pos = clamp_to_map(from + offset);
            let body = Some(self.launch_linear_flight(
                caster,
                Ab::THE_SWARM,
                pos,
                facing,
                team,
                Fixed::from_int(speed),
            ));
            self.weaver.beetles.push(SwarmBeetle {
                body,
                pos,
                dest: clamp_to_map(dest + offset),
                ..beetle
            });
        }
        WENT_OFF
    }

    fn swarm_beetle(&self, caster: Entity, idx: usize) -> SwarmBeetle {
        let data = &WEAVER_THE_SWARM;
        let speed = self.lv_int(caster, &WEAVER_THE_SWARM_V.speed, idx).max(1);
        SwarmBeetle {
            caster,
            body: None,
            pos: Vec2::ZERO,
            dest: Vec2::ZERO,
            speed_per_tick: per_tick(rules::units(speed)),
            radius: self.lv_int(caster, &WEAVER_THE_SWARM_V.radius, idx),
            host: None,
            summon: None,
            ticks_left: ((data.cast_range[0] / speed + 2) as u32 * rules::TICKS_PER_SECOND) as u16,
            latched_at: 0,
            attack_period: period_of_ms(
                self.lv(caster, &WEAVER_THE_SWARM_V.attack_rate, idx).secs(),
            ),
            bites: 0,
            damage: self.lv_int(caster, &WEAVER_THE_SWARM_V.damage, idx),
            armor_tenths: -self
                .laid_stat(Ef::WEAVER_SWARM_DEBUFF, caster, idx)
                .delta
                .armor_tenths,
            destroy_attacks: self.lv_int(caster, &WEAVER_THE_SWARM_V.destroy_attacks, idx) as u16,
            duration_ticks: self.lv_ticks(caster, &WEAVER_THE_SWARM_V.duration, idx) as u16,
        }
    }

    pub fn cast_shukuchi(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        self.break_shukuchi(caster);
        let idx = level.min(3);
        let duration = self.lv_ticks(caster, &WEAVER_SHUKUCHI_V.duration, idx);
        let fade = self.lv_ticks(caster, &WEAVER_SHUKUCHI_V.fade_time, idx) as u8;
        if self.weaver.shukuchi.len() >= MAX_SHUKUCHI_CASTS {
            let old = self.weaver.shukuchi.remove(0);
            self.exit_shukuchi(&old, false);
        }
        let gain = self.laid_stat(Ef::WEAVER_SHUKUCHI, caster, idx).delta;
        let least = self.lv_int(caster, &WEAVER_SHUKUCHI_V.min_movespeed_override, idx);
        self.apply_shukuchi(caster, (gain, least), duration, fade == 0);
        self.weaver.shukuchi.push(ShukuchiCast {
            caster,
            level: idx as u8,
            fade_left: fade,
            hit: Vec::new(),
        });
        WENT_OFF
    }

    /// Lays the speed `caster` gains and the least speed it has, both as they were at the cast.
    fn apply_shukuchi(
        &mut self,
        caster: Entity,
        (gain, least): (StatDelta, i32),
        duration: u32,
        invisible: bool,
    ) {
        let mut flags = ModFlags::PHASED.and(ModFlags::UNSLOWABLE);
        if invisible {
            flags = flags.and(ModFlags::INVISIBLE);
        }
        self.put_stat_modifier(
            caster,
            Modifier::from_delta(
                Mk::stat_mod(Ef::WEAVER_SHUKUCHI, gain, flags),
                Some(caster),
                Some(Inflictor::Ability(Ab::SHUKUCHI)),
                Some(duration),
            )
            .with_cached_radius(Some(least)),
        );
    }

    /// R — Time Lapse: snaps caster back 5 seconds in position, HP, and mana, applying
    /// a Strong Dispel and disjointing incoming projectiles.
    pub fn cast_time_lapse(&mut self, cast: CastCx) -> CastResult {
        let (caster, level) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let cd = self.ability_cooldown(caster, Ab::TIME_LAPSE, (level + 1) as u8);
        self.sync_time_lapse_cooldowns(caster, cd);
        Some(CooldownAdjust::Set(cd))
    }

    /// Scepter R — Time Lapse Ally: casts Time Lapse on a friendly hero within 500 range.
    pub fn cast_time_lapse_ally(&mut self, cast: CastCx) -> CastResult {
        let (caster, level, target) = (cast.caster, cast.level, cast.target);
        if !self.has_scepter(caster) {
            return None;
        }
        let tl_level = self.carried_level(caster, Ab::TIME_LAPSE);
        if tl_level == 0 {
            return None;
        }
        let range = WEAVER_TIME_LAPSE_ALLY
            .cast_range
            .first()
            .copied()
            .unwrap_or(500);
        let aimed =
            self.validate_unit_cast(caster, Ab::TIME_LAPSE_ALLY, target, Some(range), false)?;
        if self.team.get(caster) != self.team.get(aimed.target) {
            return None;
        }
        let effective_lvl = tl_level.max((level + 1) as u8);
        let cd = self.ability_cooldown(caster, Ab::TIME_LAPSE, effective_lvl);
        self.sync_time_lapse_cooldowns(caster, cd);
        Some(CooldownAdjust::Set(cd))
    }

    pub fn apply_time_lapse_to(&mut self, unit: Entity) {
        self.dispel(unit, Dispel::Debuffs, DispelPower::Strong);
        self.disjoint(unit);
        self.clear_displaced_orders(unit);
        self.ensure_stats(unit);
        let sample = self
            .weaver
            .history
            .iter()
            .find(|history| history.hero == unit)
            .and_then(|history| history.samples.front().copied());
        let Some(sample) = sample else {
            return;
        };
        let at = self.settle_landing_for(unit, sample.pos).at;
        self.place_unit(unit, at, RelocationCause::Teleport);
        let Some(stats) = self.stats.get(unit) else {
            return;
        };
        if let Some(health) = self.health.get_mut(unit) {
            health.hp = sample.hp.clamp(Fixed::ONE, stats.max_hp.max(Fixed::ONE));
        }
        if let Some(mana) = self.mana.get_mut(unit) {
            mana.mana = sample
                .mana
                .clamp(Fixed::ZERO, stats.max_mana.max(Fixed::ZERO));
        }
    }

    fn sync_time_lapse_cooldowns(&mut self, caster: Entity, cd: u32) {
        if let Some(book) = self.abilities.get_mut(caster) {
            for slot in &mut book.slots {
                if matches!(slot.id, Ab::TIME_LAPSE | Ab::TIME_LAPSE_ALLY) {
                    slot.cooldown = cd;
                }
            }
        }
    }

    pub fn on_ability_cast_weaver(&mut self, caster: Entity, ability: Ab) {
        if ability != Ab::SHUKUCHI {
            self.break_shukuchi(caster);
        }
    }

    fn break_shukuchi(&mut self, caster: Entity) {
        if let Some(at) = self.weaver.shukuchi.iter().position(|s| s.caster == caster) {
            let cast = self.weaver.shukuchi.remove(at);
            self.exit_shukuchi(&cast, true);
        }
    }

    fn exit_shukuchi(&mut self, cast: &ShukuchiCast, strike_marks: bool) {
        let caster = cast.caster;
        self.remove_effect(caster, RemovalReason::Replaced, Ef::WEAVER_SHUKUCHI);
        if strike_marks && self.alive(caster) {
            self.strike_shukuchi_marks(caster, usize::from(cast.level));
        }
        if self.entities.contains(caster) {
            self.ensure_stats(caster);
        }
    }

    fn strike_shukuchi_marks(&mut self, caster: Entity, idx: usize) {
        let data = &WEAVER_SHUKUCHI_V;
        let radius = self.lv_int(caster, &data.shukuchi_attack_mark_radius, idx);
        let Some(at) = self.pos(caster).filter(|_| radius > 0) else {
            return;
        };
        let delay = self.lv_ticks(caster, &data.shukuchi_attack_delay, idx);
        let level = self.carried_level(caster, Ab::GEMINATE_ATTACK);
        for target in
            self.enemy_area_targets(caster, at, dotaoss_sim::game::Radius::aoe(radius), true)
        {
            let immune = self.is_debuff_immune(target);
            let consumed = self.remove_modifiers_where(target, RemovalReason::Consumed, |held| {
                held.ticks_left != Some(0)
                    && held.source == Some(caster)
                    && held.kind.effect_id() == Ef::SHUKUCHI_GEMINATE_MARK
                    && !dotaoss_sim::game::modifier_suppressed_by_immunity(held, immune)
            });
            if consumed > 0 {
                self.queue_geminate_strike(caster, target, delay, level);
            }
        }
    }

    pub fn cast_geminate_attack(&mut self, cast: CastCx) -> CastResult {
        let caster = cast.caster;
        let aimed = self.unit_aimed(cast)?;
        let on = aimed.target;
        if self.disarmed(caster)
            || self.attack_immune(on)
            || !self.open_to_attack_from(caster, on)
            || !self.trigger_geminate(caster, on)
        {
            return None;
        }
        self.launch_orb_attack(caster, on, HitEffect::None);
        WENT_OFF
    }

    pub fn on_attack_launched_weaver(&mut self, caster: Entity, target: Entity) {
        self.break_shukuchi(caster);
        if self.ability_auto_cast(caster, Ab::GEMINATE_ATTACK) {
            self.trigger_geminate(caster, target);
        }
    }

    fn trigger_geminate(&mut self, caster: Entity, target: Entity) -> bool {
        if self
            .team
            .get(target)
            .is_none_or(|team| self.team.get(caster) == Some(team))
            || !self.passive_active(caster, Ab::GEMINATE_ATTACK)
            || self.wears_illusion(caster)
        {
            return false;
        }
        let Some(level) = self.abilities.get(caster).and_then(|book| {
            book.slots
                .iter()
                .find(|slot| slot.id == Ab::GEMINATE_ATTACK && slot.cooldown == 0 && slot.level > 0)
                .map(|slot| slot.level)
        }) else {
            return false;
        };
        let cooldown = self
            .ability_cooldown(caster, Ab::GEMINATE_ATTACK, level)
            .max(1);
        if let Some(book) = self.abilities.get_mut(caster)
            && let Some(slot) = book
                .slots
                .iter_mut()
                .find(|slot| slot.id == Ab::GEMINATE_ATTACK)
        {
            slot.cooldown = cooldown;
        }
        let idx = usize::from(level - 1);
        let data = &WEAVER_GEMINATE_ATTACK_V;
        let delay = self.lv_ticks(caster, &data.delay, idx);
        let extra = self.lv_int(caster, &data.extra_attack, idx).clamp(1, 4) as u32;
        for number in 1..=extra {
            self.queue_geminate_strike(caster, target, delay * number, level);
        }
        // The script's `shard_beetle_search_range` finds no hosts of beetles to strike as well
        // (Dota 7.42a, build 7029).
        true
    }

    fn queue_geminate_strike(&mut self, caster: Entity, target: Entity, delay: u32, level: u8) {
        let data = &WEAVER_GEMINATE_ATTACK_V;
        let idx = usize::from(level.saturating_sub(1));
        let bonus_damage = if level > 0 {
            self.lv_int(caster, &data.bonus_damage, idx)
        } else {
            0
        };
        let bonus_potency_bp = (self.lv_int(caster, &data.bonus_potency, idx) * 100) as u16;
        if self.weaver.geminate_queue.len() >= MAX_GEMINATE_QUEUE {
            self.weaver.geminate_queue.remove(0);
        }
        self.weaver.geminate_queue.push(GeminateStrike {
            caster,
            target,
            fire_tick: self.tick.saturating_add(delay.max(1)),
            bonus_damage,
            bonus_potency_bp,
        });
    }

    /// Per-tick Weaver runtime system.
    #[inline(never)]
    pub fn tick_weaver(&mut self) {
        self.tick_time_lapse_history();
        self.tick_swarm_beetles();
        self.tick_shukuchi();
        self.tick_geminate_queue();
        self.tick_threads_of_fate();
    }

    fn tick_time_lapse_history(&mut self) {
        let entities = self.take_entity_snapshot();
        let needed = entities.iter().any(|&entity| {
            self.is_non_illusion_hero(entity) && self.has_ability_or_innate(entity, Ab::TIME_LAPSE)
        });
        if needed {
            for &entity in &entities {
                if self.is_non_illusion_hero(entity) && self.alive(entity) {
                    self.record_time_lapse_sample(entity);
                }
            }
        } else {
            self.weaver.history.clear();
        }
        self.recycle_entity_snapshot(entities);
    }

    fn record_time_lapse_sample(&mut self, hero: Entity) {
        let (Some(pos), Some(health), Some(mana)) =
            (self.pos(hero), self.health.get(hero), self.mana.get(hero))
        else {
            return;
        };
        let sample = TimeLapseSample {
            pos,
            hp: health.hp,
            mana: mana.mana,
        };
        let capacity = TIME_LAPSE_HISTORY_TICKS + 1;
        if let Some(history) = self.weaver.history.iter_mut().find(|h| h.hero == hero) {
            if history.samples.len() == capacity {
                history.samples.pop_front();
            }
            history.samples.push_back(sample);
        } else {
            let mut samples = VecDeque::with_capacity(capacity);
            samples.push_back(sample);
            self.weaver.history.push(HeroTimeHistory { hero, samples });
        }
    }

    fn tick_swarm_beetles(&mut self) {
        let beetles = std::mem::take(&mut self.weaver.beetles);
        let mut kept = Vec::with_capacity(beetles.len());
        for (index, mut beetle) in beetles.iter().copied().enumerate() {
            let keep = if !self.entities.contains(beetle.caster) || beetle.ticks_left == 0 {
                false
            } else {
                beetle.ticks_left -= 1;
                if let Some(host) = beetle.host {
                    self.tick_latched_beetle(&mut beetle, host)
                } else {
                    self.tick_flying_beetle(&mut beetle, &kept, &beetles[index + 1..])
                }
            };
            if keep {
                kept.push(beetle);
            } else {
                self.cleanup_swarm_beetle(beetle);
            }
        }
        self.weaver.beetles = kept;
    }

    fn latched_beetle_pos(&self, host: Entity, fallback: Vec2) -> Vec2 {
        let Some(at) = self.pos(host) else {
            return fallback;
        };
        clamp_to_map(point_ahead(
            at,
            self.facing_of(host),
            rules::units(dotaoss_data::measured::WEAVER_SWARM_LATCH_OFFSET),
        ))
    }

    fn tick_latched_beetle(&mut self, beetle: &mut SwarmBeetle, host: Entity) -> bool {
        let Some(summon) = beetle.summon.filter(|&summon| self.alive(summon)) else {
            return false;
        };
        if self.is_spell_blocked(host, true)
            || self.stats.get(host).is_some_and(|stats| stats.hides)
        {
            return false;
        }
        let at = self.latched_beetle_pos(host, beetle.pos);
        if let Some(transform) = self.transform.get_mut(summon) {
            transform.step_to(at);
            beetle.pos = at;
        }
        let elapsed = self.tick.saturating_sub(beetle.latched_at);
        if beats(elapsed, beetle.attack_period) {
            beetle.bites = beetle.bites.saturating_add(1).min(255);
            self.push_spell_hit(
                Some(beetle.caster),
                Ab::THE_SWARM,
                host,
                beetle.damage,
                Dk::Physical,
            );
            let delta = Self::effect_stat(
                Ef::WEAVER_SWARM_DEBUFF,
                &Laying::unbonused(0)
                    .with_stacks(beetle.bites)
                    .with_kept(&[i32::from(beetle.armor_tenths)]),
            )
            .delta;
            self.apply_ability_stat_mod(
                host,
                Mk::stat_mod(Ef::WEAVER_SWARM_DEBUFF, delta, ModFlags::UNDISPELLABLE),
                Some(beetle.caster),
                Ab::THE_SWARM,
                None,
            );
        }
        true
    }

    fn tick_flying_beetle(
        &mut self,
        beetle: &mut SwarmBeetle,
        kept: &[SwarmBeetle],
        pending: &[SwarmBeetle],
    ) -> bool {
        beetle.pos = move_towards(beetle.pos, beetle.dest, beetle.speed_per_tick);
        if let Some(body) = beetle.body {
            self.move_linear_flight(body, beetle.pos);
        }
        let target = self
            .enemy_area_targets(
                beetle.caster,
                beetle.pos,
                dotaoss_sim::game::Radius::aoe(beetle.radius),
                false,
            )
            .into_iter()
            .find(|&enemy| {
                !kept
                    .iter()
                    .chain(pending)
                    .any(|other| other.host == Some(enemy))
                    && !self.has_effect(enemy, Ef::WEAVER_SWARM_DEBUFF)
            });
        let Some(host) = target else {
            return beetle.pos != beetle.dest && beetle.ticks_left > 0;
        };
        if let Some(body) = beetle.body.take() {
            self.finish_linear_flight(body, beetle.pos, Some(host), FlightEnd::Impact);
        }
        let at = self.latched_beetle_pos(host, beetle.pos);
        let summon = self.spawn_timed_summon(
            beetle.caster,
            Ab::THE_SWARM,
            &SWARM_BEETLE_UNIT,
            at,
            u32::from(beetle.duration_ticks),
            Some(beetle.destroy_attacks),
            MAX_SWARM_BEETLES,
        );
        beetle.host = Some(host);
        beetle.summon = Some(summon);
        beetle.pos = at;
        beetle.latched_at = self.tick;
        beetle.ticks_left = beetle.duration_ticks;
        self.tick_latched_beetle(beetle, host)
    }

    /// Takes a beetle off the field. The script's `shard_cooldown_reduction` gives nothing back for
    /// it (Dota 7.42a, build 7029).
    fn cleanup_swarm_beetle(&mut self, b: SwarmBeetle) {
        if let Some(body) = b.body {
            self.finish_linear_flight(body, b.pos, None, FlightEnd::Expired);
        }
        if let Some(summon) = b.summon
            && self.entities.contains(summon)
        {
            self.despawn(summon);
        }
        if let Some(host) = b.host {
            self.remove_modifiers_where(host, RemovalReason::Expired, |m| {
                m.kind.effect_id() == Ef::WEAVER_SWARM_DEBUFF && m.source == Some(b.caster)
            });
        }
    }

    fn tick_shukuchi(&mut self) {
        retain_state!(self.weaver.shukuchi, |cast| {
            let worn = self.modifiers.get(cast.caster).and_then(|mods| {
                let held = mods
                    .active()
                    .find(|held| held.kind.effect_id() == Ef::WEAVER_SHUKUCHI)?;
                let least = self.modifiers.cached_radius(held)?;
                Some(((self.modifiers.delta(held), least), held.ticks_left.get()?))
            });
            let Some((speed, duration)) = worn.filter(|_| self.alive(cast.caster)) else {
                let expired = self.alive(cast.caster);
                self.exit_shukuchi(cast, expired);
                return false;
            };
            if cast.fade_left > 0 {
                cast.fade_left -= 1;
                if cast.fade_left == 0 {
                    // It keeps the speed it was cast with.
                    self.apply_shukuchi(cast.caster, speed, duration, true);
                }
            }
            self.hit_shukuchi_targets(cast);
            true
        });
    }

    fn hit_shukuchi_targets(&mut self, cast: &mut ShukuchiCast) {
        let Some(at) = self.pos(cast.caster) else {
            return;
        };
        let idx = usize::from(cast.level);
        let data = &WEAVER_SHUKUCHI_V;
        let radius = self.lv_int(cast.caster, &data.radius, idx);
        let damage = self.lv_int(cast.caster, &data.damage, idx);
        let mark = self.lv_ticks(cast.caster, &data.geminate_attack_mark_duration, idx);
        for enemy in self.enemy_area_targets(
            cast.caster,
            at,
            dotaoss_sim::game::Radius::aoe(radius),
            true,
        ) {
            if cast.hit.len() >= MAX_SHUKUCHI_HITS {
                break;
            }
            if cast.hit.contains(&enemy) {
                continue;
            }
            cast.hit.push(enemy);
            self.magic_hit(cast.caster, Ab::SHUKUCHI, enemy, damage);
            if mark > 0 {
                self.lay_mod(
                    enemy,
                    Mk::state(Ef::SHUKUCHI_GEMINATE_MARK, ModFlags::NONE),
                    cast.caster,
                    Ab::SHUKUCHI,
                    mark,
                );
            }
        }
    }

    fn tick_geminate_queue(&mut self) {
        retain_state!(self.weaver.geminate_queue, |strike| {
            if strike.fire_tick > self.tick {
                return true;
            }
            if self.alive(strike.caster) {
                self.launch_geminate_strike(*strike);
            }
            false
        });
    }

    fn launch_geminate_strike(&mut self, strike: GeminateStrike) {
        let potency = self.backstab_potency(
            strike.caster,
            strike.target,
            self.item_potency(strike.caster),
        );
        self.perform_instant_attack(InstantAttackSpec {
            bonus_flat_damage: strike.bonus_damage,
            item_potency: Some(ItemPotency::from_bp(
                potency
                    .basis_points()
                    .saturating_add(strike.bonus_potency_bp),
            )),
            projectile_speed: self
                .stats
                .get(strike.caster)
                .and_then(|stats| stats.projectile_speed),
            roll_damage: true,
            ..InstantAttackSpec::with_procs(
                strike.caster,
                strike.target,
                dotaoss_core::Credit::Ability(Ab::GEMINATE_ATTACK),
            )
        });
    }

    #[inline(never)]
    pub fn on_damage_weaver(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0
                || blow.reflected
                || blow.removal
                || !(blow.attack || matches!(blow.inflictor, Some(Inflictor::Ability(_))))
            {
                continue;
            }
            if let Some(caster) = blow.source {
                self.start_fate_thread(caster, blow.target);
            }
        }
    }

    fn start_fate_thread(&mut self, caster: Entity, target: Entity) {
        if !self.alive(caster)
            || !self.alive(target)
            || !self.foes(caster, target)
            || !self.is_non_illusion_hero(target)
            || self.wears_illusion(caster)
            || !self.passive_active(caster, Ab::THREADS_OF_FATE)
            || !self.has_ability_or_innate(caster, Ab::THREADS_OF_FATE)
        {
            return;
        }
        let tied =
            self.weaver.threads.iter().copied().find(|thread| {
                thread.caster == caster && thread.target == target && !thread.lingering
            });
        if let Some(thread) = tied {
            // A hit on whom an established thread holds makes it last anew.
            if thread.setup_left == 0 {
                self.mark_fate_thread(thread);
            }
            return;
        }
        if !self.within_fate_thread_range(
            caster,
            target,
            &WEAVER_THREADS_OF_FATE_V.thread_setup_distance,
        ) {
            return;
        }
        if self.weaver.threads.len() >= MAX_WEAVER_THREADS {
            let old = self.weaver.threads.remove(0);
            self.remove_fate_thread(old, RemovalReason::Replaced);
            self.sync_threads_of_fate_buff(old.caster);
            self.ensure_stats(old.caster);
        }
        let setup_left =
            self.fate_thread_ticks(caster, &WEAVER_THREADS_OF_FATE_V.thread_setup_time);
        self.weaver.threads.push(FateThread {
            caster,
            target,
            setup_left,
            ticks_left: 0,
            damage_pct: 0,
            lingering: false,
        });
    }

    fn fate_thread_ticks(&self, caster: Entity, value: &Lv) -> u16 {
        self.lv_ticks(caster, value, 0)
            .clamp(1, u32::from(u16::MAX)) as u16
    }

    fn within_fate_thread_range(&self, caster: Entity, target: Entity, value: &Lv) -> bool {
        let distance = self.lv_int(caster, value, 0);
        self.pos(caster)
            .zip(self.pos(target))
            .is_some_and(|(from, to)| from.within(to, rules::units(distance)))
    }

    fn tick_threads_of_fate(&mut self) {
        let mut sync = Vec::new();
        retain_state!(self.weaver.threads, |thread| {
            let prev = thread.damage_pct;
            if self.tick_fate_thread(thread) {
                if thread.damage_pct != prev && !sync.contains(&thread.caster) {
                    sync.push(thread.caster);
                }
                return true;
            }
            self.remove_fate_thread(*thread, RemovalReason::Expired);
            if !sync.contains(&thread.caster) {
                sync.push(thread.caster);
            }
            false
        });
        for caster in sync {
            self.sync_threads_of_fate_buff(caster);
        }
    }

    fn sync_threads_of_fate_buff(&mut self, caster: Entity) {
        let total: i32 = self
            .weaver
            .threads
            .iter()
            .filter(|thread| thread.caster == caster)
            .map(|thread| thread.damage_pct)
            .sum();
        if total > 0 && self.alive(caster) {
            self.put_modifier(
                caster,
                Modifier::new(
                    Mk::Counter {
                        effect: Ef::WEAVER_THREADS_OF_FATE,
                        count: total.min(i32::from(u16::MAX)) as u32,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(Ab::THREADS_OF_FATE)),
                    None,
                ),
            );
        } else if self.entities.contains(caster) {
            self.remove_effect(caster, RemovalReason::Expired, Ef::WEAVER_THREADS_OF_FATE);
        }
    }

    fn tick_fate_thread(&mut self, thread: &mut FateThread) -> bool {
        // Break stops a thread being tied; Dota 7.42a (build 7029) leaves an established one.
        let establishing = thread.setup_left > 0;
        if !self.alive(thread.caster)
            || establishing && !self.passive_active(thread.caster, Ab::THREADS_OF_FATE)
        {
            return false;
        }
        if thread.lingering {
            thread.ticks_left -= 1;
            return thread.ticks_left > 0;
        }
        if !self.alive(thread.target) {
            self.linger_fate_thread(thread);
            return true;
        }
        let distance = if establishing {
            &WEAVER_THREADS_OF_FATE_V.thread_setup_distance
        } else {
            &WEAVER_THREADS_OF_FATE_V.established_thread_break_distance
        };
        if !self.within_fate_thread_range(thread.caster, thread.target, distance) {
            return false;
        }
        if establishing {
            thread.setup_left -= 1;
            if thread.setup_left > 0 {
                return true;
            }
            self.establish_fate_thread(thread);
            self.mark_fate_thread(*thread);
            self.slow_fate_thread(*thread);
            return true;
        }
        self.is_held_by_fate_thread(*thread)
    }

    /// Whether an established thread's mark is still on its target: the thread lasts as long, and
    /// goes with it when it is dispelled.
    fn is_held_by_fate_thread(&self, thread: FateThread) -> bool {
        self.modifiers.get(thread.target).is_some_and(|mods| {
            mods.active().any(|held| {
                held.effect_id() == Ef::THREADS_OF_FATE_ESTABLISHED
                    && held.source == Some(thread.caster)
            })
        })
    }

    fn establish_fate_thread(&self, thread: &mut FateThread) {
        thread.setup_left = 0;
        thread.damage_pct = self.lv_int(
            thread.caster,
            &WEAVER_THREADS_OF_FATE_V.damage_per_thread_hero,
            0,
        );
    }

    fn mark_fate_thread(&mut self, thread: FateThread) {
        let data = &WEAVER_THREADS_OF_FATE_V;
        let duration = self.lv_ticks(thread.caster, &data.established_thread_duration, 0);
        self.lay_mod(
            thread.target,
            Mk::state(Ef::THREADS_OF_FATE_ESTABLISHED, ModFlags::NONE),
            thread.caster,
            Ab::THREADS_OF_FATE,
            duration,
        );
    }

    fn slow_fate_thread(&mut self, thread: FateThread) {
        let data = &WEAVER_THREADS_OF_FATE_V;
        let duration = self.lv_ticks(thread.caster, &data.slow_duration, 0);
        self.lay_mod(
            thread.target,
            self.laid_mod(Ef::SHUKUCHI_SLOW, thread.caster, 0),
            thread.caster,
            Ab::THREADS_OF_FATE,
            duration,
        );
    }

    fn linger_fate_thread(&mut self, thread: &mut FateThread) {
        self.remove_fate_thread(*thread, RemovalReason::Teardown);
        if thread.setup_left > 0 {
            self.establish_fate_thread(thread);
        }
        thread.lingering = true;
        thread.ticks_left = self.fate_thread_ticks(
            thread.caster,
            &WEAVER_THREADS_OF_FATE_V.death_linger_duration,
        );
    }

    fn remove_fate_thread(&mut self, thread: FateThread, reason: RemovalReason) {
        if !thread.lingering {
            self.remove_modifiers_where(thread.target, reason, |held| {
                held.source == Some(thread.caster)
                    && held.inflictor == Some(Inflictor::Ability(Ab::THREADS_OF_FATE))
                    && matches!(
                        held.kind.effect_id(),
                        Ef::THREADS_OF_FATE_ESTABLISHED | Ef::SHUKUCHI_SLOW
                    )
            });
        }
    }

    #[inline(never)]
    pub fn teardown_weaver(&mut self, entity: Entity, full: bool) {
        if let Some(at) = self.weaver.shukuchi.iter().position(|s| s.caster == entity) {
            let cast = self.weaver.shukuchi.remove(at);
            self.exit_shukuchi(&cast, false);
        }
        self.weaver
            .geminate_queue
            .retain(|g| g.caster != entity && g.target != entity);
        if full {
            self.weaver.history.retain(|h| h.hero != entity);
        }
        let mut beetles = std::mem::take(&mut self.weaver.beetles);
        beetles.retain(|&beetle| {
            if beetle.summon == Some(entity)
                || beetle.host == Some(entity)
                || (full && beetle.caster == entity)
            {
                self.cleanup_swarm_beetle(beetle);
                return false;
            }
            true
        });
        self.weaver.beetles = beetles;
        self.teardown_fate_threads(entity, full);
    }

    fn teardown_fate_threads(&mut self, entity: Entity, full: bool) {
        let mut threads = std::mem::take(&mut self.weaver.threads);
        let mut refresh = Vec::new();
        threads.retain_mut(|thread| {
            if thread.caster == entity || (full && thread.target == entity) {
                self.remove_fate_thread(*thread, RemovalReason::Teardown);
                refresh.push(thread.caster);
                return false;
            }
            if thread.target == entity && !thread.lingering {
                self.linger_fate_thread(thread);
                if !refresh.contains(&thread.caster) {
                    refresh.push(thread.caster);
                }
            }
            true
        });
        self.weaver.threads = threads;
        for caster in refresh {
            self.sync_threads_of_fate_buff(caster);
            self.ensure_stats(caster);
        }
    }
}
