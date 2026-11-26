//! Weaver (`npc_dota_hero_weaver`): The Swarm, Shukuchi, Geminate Attack,
//! Time Lapse (+ Scepter Ally Time Lapse), and Threads of Fate innate.

use std::collections::VecDeque;

use bota_core::heroes::weaver::SWARM_BEETLE_UNIT;
use bota_core::heroes::weaver::data::{
    WEAVER_GEMINATE_ATTACK, WEAVER_SHUKUCHI, WEAVER_THE_SWARM, WEAVER_THREADS_OF_FATE,
    WEAVER_TIME_LAPSE_ALLY,
};
use bota_core::{
    Dispel as CoreDispel, ItemPotency, ModFlags, ModifierKind as Mk, StatDelta, clamp_to_map,
    move_towards, per_tick, point_along, rules,
};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Vec2,
};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Dispel, DispelPower, HitEffect, InstantAttackSpec, Landed, RemovalReason, World,
};

/// Bounded 5-second Time Lapse history length (`5s * 30 ticks/s = 150` ticks).
pub const TIME_LAPSE_HISTORY_TICKS: usize = 5 * rules::TICKS_PER_SECOND as usize;
/// Bounded DoS cap on active Swarm beetles across a match.
pub const MAX_SWARM_BEETLES: usize = 48;
/// Bounded DoS cap on active Shukuchi casts across a match.
pub const MAX_SHUKUCHI_CASTS: usize = 16;
const MAX_SHUKUCHI_HITS: usize = 128;
/// Bounded DoS cap on queued Geminate Attack delayed strikes.
pub const MAX_GEMINATE_QUEUE: usize = 64;
/// Bounded DoS cap on active Threads of Fate links.
pub const MAX_WEAVER_THREADS: usize = 32;

/// One tick of a hero's position, HP, and mana for Time Lapse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeLapseSample {
    pub pos: Vec2,
    pub hp: Fixed,
    pub mana: Fixed,
}

state_hash!(TimeLapseSample { pos, hp, mana });

/// Per-hero 5-second bounded ring buffer for Time Lapse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeroTimeHistory {
    pub hero: Entity,
    pub samples: VecDeque<TimeLapseSample>,
}

impl StateHash for HeroTimeHistory {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.hero.state_hash(fnv);
        (self.samples.len() as u32).state_hash(fnv);
        for s in &self.samples {
            s.state_hash(fnv);
        }
    }
}

/// Active Swarm beetle (either flying toward a point or latched onto an enemy).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwarmBeetle {
    pub caster: Entity,
    pub level: u8,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub host: Option<Entity>,
    pub summon: Option<Entity>,
    pub ticks_left: u16,
    pub attack_cd: u16,
    pub attack_interval: u16,
    pub damage: i32,
    pub armor_tenths: i16,
    pub destroy_attacks: u16,
    pub duration_ticks: u16,
}

state_hash!(SwarmBeetle {
    caster,
    level,
    pos,
    dest,
    speed_per_tick,
    radius,
    host,
    summon,
    ticks_left,
    attack_cd,
    attack_interval,
    damage,
    armor_tenths,
    destroy_attacks,
    duration_ticks
});

/// Active Shukuchi cast tracking fade delay and per-cast hit deduplication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShukuchiCast {
    pub caster: Entity,
    pub level: u8,
    pub fade_left: u8,
    pub hit: Vec<Entity>,
}

state_hash!(ShukuchiCast {
    caster,
    level,
    fade_left,
    hit
});

/// Queued delayed Geminate Attack strike.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeminateStrike {
    pub caster: Entity,
    pub target: Entity,
    pub fire_tick: u32,
    pub bonus_damage: i32,
    pub bonus_potency_bp: u16,
}

state_hash!(GeminateStrike {
    caster,
    target,
    fire_tick,
    bonus_damage,
    bonus_potency_bp
});

/// Active Threads of Fate innate silk link between a caster and an enemy hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FateThread {
    pub caster: Entity,
    pub target: Entity,
    /// Remaining setup ticks (`> 0` while establishing, `0` once established).
    pub setup_left: u16,
    /// Ticks to the next slow, or to the end of a death linger.
    pub ticks_left: u16,
    /// True after target died while thread was established (lingers for `death_linger_duration`).
    pub lingering: bool,
}

state_hash!(FateThread {
    caster,
    target,
    setup_left,
    ticks_left,
    lingering
});

/// Match-scoped Weaver runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WeaverState {
    pub history: Vec<HeroTimeHistory>,
    pub beetles: Vec<SwarmBeetle>,
    pub shukuchi: Vec<ShukuchiCast>,
    pub geminate_queue: Vec<GeminateStrike>,
    pub threads: Vec<FateThread>,
}

impl StateHash for WeaverState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.history.is_empty()
            && self.beetles.is_empty()
            && self.shukuchi.is_empty()
            && self.geminate_queue.is_empty()
            && self.threads.is_empty()
        {
            return;
        }
        fnv.u8(0x6b);
        self.history.state_hash(fnv);
        self.beetles.state_hash(fnv);
        self.shukuchi.state_hash(fnv);
        self.geminate_queue.state_hash(fnv);
        self.threads.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for WeaverState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            history: vec![HeroTimeHistory {
                hero: crate::engine::Specimen::high(),
                samples: VecDeque::from([TimeLapseSample {
                    pos: Vec2::from_ints(100, 200),
                    hp: Fixed::from_int(500),
                    mana: Fixed::from_int(250),
                }]),
            }],
            beetles: Vec::new(),
            shukuchi: Vec::new(),
            geminate_queue: vec![GeminateStrike {
                caster: crate::engine::Specimen::low(),
                target: crate::engine::Specimen::high(),
                fire_tick: 15,
                bonus_damage: 35,
                bonus_potency_bp: 1500,
            }],
            threads: vec![FateThread {
                caster: crate::engine::Specimen::low(),
                target: crate::engine::Specimen::high(),
                setup_left: 0,
                ticks_left: 90,
                lingering: false,
            }],
        }
    }
}

impl World {
    /// Launches twelve beetles in a spread across the cast direction.
    pub(crate) fn cast_the_swarm(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let idx = level.min(3);
        let data = &WEAVER_THE_SWARM;
        let range = data.cast_range[0];
        let Some((from, to, _)) = self.validate_point_cast(caster, Ab::THE_SWARM, target, None)
        else {
            return false;
        };
        let facing = self
            .transform
            .get(caster)
            .map_or(Default::default(), |t| t.facing);
        let (x, y, facing) = super::ground_wave::unit_dir_milli(from, to, facing);
        let dest = if from == to {
            bota_core::point_ahead(from, facing, rules::units(range))
        } else {
            point_along(from, to, rules::units(range))
        };
        let count = self.ab_int(caster, data, "count", idx).clamp(1, 24);
        let radius = self.ab_int(caster, data, "spawn_radius", idx);
        let beetle = self.swarm_beetle(caster, idx);
        for index in 0..count {
            let lateral = (index * 2 + 1 - count) * radius / count;
            let offset = Vec2 {
                x: Fixed::from_ratio(-y * lateral, 1000),
                y: Fixed::from_ratio(x * lateral, 1000),
            };
            if self.weaver.beetles.len() >= MAX_SWARM_BEETLES {
                let evicted = self.weaver.beetles.remove(0);
                self.cleanup_swarm_beetle(evicted, false);
            }
            self.weaver.beetles.push(SwarmBeetle {
                pos: clamp_to_map(from + offset),
                dest: clamp_to_map(dest + offset),
                ..beetle
            });
        }
        true
    }

    fn swarm_beetle(&self, caster: Entity, idx: usize) -> SwarmBeetle {
        let data = &WEAVER_THE_SWARM;
        let speed = self.ab_int(caster, data, "speed", idx).max(1);
        SwarmBeetle {
            caster,
            level: idx as u8,
            pos: Vec2::ZERO,
            dest: Vec2::ZERO,
            speed_per_tick: per_tick(rules::units(speed)),
            radius: self.ab_int(caster, data, "radius", idx),
            host: None,
            summon: None,
            ticks_left: ((data.cast_range[0] / speed + 2) as u32 * rules::TICKS_PER_SECOND) as u16,
            attack_cd: 0,
            attack_interval: self.ab_ticks(caster, data, "attack_rate", idx) as u16,
            damage: self.ab_int(caster, data, "damage", idx),
            armor_tenths: (self.ab_val(caster, data, "armor_reduction", idx).0 / 100) as i16,
            destroy_attacks: self.ab_int(caster, data, "destroy_attacks", idx) as u16,
            duration_ticks: self.ab_ticks(caster, data, "duration", idx) as u16,
        }
    }

    pub(crate) fn cast_shukuchi(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        self.break_shukuchi(caster);
        let idx = level.min(3);
        let duration = self.ab_ticks(caster, &WEAVER_SHUKUCHI, "duration", idx);
        let fade = self.ab_ticks(caster, &WEAVER_SHUKUCHI, "fade_time", idx) as u8;
        if self.weaver.shukuchi.len() >= MAX_SHUKUCHI_CASTS {
            let old = self.weaver.shukuchi.remove(0);
            self.exit_shukuchi(&old, false);
        }
        self.apply_shukuchi(caster, idx, duration, fade == 0);
        self.weaver.shukuchi.push(ShukuchiCast {
            caster,
            level: idx as u8,
            fade_left: fade,
            hit: Vec::new(),
        });
        true
    }

    fn apply_shukuchi(&mut self, caster: Entity, idx: usize, duration: u32, invisible: bool) {
        let mut flags = ModFlags::PHASED
            .and(ModFlags::UNSLOWABLE)
            .and(ModFlags::UNBOUNDED_SPEED);
        if invisible {
            flags = flags.and(ModFlags::INVISIBLE);
        }
        let speed = self.ab_int(caster, &WEAVER_SHUKUCHI, "speed", idx) as i16;
        self.apply_ability_mod(
            caster,
            Mk::StatMod {
                effect: Ef::WEAVER_SHUKUCHI,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed: speed,
                    ..StatDelta::ZERO
                },
                flags,
            },
            Some(caster),
            Ab::SHUKUCHI,
            Some(duration),
        );
        self.refresh_stats_of(caster);
    }

    /// R — Time Lapse: snaps caster back 5 seconds in position, HP, and mana, applying
    /// a Strong Dispel and disjointing incoming projectiles.
    pub(crate) fn cast_time_lapse(
        &mut self,
        caster: Entity,
        level: usize,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster) {
            return None;
        }
        let cd = self.ability_cooldown(caster, Ab::TIME_LAPSE, (level + 1) as u8);
        self.sync_time_lapse_cooldowns(caster, cd);
        Some(CooldownAdjust::Set(cd))
    }

    /// Scepter R — Time Lapse Ally: casts Time Lapse on a friendly hero within 500 range.
    pub(crate) fn cast_time_lapse_ally(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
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
        let cast =
            self.validate_unit_cast(caster, Ab::TIME_LAPSE_ALLY, target, Some(range), false)?;
        if self.team.get(caster) != self.team.get(cast.target) {
            return None;
        }
        let effective_lvl = tl_level.max((level + 1) as u8);
        let cd = self.ability_cooldown(caster, Ab::TIME_LAPSE, effective_lvl);
        self.sync_time_lapse_cooldowns(caster, cd);
        Some(CooldownAdjust::Set(cd))
    }

    pub(super) fn apply_time_lapse_to(&mut self, unit: Entity) {
        self.dispel(unit, Dispel::Debuffs, DispelPower::Strong);
        self.disjoint(unit);
        self.clear_displaced_orders(unit);
        self.refresh_stats_of(unit);
        let sample = self
            .weaver
            .history
            .iter()
            .find(|history| history.hero == unit)
            .and_then(|history| history.samples.front().copied());
        let Some(sample) = sample else {
            return;
        };
        let at = self.resolve_landing_for(unit, sample.pos).at;
        if let Some(transform) = self.transform.get_mut(unit) {
            transform.pos = at;
        }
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

    pub(crate) fn on_ability_cast_weaver(&mut self, caster: Entity, ability: Ab) {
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
        self.remove_modifiers_where(caster, RemovalReason::Replaced, |held| {
            held.kind.effect_id() == Ef::WEAVER_SHUKUCHI
        });
        if strike_marks && self.alive(caster) {
            self.strike_shukuchi_marks(caster, usize::from(cast.level));
        }
        if self.entities.contains(caster) {
            self.refresh_stats_of(caster);
        }
    }

    fn strike_shukuchi_marks(&mut self, caster: Entity, idx: usize) {
        let data = &WEAVER_SHUKUCHI;
        let radius = self.ab_int(caster, data, "shukuchi_attack_mark_radius", idx);
        let Some(at) = self.pos(caster).filter(|_| radius > 0) else {
            return;
        };
        let delay = self.ab_ticks(caster, data, "shukuchi_attack_delay", idx);
        let level = self.carried_level(caster, Ab::GEMINATE_ATTACK);
        for target in self.enemies_in_radius(caster, at, radius, true) {
            let immune = self.is_debuff_immune(target);
            let consumed = self.remove_modifiers_where(target, RemovalReason::Consumed, |held| {
                held.ticks_left != Some(0)
                    && held.source == Some(caster)
                    && held.kind.effect_id() == Ef::SHUKUCHI_GEMINATE_MARK
                    && !crate::game::modifier_suppressed_by_immunity(held, immune)
            });
            if consumed > 0 {
                self.queue_geminate_strike(caster, target, delay, level);
            }
        }
    }

    pub(crate) fn cast_geminate_attack(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> bool {
        let Some(cast) = self.validate_unit_cast(caster, Ab::GEMINATE_ATTACK, target, None, false)
        else {
            return false;
        };
        let on = cast.target;
        if self.disarmed(caster)
            || self.attack_immune(on)
            || !self.open_to_attack_from(caster, on)
            || !self.trigger_geminate(caster, on)
        {
            return false;
        }
        self.launch_orb_attack(caster, on, HitEffect::None);
        true
    }

    pub(crate) fn on_attack_launched_weaver(&mut self, caster: Entity, target: Entity) {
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
            || self.broken(caster)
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
        let data = &WEAVER_GEMINATE_ATTACK;
        let delay = self.ab_ticks(caster, data, "delay", idx);
        let extra = self.ab_int(caster, data, "extra_attack", idx).clamp(1, 4) as u32;
        for number in 1..=extra {
            self.queue_geminate_strike(caster, target, delay * number, level);
        }
        self.strike_swarm_hosts(caster, target, delay, level);
        true
    }

    fn strike_swarm_hosts(&mut self, caster: Entity, target: Entity, delay: u32, level: u8) {
        let radius = self.ab_int(
            caster,
            &WEAVER_GEMINATE_ATTACK,
            "shard_beetle_search_range",
            usize::from(level - 1),
        );
        let Some(at) = self.pos(target).filter(|_| radius > 0) else {
            return;
        };
        for other in self.enemies_in_radius(caster, at, radius, true) {
            if other != target
                && self.weaver.beetles.iter().any(|beetle| {
                    beetle.caster == caster
                        && beetle.host == Some(other)
                        && beetle.summon.is_some_and(|summon| self.alive(summon))
                })
            {
                self.queue_geminate_strike(caster, other, delay, level);
            }
        }
    }

    fn queue_geminate_strike(&mut self, caster: Entity, target: Entity, delay: u32, level: u8) {
        let data = &WEAVER_GEMINATE_ATTACK;
        let idx = usize::from(level.saturating_sub(1));
        let bonus_damage = if level > 0 {
            self.ab_int(caster, data, "bonus_damage", idx)
        } else {
            0
        };
        let bonus_potency_bp = (self.ab_int(caster, data, "bonus_potency", idx) * 100) as u16;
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
    pub(crate) fn tick_weaver(&mut self) {
        self.tick_time_lapse_history();
        self.tick_swarm_beetles();
        self.tick_shukuchi();
        self.tick_geminate_queue();
        self.tick_threads_of_fate();
    }

    fn tick_time_lapse_history(&mut self) {
        let entities = self.take_entity_snapshot();
        let needed = entities.iter().any(|&entity| {
            self.is_real_hero(entity) && self.has_ability_or_innate(entity, Ab::TIME_LAPSE)
        });
        if needed {
            for &entity in &entities {
                if self.is_real_hero(entity) && self.alive(entity) {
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
                self.cleanup_swarm_beetle(beetle, true);
            }
        }
        self.weaver.beetles = kept;
    }

    fn tick_latched_beetle(&mut self, beetle: &mut SwarmBeetle, host: Entity) -> bool {
        let Some(summon) = beetle.summon.filter(|&summon| self.alive(summon)) else {
            return false;
        };
        if self.is_spell_blocked(host, true) {
            return false;
        }
        if let Some(at) = self.pos(host)
            && let Some(transform) = self.transform.get_mut(summon)
        {
            transform.pos = at;
            beetle.pos = at;
        }
        beetle.attack_cd = beetle.attack_cd.saturating_sub(1);
        if beetle.attack_cd == 0 {
            beetle.attack_cd = beetle.attack_interval;
            self.push_spell_hit(
                Some(beetle.caster),
                Ab::THE_SWARM,
                host,
                beetle.damage,
                Dk::Physical,
                self.outgoing_spell_amp_bp(Some(beetle.caster), Dk::Physical),
            );
            self.add_modifier_stacks(
                host,
                Some(beetle.caster),
                Some(Inflictor::Ability(Ab::THE_SWARM)),
                Ef::WEAVER_SWARM_DEBUFF,
                CoreDispel::No,
                1,
                255,
                StatDelta {
                    armor_tenths: -beetle.armor_tenths,
                    ..StatDelta::ZERO
                },
                Some(u32::from(beetle.ticks_left).max(1)),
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
        let target = self
            .enemies_in_radius(beetle.caster, beetle.pos, beetle.radius, false)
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
        let at = self.pos(host).unwrap_or(beetle.pos);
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
        beetle.ticks_left = beetle.duration_ticks;
        self.tick_latched_beetle(beetle, host)
    }

    fn cleanup_swarm_beetle(&mut self, b: SwarmBeetle, trigger_shard_cdr: bool) {
        if let Some(summon) = b.summon
            && self.entities.contains(summon)
        {
            self.despawn(summon);
        }
        if let Some(host) = b.host {
            self.remove_modifiers_where(host, RemovalReason::Expired, |m| {
                m.kind.effect_id() == Ef::WEAVER_SWARM_DEBUFF && m.source == Some(b.caster)
            });
            if trigger_shard_cdr && self.alive(b.caster) {
                let cdr_ticks = self.ab_ticks(
                    b.caster,
                    &WEAVER_THE_SWARM,
                    "shard_cooldown_reduction",
                    usize::from(b.level),
                );
                if cdr_ticks > 0
                    && let Some(book) = self.abilities.get_mut(b.caster)
                    && let Some(slot) = book.slots.iter_mut().find(|s| s.id == Ab::THE_SWARM)
                {
                    slot.cooldown = slot.cooldown.saturating_sub(cdr_ticks);
                }
            }
        }
    }

    fn tick_shukuchi(&mut self) {
        let mut active = std::mem::take(&mut self.weaver.shukuchi);
        active.retain_mut(|cast| {
            let duration = self.modifiers.get(cast.caster).and_then(|mods| {
                mods.active()
                    .find(|held| held.kind.effect_id() == Ef::WEAVER_SHUKUCHI)
                    .and_then(|held| held.ticks_left)
            });
            let Some(duration) = duration.filter(|_| self.alive(cast.caster)) else {
                let expired = self.alive(cast.caster);
                self.exit_shukuchi(cast, expired);
                return false;
            };
            if cast.fade_left > 0 {
                cast.fade_left -= 1;
                if cast.fade_left == 0 {
                    self.apply_shukuchi(cast.caster, usize::from(cast.level), duration, true);
                }
            }
            self.hit_shukuchi_targets(cast);
            true
        });
        self.weaver.shukuchi = active;
    }

    fn hit_shukuchi_targets(&mut self, cast: &mut ShukuchiCast) {
        let Some(at) = self.pos(cast.caster) else {
            return;
        };
        let idx = usize::from(cast.level);
        let data = &WEAVER_SHUKUCHI;
        let radius = self.ab_int(cast.caster, data, "radius", idx);
        let damage = self.ab_int(cast.caster, data, "damage", idx);
        let mark = self.ab_ticks(cast.caster, data, "geminate_attack_mark_duration", idx);
        let amp = self.outgoing_spell_amp_bp(Some(cast.caster), Dk::Magical);
        for enemy in self.enemies_in_radius(cast.caster, at, radius, true) {
            if cast.hit.len() >= MAX_SHUKUCHI_HITS {
                break;
            }
            if cast.hit.contains(&enemy) {
                continue;
            }
            cast.hit.push(enemy);
            self.push_spell_hit(
                Some(cast.caster),
                Ab::SHUKUCHI,
                enemy,
                damage,
                Dk::Magical,
                amp,
            );
            if mark > 0 {
                self.apply_ability_mod(
                    enemy,
                    Mk::StatMod {
                        effect: Ef::SHUKUCHI_GEMINATE_MARK,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                    },
                    Some(cast.caster),
                    Ab::SHUKUCHI,
                    Some(mark),
                );
            }
        }
    }

    fn tick_geminate_queue(&mut self) {
        let mut strikes = std::mem::take(&mut self.weaver.geminate_queue);
        strikes.retain(|strike| {
            if strike.fire_tick > self.tick {
                return true;
            }
            if self.alive(strike.caster) {
                self.launch_geminate_strike(*strike);
            }
            false
        });
        self.weaver.geminate_queue = strikes;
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
            ..InstantAttackSpec::with_procs(strike.caster, strike.target)
        });
    }

    pub(crate) fn on_damage_weaver(&mut self, felt: &[Landed]) {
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
            || !self.is_real_hero(target)
            || self.wears_illusion(caster)
            || self.broken(caster)
            || !self.has_ability_or_innate(caster, Ab::THREADS_OF_FATE)
            || self.weaver.threads.iter().any(|thread| {
                thread.caster == caster && thread.target == target && !thread.lingering
            })
            || !self.within_fate_thread_range(caster, target, "thread_setup_distance")
        {
            return;
        }
        if self.weaver.threads.len() >= MAX_WEAVER_THREADS {
            let old = self.weaver.threads.remove(0);
            self.remove_fate_thread(old, RemovalReason::Replaced);
            self.refresh_stats_of(old.caster);
        }
        self.weaver.threads.push(FateThread {
            caster,
            target,
            setup_left: self.fate_thread_ticks(caster, "thread_setup_time"),
            ticks_left: 0,
            lingering: false,
        });
    }

    fn fate_thread_ticks(&self, caster: Entity, value: &str) -> u16 {
        self.ab_ticks(caster, &WEAVER_THREADS_OF_FATE, value, 0)
            .clamp(1, u32::from(u16::MAX)) as u16
    }

    fn within_fate_thread_range(&self, caster: Entity, target: Entity, value: &str) -> bool {
        let distance = self.ab_int(caster, &WEAVER_THREADS_OF_FATE, value, 0);
        self.pos(caster)
            .zip(self.pos(target))
            .is_some_and(|(from, to)| from.within(to, rules::units(distance)))
    }

    fn tick_threads_of_fate(&mut self) {
        let mut threads = std::mem::take(&mut self.weaver.threads);
        threads.retain_mut(|thread| {
            if self.tick_fate_thread(thread) {
                return true;
            }
            self.remove_fate_thread(*thread, RemovalReason::Expired);
            false
        });
        self.weaver.threads = threads;
    }

    fn tick_fate_thread(&mut self, thread: &mut FateThread) -> bool {
        if !self.alive(thread.caster) || self.broken(thread.caster) {
            return false;
        }
        if thread.lingering {
            thread.ticks_left -= 1;
            return thread.ticks_left > 0;
        }
        if !self.alive(thread.target) {
            return self.linger_fate_thread(thread);
        }
        let establishing = thread.setup_left > 0;
        let distance = if establishing {
            "thread_setup_distance"
        } else {
            "established_thread_break_distance"
        };
        if !self.within_fate_thread_range(thread.caster, thread.target, distance) {
            return false;
        }
        if establishing {
            thread.setup_left -= 1;
            if thread.setup_left > 0 {
                return true;
            }
            self.mark_fate_thread(*thread);
        } else {
            thread.ticks_left -= 1;
        }
        if thread.ticks_left == 0 {
            self.slow_fate_thread(*thread);
            thread.ticks_left =
                self.fate_thread_ticks(thread.caster, "established_thread_duration");
        }
        true
    }

    fn mark_fate_thread(&mut self, thread: FateThread) {
        self.apply_ability_mod(
            thread.target,
            Mk::StatMod {
                effect: Ef::THREADS_OF_FATE_ESTABLISHED,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(thread.caster),
            Ab::THREADS_OF_FATE,
            None,
        );
    }

    fn slow_fate_thread(&mut self, thread: FateThread) {
        let data = &WEAVER_THREADS_OF_FATE;
        let slow = self.ab_int(thread.caster, data, "slow_percent", 0) as i16;
        let duration = self.ab_ticks(thread.caster, data, "slow_duration", 0);
        self.apply_ability_mod(
            thread.target,
            Mk::StatMod {
                effect: Ef::SHUKUCHI_SLOW,
                dispel: CoreDispel::Basic,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: -slow,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(thread.caster),
            Ab::THREADS_OF_FATE,
            Some(duration),
        );
    }

    fn linger_fate_thread(&mut self, thread: &mut FateThread) -> bool {
        if thread.setup_left > 0 {
            return false;
        }
        self.remove_fate_thread(*thread, RemovalReason::Teardown);
        thread.lingering = true;
        thread.ticks_left = self.fate_thread_ticks(thread.caster, "death_linger_duration");
        true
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

    pub(crate) fn teardown_weaver(&mut self, entity: Entity, full: bool) {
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
                self.cleanup_swarm_beetle(beetle, beetle.summon == Some(entity));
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
            thread.target != entity || thread.lingering || self.linger_fate_thread(thread)
        });
        self.weaver.threads = threads;
        for caster in refresh {
            self.refresh_stats_of(caster);
        }
    }
}
