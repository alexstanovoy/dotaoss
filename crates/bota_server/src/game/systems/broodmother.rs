//! Broodmother (`npc_dota_hero_broodmother`) abilities: Insatiable Hunger, Spin Web,
//! Incapacitating Bite, Spinner's Snare (Scepter), Spider's Milk (innate), and Spawn Spiderlings.

use bota_core::heroes::broodmother::data::{
    BROODMOTHER_INCAPACITATING_BITE, BROODMOTHER_INSATIABLE_HUNGER, BROODMOTHER_SPAWN_SPIDERLINGS,
    BROODMOTHER_SPIDERS_MILK, BROODMOTHER_SPIN_WEB, BROODMOTHER_STICKY_SNARE,
};
use bota_core::heroes::broodmother::{SPIDERITE_UNIT, SPIDERLING_UNITS, WEB_UNIT};
use bota_core::{
    Dispel, ModFlags, ModifierKind, StatDelta, clamp_to_map, rules, segment_distance_squared,
};
use bota_proto::{AbilityId, DamageKind, EffectId, Inflictor, Target, Team, UnitKind, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::{
    CooldownAdjust, Entity, Hit, Modifier, Modifiers, StatBonus, Stats, Table, TrackingPayload,
    TrackingProjectile, World,
};

/// Hard per-owner cap on combined Spiderlings + Spiderites.
pub(crate) const MAX_SPIDERS_PER_OWNER: usize = 18;

/// Hard per-owner cap on Spin Web zones.
const MAX_WEBS_PER_OWNER: usize = 9;

/// Hard per-owner cap on Spinner's Snare tripwires.
const MAX_SNARES_PER_OWNER: usize = 5;

/// Proximity threshold (world units) for an enemy hero triggering a Spinner's Snare tripwire.
const SNARE_TRIGGER_RADIUS: i32 = 80;

/// Spiderling Poison Sting slow % by Spawn Spiderlings level (VPK 6989 `broodmother_poison_sting`).
const POISON_STING_SLOW: [i16; 3] = [-6, -8, -10];
const POISON_STING_HERO_TICKS: u32 = 2 * rules::TICKS_PER_SECOND;
const POISON_STING_CREEP_TICKS: u32 = 6 * rules::TICKS_PER_SECOND;
const SPIDERITE_DEBUFF_TICKS: u32 = 2 * rules::TICKS_PER_SECOND;
const SPIDERITE_DURATION_TICKS: u32 = 40 * rules::TICKS_PER_SECOND;

/// A permanent Spin Web zone placed by Broodmother.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpinWebZone {
    pub entity: Entity,
    destroyed: bool,
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
}

state_hash!(SpinWebZone {
    entity,
    destroyed,
    owner,
    team,
    center,
    radius
});

/// A Spinner's Snare tripwire line placed by Broodmother (Scepter).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StickySnareWire {
    pub owner: Entity,
    pub team: Team,
    pub a: Vec2,
    pub b: Vec2,
    pub arm_ticks: u16,
    pub root_ticks: u32,
    pub dps: i32,
    closing_at: Option<u32>,
    caught: Vec<Entity>,
}

state_hash!(StickySnareWire {
    owner,
    team,
    a,
    b,
    arm_ticks,
    root_ticks,
    dps,
    closing_at,
    caught
});

/// Per-unit charge tracker for Spin Web and Spinner's Snare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BroodChargeSlot {
    pub unit: Entity,
    pub ability: AbilityId,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(BroodChargeSlot {
    unit,
    ability,
    charges,
    restore_ticks
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiderlingPayload {
    pub level: u8,
    damage: i32,
    reflected: bool,
    amp: i32,
    count: u8,
    summon_ticks: u32,
    health_bonus: i32,
    mark_ticks: u32,
    slow_ticks: u32,
    slow_pct: i16,
}

state_hash!(SpiderlingPayload {
    level,
    damage,
    reflected,
    amp,
    count,
    summon_ticks,
    health_bonus,
    mark_ticks,
    slow_ticks,
    slow_pct
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpiderlingMark {
    victim: Entity,
    owner: Entity,
    payload: SpiderlingPayload,
}

state_hash!(SpiderlingMark {
    victim,
    owner,
    payload
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HungerClock {
    pub caster: Entity,
    level: u8,
    started: u32,
}

state_hash!(HungerClock {
    caster,
    level,
    started
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spiderling {
    unit: Entity,
    owner: Entity,
    level: u8,
}
state_hash!(Spiderling { unit, owner, level });

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BroodmotherState {
    pub webs: Vec<SpinWebZone>,
    pub snares: Vec<StickySnareWire>,
    pub charges: Vec<BroodChargeSlot>,
    pub active_hungers: Vec<HungerClock>,
    pub spiderling_marks: Vec<SpiderlingMark>,
    pub spiderlings: Vec<Spiderling>,
}

impl StateHash for BroodmotherState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self == &Self::default() {
            return;
        }
        fnv.u8(0x47);
        self.webs.state_hash(fnv);
        self.snares.state_hash(fnv);
        self.charges.state_hash(fnv);
        self.active_hungers.state_hash(fnv);
        self.spiderling_marks.state_hash(fnv);
        self.spiderlings.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for BroodmotherState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        let owner = Entity::low();
        let entity = Entity::high();
        let payload = SpiderlingPayload {
            level: 2,
            damage: 420,
            reflected: true,
            amp: 11000,
            count: 6,
            summon_ticks: 1200,
            health_bonus: 350,
            mark_ticks: 600,
            slow_ticks: 120,
            slow_pct: 30,
        };
        Self {
            webs: vec![SpinWebZone {
                entity,
                owner,
                team: Team::Radiant,
                center: Vec2::ZERO,
                radius: 1200,
                destroyed: true,
            }],
            snares: vec![StickySnareWire {
                owner,
                team: Team::Radiant,
                a: Vec2::ZERO,
                b: Vec2::high(),
                arm_ticks: 4,
                root_ticks: 90,
                dps: 100,
                closing_at: Some(20),
                caught: vec![entity],
            }],
            charges: vec![BroodChargeSlot {
                unit: owner,
                ability: AbilityId::SPIN_WEB,
                charges: 1,
                restore_ticks: 80,
            }],
            active_hungers: vec![HungerClock {
                caster: owner,
                level: 1,
                started: 4,
            }],
            spiderling_marks: vec![SpiderlingMark {
                victim: entity,
                owner,
                payload,
            }],
            spiderlings: vec![Spiderling {
                unit: entity,
                owner,
                level: 2,
            }],
        }
    }
}

impl World {
    pub(crate) fn cast_insatiable_hunger(&mut self, caster: Entity, level: usize) -> bool {
        let data = &BROODMOTHER_INSATIABLE_HUNGER;
        let damage_pct = self.ab_int(caster, data, "bonus_damage", level) as i16;
        let lifesteal = self.ab_int(caster, data, "lifesteal_pct", level);
        let duration = self.ab_ticks(caster, data, "duration", level);
        self.put_modifier(
            caster,
            hunger_modifier(caster, damage_pct, lifesteal, duration),
        );
        self.broodmother
            .active_hungers
            .retain(|clock| clock.caster != caster);
        self.broodmother.active_hungers.push(HungerClock {
            caster,
            level: level as u8,
            started: self.tick,
        });
        self.refresh_stats_of(caster);
        true
    }

    pub(super) fn touches_spin_web(&self, caster: Entity, at: Vec2) -> bool {
        let level = self
            .carried_level(caster, AbilityId::SPIN_WEB)
            .saturating_sub(1);
        let radius = self.ab_aoe(caster, &BROODMOTHER_SPIN_WEB, "radius", usize::from(level));
        self.broodmother.webs.iter().any(|web| {
            web.owner == caster
                && !web.destroyed
                && at.within(web.center, rules::units(web.radius + radius))
        })
    }

    /// W — Spin Web: charge-based permanent web zone granting unobstructed movement and
    /// movement speed to Broodmother and her spiders; evicts oldest past `count`.
    pub(crate) fn cast_spin_web(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let Target::Pos(aim) = target else {
            return None;
        };
        let aim = clamp_to_map(aim);
        let range = self.touches_spin_web(caster, aim).then_some(0);
        let (_, aim, team) =
            self.validate_point_cast(caster, AbilityId::SPIN_WEB, Target::Pos(aim), range)?;
        let max_charges = self
            .ab_int(caster, &BROODMOTHER_SPIN_WEB, "AbilityCharges", level)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let restore_ticks = self
            .ab_ticks(
                caster,
                &BROODMOTHER_SPIN_WEB,
                "AbilityChargeRestoreTime",
                level,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let cd =
            self.spend_brood_charge(caster, AbilityId::SPIN_WEB, max_charges, restore_ticks)?;

        let max_webs = self
            .ab_int(caster, &BROODMOTHER_SPIN_WEB, "count", level)
            .clamp(1, MAX_WEBS_PER_OWNER as i32) as usize;
        let radius = self.ab_aoe(caster, &BROODMOTHER_SPIN_WEB, "radius", level);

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
        Some(CooldownAdjust::Set(cd))
    }

    pub(crate) fn cast_destroy_spin_web(&mut self, caster: Entity, _level: usize) -> bool {
        let Some(web) = self
            .broodmother
            .webs
            .iter_mut()
            .find(|w| w.entity == caster && !w.destroyed)
        else {
            return false;
        };
        web.destroyed = true;
        true
    }

    fn snare_placement(&self, caster: Entity, target: Target) -> Option<(Vec2, Vec2, Team)> {
        let Target::Vector { start, end } = target else {
            return None;
        };
        let (start, end) = (clamp_to_map(start), clamp_to_map(end));
        let width = self.ab_aoe(caster, &BROODMOTHER_STICKY_SNARE, "width", 0);
        if start == end || !start.within(end, rules::units(width)) {
            return None;
        }
        let (_, _, team) =
            self.validate_point_cast(caster, AbilityId::STICKY_SNARE, Target::Pos(start), None)?;
        let touches_web = self.broodmother.webs.iter().any(|web| {
            web.owner == caster
                && !web.destroyed
                && segment_distance_squared(web.center, start, end)
                    <= i64::from(rules::units(web.radius).raw).pow(2)
        });
        touches_web.then_some((start, end, team))
    }

    /// Scepter — Spinner's Snare: charge-based tripwire line that arms after `formation_delay`
    /// and roots, reveals, and deals Magical DoT to enemy heroes crossing it.
    pub(crate) fn cast_sticky_snare(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let (a, b, team) = self.snare_placement(caster, target)?;
        let max_charges = self
            .ab_int(caster, &BROODMOTHER_STICKY_SNARE, "AbilityCharges", 0)
            .clamp(1, i32::from(u8::MAX)) as u8;
        let restore_ticks = self
            .ab_ticks(
                caster,
                &BROODMOTHER_STICKY_SNARE,
                "AbilityChargeRestoreTime",
                0,
            )
            .clamp(1, u32::from(u16::MAX)) as u16;
        let cd =
            self.spend_brood_charge(caster, AbilityId::STICKY_SNARE, max_charges, restore_ticks)?;

        let max_snares = self
            .ab_int(caster, &BROODMOTHER_STICKY_SNARE, "count", 0)
            .clamp(1, MAX_SNARES_PER_OWNER as i32) as usize;
        let arm_ticks = self
            .ab_ticks(caster, &BROODMOTHER_STICKY_SNARE, "formation_delay", 0)
            .min(u32::from(u16::MAX)) as u16;
        let root_ticks = self.ab_ticks(caster, &BROODMOTHER_STICKY_SNARE, "root_duration", 0);
        let dps = self.ab_int(caster, &BROODMOTHER_STICKY_SNARE, "damage_per_second", 0);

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
        Some(CooldownAdjust::Set(cd))
    }

    /// R — Spawn Spiderlings: launches a tracking projectile that deals Magical damage,
    /// slows the target, and marks it so dying spawns controllable Spiderlings.
    pub(crate) fn cast_spawn_spiderlings(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::SPAWN_SPIDERLINGS, target, None, false)
        else {
            return false;
        };
        let data = &BROODMOTHER_SPAWN_SPIDERLINGS;
        let speed = self.ab_int(caster, data, "projectile_speed", level).max(1);
        let payload = SpiderlingPayload {
            level: level.min(2) as u8,
            damage: self.ab_int(caster, data, "damage", level),
            reflected: self.item_wave_c.reflecting,
            amp: self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical),
            count: self.ab_int(caster, data, "count", level).clamp(1, 8) as u8,
            summon_ticks: self.ab_ticks(caster, data, "spiderling_duration", level),
            health_bonus: self.ab_int(caster, data, "hp_bonus", level),
            mark_ticks: self.ab_ticks(caster, data, "buff_duration", level),
            slow_ticks: self.ab_ticks(caster, data, "slow_duration", level),
            slow_pct: self.ab_int(caster, data, "movement_speed", level) as i16,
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
        true
    }

    pub(super) fn on_spawn_spiderlings_impact(
        &mut self,
        owner: Entity,
        victim: Entity,
        payload: SpiderlingPayload,
    ) {
        if self.is_spell_blocked(victim, false) {
            return;
        }
        if self.entities.contains(owner) {
            self.broodmother
                .spiderling_marks
                .retain(|mark| mark.victim != victim || mark.owner != owner);
            self.broodmother.spiderling_marks.push(SpiderlingMark {
                victim,
                owner,
                payload,
            });
            self.apply_ability_mod(
                victim,
                brood_debuff(EffectId::SPAWN_SPIDERLINGS, StatDelta::ZERO),
                Some(owner),
                AbilityId::SPAWN_SPIDERLINGS,
                Some(payload.mark_ticks),
            );
        }
        self.apply_ability_mod(
            victim,
            brood_debuff(
                EffectId::SPAWN_SPIDERLINGS_SLOW,
                StatDelta {
                    move_speed_pct: -payload.slow_pct,
                    ..StatDelta::ZERO
                },
            ),
            Some(owner),
            AbilityId::SPAWN_SPIDERLINGS,
            Some(payload.slow_ticks),
        );
        self.refresh_stats_of(victim);
        let mut hit = Hit::spell(
            Some(owner),
            Some(Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS)),
            victim,
            payload.damage,
            DamageKind::Magical,
            payload.amp,
        );
        hit.reflected = payload.reflected;
        self.hits.push_back(hit);
    }

    pub(crate) fn on_attack_landed_broodmother(&mut self, by: Entity, on: Entity) {
        if !self.alive(on)
            || !self.foes(by, on)
            || self.structure(on)
            || self.broken(by)
            || self.wears_illusion(by)
        {
            return;
        }
        self.apply_incapacitating_bite(by, on);
        self.apply_spiderling_sting(by, on);
    }

    pub(super) fn incapacitating_bite_damage(&self, by: Entity, on: Entity) -> i32 {
        if self.wears_illusion(by) || !self.foes(by, on) {
            return 0;
        }
        self.modifiers
            .get(on)
            .and_then(|mods| {
                let immune = crate::game::has_debuff_immunity(mods);
                mods.active()
                    .find(|held| {
                        held.kind.effect_id() == EffectId::INCAPACITATING_BITE
                            && !crate::game::modifier_suppressed_by_immunity(held, immune)
                    })
                    .and_then(|held| held.cached_radius)
            })
            .unwrap_or(0)
    }

    fn apply_incapacitating_bite(&mut self, by: Entity, on: Entity) {
        let bite_lvl = self.carried_level(by, AbilityId::INCAPACITATING_BITE);
        if bite_lvl == 0 {
            return;
        }
        let idx = usize::from(bite_lvl - 1);
        let miss = self.ab_int(by, &BROODMOTHER_INCAPACITATING_BITE, "miss_chance", idx) as i16;
        let slow = self.ab_int(by, &BROODMOTHER_INCAPACITATING_BITE, "bonus_movespeed", idx) as i16;
        let dur = self.ab_ticks(by, &BROODMOTHER_INCAPACITATING_BITE, "duration", idx);
        let damage = self.ab_int(by, &BROODMOTHER_INCAPACITATING_BITE, "attack_damage", idx);
        let kind = brood_debuff(
            EffectId::INCAPACITATING_BITE,
            StatDelta {
                move_speed_pct: slow,
                evasion_pct: -miss,
                ..StatDelta::ZERO
            },
        );
        self.put_modifier(
            on,
            Modifier {
                cached_radius: Some(damage),
                ..Modifier::new(
                    kind,
                    Some(by),
                    Some(Inflictor::Ability(AbilityId::INCAPACITATING_BITE)),
                    Some(dur),
                )
            },
        );
        self.refresh_stats_of(on);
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
            StatDelta {
                move_speed_pct: POISON_STING_SLOW[usize::from(level)],
                ..StatDelta::ZERO
            },
        );
        let duration = if self.is_hero(on) {
            POISON_STING_HERO_TICKS
        } else {
            POISON_STING_CREEP_TICKS
        };
        self.apply_ability_mod(
            on,
            debuff,
            Some(by),
            AbilityId::SPAWN_SPIDERLINGS,
            Some(duration),
        );
        self.refresh_stats_of(on);
    }

    pub(crate) fn on_unit_death_broodmother(&mut self, fallen: Entity, killer: Option<Entity>) {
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
                    && !crate::game::modifier_suppressed_by_immunity(
                        held,
                        crate::game::has_debuff_immunity(mods),
                    )
            })
        })
    }

    fn spawn_spiderlings_on_death(&mut self, fallen: Entity, pos: Vec2) -> bool {
        let Some(mark) = self
            .broodmother
            .spiderling_marks
            .iter()
            .copied()
            .find(|mark| {
                mark.victim == fallen
                    && self.entities.contains(mark.owner)
                    && self.active_mark(fallen, mark.owner, EffectId::SPAWN_SPIDERLINGS)
            })
        else {
            return false;
        };
        let payload = mark.payload;
        let level = usize::from(payload.level);
        for index in 0..i32::from(payload.count) {
            let offset = (index - i32::from(payload.count) / 2) * 35;
            let at = clamp_to_map(Vec2 {
                x: pos.x + rules::units(offset),
                y: pos.y + rules::units(if index % 2 == 0 { 25 } else { -25 }),
            });
            let spider = self.spawn_timed_summon(
                mark.owner,
                AbilityId::SPAWN_SPIDERLINGS,
                &SPIDERLING_UNITS[level],
                at,
                payload.summon_ticks,
                None,
                MAX_SPIDERS_PER_OWNER,
            );
            self.broodmother.spiderlings.push(Spiderling {
                unit: spider,
                owner: mark.owner,
                level: payload.level,
            });
            if payload.health_bonus > 0 {
                self.stat_bonus.insert(
                    spider,
                    StatBonus {
                        max_hp: payload.health_bonus,
                        damage: 0,
                    },
                );
                self.refresh_stats_of(spider);
                self.fill_pools(spider);
            }
        }
        true
    }

    fn spawn_spiderite_on_death(&mut self, fallen: Entity, pos: Vec2) {
        let Some(owner) = self.modifiers.get(fallen).and_then(|mods| {
            mods.active().filter_map(|held| held.source).find(|&owner| {
                self.entities.contains(owner)
                    && self.active_mark(fallen, owner, EffectId::SPAWN_SPIDERITE_DEBUFF)
            })
        }) else {
            return;
        };
        self.spawn_timed_summon(
            owner,
            AbilityId::SPAWN_SPIDERLINGS,
            &SPIDERITE_UNIT,
            clamp_to_map(pos),
            SPIDERITE_DURATION_TICKS,
            None,
            MAX_SPIDERS_PER_OWNER,
        );
    }

    fn trigger_spiders_milk(&mut self, killer: Entity, fallen: Entity, pos: Vec2) {
        let holder = self.controlling_hero(killer).unwrap_or(killer);
        if !self.alive(holder)
            || self.broken(holder)
            || self.wears_illusion(holder)
            || !self.foes(holder, fallen)
            || self.carried_level(holder, AbilityId::SPIDERS_MILK) == 0
            || !self.controls_unit(holder, killer)
        {
            return;
        }
        let data = &BROODMOTHER_SPIDERS_MILK;
        let radius = self.ab_int(holder, data, "kill_heal_aoe", 0);
        let killer_near = killer == holder
            || self
                .pos(holder)
                .zip(self.pos(killer))
                .is_some_and(|(at, killer_pos)| {
                    at.within(killer_pos, self.widened_of(holder, radius))
                });
        if !killer_near {
            return;
        }
        let hp = self.stats.get(fallen).map_or(0, |s| s.max_hp.to_int());
        let tenths = self.ab_val(holder, data, "kill_heal_heroes", 0).0 / 100;
        let keep = if self.is_hero(fallen) {
            100
        } else {
            100 - self.ab_int(holder, data, "kill_creeps_penalty", 0)
        };
        let amount = (i64::from(hp) * i64::from(tenths) * i64::from(keep) / 100_000) as i32;
        let duration = self.ab_ticks(holder, data, "kill_heal_duration", 0);
        let interval = self.ab_ticks(holder, data, "tick_rate", 0) as u16;
        if amount == 0 {
            return;
        }
        for unit in self.allies_in_radius(holder, pos, radius, true) {
            if self.controls_unit(holder, unit) {
                self.apply_ability_mod(
                    unit,
                    ModifierKind::Periodic {
                        effect: EffectId::SPIDERS_MILK_HEAL,
                        dispel: Dispel::No,
                        interval_ticks: interval,
                        amount,
                        kind: DamageKind::Magical,
                        is_heal: true,
                        lethal: false,
                        since: self.tick,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                    },
                    Some(holder),
                    AbilityId::SPIDERS_MILK,
                    Some(duration),
                );
            }
        }
    }

    fn spend_brood_charge(
        &mut self,
        unit: Entity,
        ability: AbilityId,
        max_c: u8,
        restore: u16,
    ) -> Option<u32> {
        let pos = self
            .broodmother
            .charges
            .iter()
            .position(|c| c.unit == unit && c.ability == ability)
            .unwrap_or_else(|| {
                self.broodmother.charges.push(BroodChargeSlot {
                    unit,
                    ability,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.broodmother.charges.len() - 1
            });
        let entry = &mut self.broodmother.charges[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 {
            entry.restore_ticks = restore;
        }
        if entry.charges > 0 {
            Some(0)
        } else {
            Some(u32::from(entry.restore_ticks))
        }
    }

    /// Refreshes Spin Web and Spinner's Snare ability charges to full (called by `refresh_cooldowns`).
    pub(crate) fn refresh_broodmother_charges(&mut self, unit: Entity) {
        let web_lvl = self.carried_level(unit, AbilityId::SPIN_WEB);
        let max_webs = if web_lvl > 0 {
            self.ab_int(
                unit,
                &BROODMOTHER_SPIN_WEB,
                "AbilityCharges",
                usize::from(web_lvl - 1),
            )
            .clamp(0, i32::from(u8::MAX)) as u8
        } else {
            0
        };
        let max_snares = if self.carried_level(unit, AbilityId::STICKY_SNARE) > 0 {
            self.ab_int(unit, &BROODMOTHER_STICKY_SNARE, "AbilityCharges", 0)
                .clamp(0, i32::from(u8::MAX)) as u8
        } else {
            0
        };
        for entry in &mut self.broodmother.charges {
            if entry.unit == unit {
                entry.charges = match entry.ability {
                    AbilityId::SPIN_WEB => max_webs,
                    AbilityId::STICKY_SNARE => max_snares,
                    _ => entry.charges,
                };
                entry.restore_ticks = 0;
            }
        }
    }

    /// Per-tick pass for Broodmother: charge restoration, Spin Web buff updates,
    /// Insatiable Hunger Shard ramp & spider aura, and Spinner's Snare tripwires.
    pub(crate) fn tick_broodmother(&mut self) {
        self.tick_brood_charges();
        self.tick_spin_webs();
        self.expire_spiderling_marks();
        self.tick_insatiable_hunger();
        self.tick_sticky_snares();
    }

    fn tick_brood_charges(&mut self) {
        let mut charges = std::mem::take(&mut self.broodmother.charges);
        charges.retain_mut(|entry| {
            let level = self.carried_level(entry.unit, entry.ability);
            if level == 0 {
                // An inactive upgrade retains its spent charges and cooldown.
                return self.has_ability_slot(entry.unit, entry.ability);
            }
            let index = usize::from(level - 1);
            let data = if entry.ability == AbilityId::SPIN_WEB {
                &BROODMOTHER_SPIN_WEB
            } else {
                &BROODMOTHER_STICKY_SNARE
            };
            let max_charges = self.ab_int(entry.unit, data, "AbilityCharges", index) as u8;
            if entry.charges >= max_charges {
                entry.restore_ticks = 0;
            } else if entry.restore_ticks > 1 {
                entry.restore_ticks -= 1;
            } else {
                entry.charges += 1;
                entry.restore_ticks = if entry.charges < max_charges {
                    self.ab_ticks(entry.unit, data, "AbilityChargeRestoreTime", index) as u16
                } else {
                    0
                };
            }
            true
        });
        self.broodmother.charges = charges;
    }

    fn expire_spiderling_marks(&mut self) {
        let modifiers = &self.modifiers;
        self.broodmother.spiderling_marks.retain(|mark| {
            modifiers.get(mark.victim).is_some_and(|mods| {
                mods.active().any(|held| {
                    held.source == Some(mark.owner)
                        && held.kind.effect_id() == EffectId::SPAWN_SPIDERLINGS
                })
            })
        });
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
        let base_ms = self.ab_int(owner, &BROODMOTHER_SPIN_WEB, "bonus_movespeed", idx);
        let regen = self.ab_int(owner, &BROODMOTHER_SPIN_WEB, "health_regen", idx);
        let break_cap = self.ab_int(owner, &BROODMOTHER_SPIN_WEB, "break_move_cap", idx) > 0;
        let mut flags = ModFlags::FREE_PATHING.and(ModFlags::PHASED);
        if break_cap {
            flags = flags.and(ModFlags::UNBOUNDED_SPEED);
        }
        self.apply_ability_mod(
            unit,
            ModifierKind::StatMod {
                effect: EffectId::SPIN_WEB,
                dispel: Dispel::No,
                delta: StatDelta {
                    move_speed_pct: base_ms as i16,
                    hp_regen_tenths: (regen * 10) as i16,
                    ..StatDelta::ZERO
                },
                flags,
                stackable: false,
            },
            Some(owner),
            AbilityId::SPIN_WEB,
            Some(2),
        );
        self.refresh_stats_of(unit);
    }

    fn tick_insatiable_hunger(&mut self) {
        let mut hungers = std::mem::take(&mut self.broodmother.active_hungers);
        hungers.retain(|&clock| self.advance_hunger(clock));
        self.broodmother.active_hungers = hungers;
    }

    fn advance_hunger(&mut self, clock: HungerClock) -> bool {
        let caster = clock.caster;
        let level = usize::from(clock.level);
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
        let ModifierKind::StatMod { delta, .. } = held.kind else {
            return false;
        };
        let data = &BROODMOTHER_INSATIABLE_HUNGER;
        let interval = self.ab_ticks(caster, data, "shard_damage_tick_interval", level);
        let step = self.ab_int(caster, data, "shard_damage_per_tick", level) as i16;
        if interval > 0
            && self.tick > clock.started
            && (self.tick - clock.started).is_multiple_of(interval)
            && let Some(mods) = self.modifiers.get_mut(caster)
        {
            let damage_pct = delta.damage_pct.saturating_add(step);
            mods.put(Modifier {
                kind: hunger_kind(damage_pct),
                ..held
            });
            self.refresh_stats_of(caster);
        }
        self.share_hunger_with_spiders(caster, level, held.cached_radius.unwrap_or(0));
        true
    }

    fn share_hunger_with_spiders(&mut self, caster: Entity, level: usize, lifesteal: i32) {
        let Some(pos) = self.pos(caster) else { return };
        let radius = self.ab_int(caster, &BROODMOTHER_INSATIABLE_HUNGER, "aura_radius", level);
        let units: Vec<_> = self
            .broodmother
            .spiderlings
            .iter()
            .filter_map(|&Spiderling { unit, owner, .. }| {
                (owner == caster
                    && self.alive(unit)
                    && self
                        .pos(unit)
                        .is_some_and(|at| at.within(pos, self.widened_of(caster, radius))))
                .then_some(unit)
            })
            .collect();
        for unit in units {
            self.put_modifier(unit, hunger_modifier(caster, 0, lifesteal, 2));
            self.refresh_stats_of(unit);
        }
    }

    fn tick_sticky_snares(&mut self) {
        let mut snares = std::mem::take(&mut self.broodmother.snares);
        snares.retain_mut(|snare| {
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
        self.broodmother.snares = snares;
    }

    fn catch_snare_victims(&mut self, snare: &mut StickySnareWire) {
        let radius = i64::from(rules::units(SNARE_TRIGGER_RADIUS).raw).pow(2);
        let victims: Vec<_> = self
            .seats
            .iter()
            .filter_map(|seat| seat.unit)
            .filter(|&unit| {
                self.team.get(unit) != Some(&snare.team)
                    && !self.is_spell_blocked(unit, true)
                    && !snare.caught.contains(&unit)
                    && self
                        .pos(unit)
                        .is_some_and(|at| segment_distance_squared(at, snare.a, snare.b) <= radius)
            })
            .collect();
        for victim in victims {
            if snare.closing_at.is_none() {
                snare.closing_at = Some(self.tick + rules::TICKS_PER_SECOND * 2);
            }
            snare.caught.push(victim);
            self.apply_snare(snare, victim);
        }
    }

    fn apply_snare(&mut self, snare: &StickySnareWire, victim: Entity) {
        self.apply_ability_mod(
            victim,
            ModifierKind::Periodic {
                effect: EffectId::STICKY_SNARE_ROOT,
                dispel: Dispel::Basic,
                interval_ticks: rules::TICKS_PER_SECOND as u16,
                amount: snare.dps,
                kind: DamageKind::Magical,
                is_heal: false,
                lethal: true,
                since: self.tick,
                delta: StatDelta::ZERO,
                flags: ModFlags::ROOTED,
            },
            Some(snare.owner),
            AbilityId::STICKY_SNARE,
            Some(snare.root_ticks),
        );
        self.refresh_stats_of(victim);
    }

    pub(crate) fn sticky_snare_sights(
        &self,
    ) -> impl Iterator<Item = (Team, Vec2, i32, i32, bool)> + '_ {
        self.seats
            .iter()
            .filter_map(|seat| seat.unit)
            .filter_map(|unit| {
                let mods = self.modifiers.get(unit)?;
                let held = mods.active().find(|held| {
                    held.kind.effect_id() == EffectId::STICKY_SNARE_ROOT
                        && !crate::game::modifier_suppressed_by_immunity(
                            held,
                            crate::game::has_debuff_immunity(mods),
                        )
                })?;
                Some((*self.team.get(held.source?)?, self.pos(unit)?, 80, 80, true))
            })
    }

    /// Cleans Broodmother runtime state on `ResetHero` / despawn.
    pub(crate) fn clear_broodmother_state(&mut self, entity: Entity, full: bool) {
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
            self.broodmother
                .charges
                .retain(|charge| charge.unit != entity);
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
            self.remove_modifiers_where(unit, crate::game::RemovalReason::Teardown, |held| {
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

fn brood_debuff(effect: EffectId, delta: StatDelta) -> ModifierKind {
    ModifierKind::StatMod {
        effect,
        dispel: Dispel::Basic,
        delta,
        flags: ModFlags::NONE,
        stackable: false,
    }
}

fn hunger_kind(damage_pct: i16) -> ModifierKind {
    ModifierKind::StatMod {
        effect: EffectId::INSATIABLE_HUNGER,
        dispel: Dispel::No,
        delta: StatDelta {
            damage_pct,
            ..StatDelta::ZERO
        },
        flags: ModFlags::NONE,
        stackable: false,
    }
}

fn hunger_modifier(owner: Entity, damage_pct: i16, lifesteal: i32, duration: u32) -> Modifier {
    Modifier {
        cached_radius: Some(lifesteal),
        ..Modifier::new(
            hunger_kind(damage_pct),
            Some(owner),
            Some(Inflictor::Ability(AbilityId::INSATIABLE_HUNGER)),
            Some(duration),
        )
    }
}

pub(super) fn apply_broodmother_stats<'a>(
    now: &mut Stats,
    active: impl Iterator<Item = &'a Modifier>,
    book: Option<&crate::game::AbilityBook>,
) {
    for held in active {
        match held.kind {
            ModifierKind::StatMod {
                effect: EffectId::SPIN_WEB,
                ..
            } => {
                let turn_rate = BROODMOTHER_SPIN_WEB.value("bonus_turn_rate").at(0);
                now.turn_rate = now
                    .turn_rate
                    .saturating_add(bota_core::turn_rate_brads(turn_rate));
            }
            ModifierKind::StatMod {
                effect: EffectId::INSATIABLE_HUNGER,
                ..
            } => {
                now.lifesteal_pct += held.cached_radius.unwrap_or(0);
                if let Some(book) = book
                    && book
                        .slots
                        .iter()
                        .any(|slot| slot.id == AbilityId::INSATIABLE_HUNGER && slot.level > 0)
                {
                    let bat = book
                        .talented(BROODMOTHER_INSATIABLE_HUNGER.value("bat_bonus"), 0)
                        .0
                        .max(0) as u32;
                    now.attack_time = now.attack_time.saturating_sub(bat).max(100);
                }
            }
            _ => {}
        }
    }
}

impl BroodmotherState {
    pub(super) fn mark_spiderling_victim(
        &self,
        blow: Hit,
        stats: &Stats,
        kind: Option<UnitKind>,
        enemy: bool,
        modifiers: &mut Table<Modifiers>,
    ) {
        if !blow.attack
            || blow.reflected
            || !enemy
            || kind.is_none_or(|kind| bota_core::kind_def(kind).structure || kind == UnitKind::Ward)
        {
            return;
        }
        let Some(source) = blow.source else { return };
        let Some(spider) = self.spiderlings.iter().find(|spider| spider.unit == source) else {
            return;
        };
        if modifiers.get(source).is_some_and(|mods| {
            mods.active().any(|held| {
                held.kind.breaks()
                    && !crate::game::modifier_suppressed_by_immunity(
                        held,
                        crate::game::has_debuff_immunity(mods),
                    )
            })
        }) {
            return;
        }
        if let Some(mods) = modifiers.get_mut(blow.target) {
            let kind = brood_debuff(EffectId::SPAWN_SPIDERITE_DEBUFF, StatDelta::ZERO);
            let duration =
                super::modifiers::resisted_with_amp(Some(stats), kind, SPIDERITE_DEBUFF_TICKS, 0);
            mods.put(Modifier::new(
                kind,
                Some(spider.owner),
                Some(Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS)),
                Some(duration),
            ));
        }
    }
}
