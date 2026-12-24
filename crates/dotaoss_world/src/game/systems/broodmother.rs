//! Broodmother (`npc_dota_hero_broodmother`) abilities: Insatiable Hunger, Spin Web,
//! Incapacitating Bite, Spinner's Snare (Scepter), Spider's Milk (innate), and Spawn Spiderlings.

use dotaoss_core::heroes::broodmother::{SPIDERLING_UNITS, WEB_UNIT};
use dotaoss_core::{
    Laying, ModFlags, ModifierKind, StatDelta, clamp_to_map, percent_to_bp, rules,
    segment_distance_squared,
};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Inflictor, Period, Target, Team, UnitKind, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::{Specimen, StateHash};
use crate::game::{
    CooldownAdjust, Entity, Hit, Modifier, ModifierRuntime, StatBonus, Stats, TrackingPayload,
    TrackingProjectile, World,
};
use dotaoss_core::heroes::broodmother::data::{
    BROODMOTHER_INCAPACITATING_BITE_V, BROODMOTHER_INSATIABLE_HUNGER_V, BROODMOTHER_POISON_STING_V,
    BROODMOTHER_SPAWN_SPIDERITE_V, BROODMOTHER_SPAWN_SPIDERLINGS_V, BROODMOTHER_SPIDERS_MILK_V,
    BROODMOTHER_SPIN_WEB_V, BROODMOTHER_STICKY_SNARE_V,
};

/// Hard per-owner cap on Spin Web zones.
const MAX_WEBS_PER_OWNER: usize = 9;

/// Hard per-owner cap on Spinner's Snare tripwires.
const MAX_SNARES_PER_OWNER: usize = 5;

/// Proximity threshold (world units) for an enemy hero triggering a Spinner's Snare tripwire.
const SNARE_TRIGGER_RADIUS: i32 = 80;

/// A permanent Spin Web zone placed by Broodmother.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpinWebZone {
    pub entity: Entity,
    destroyed: bool,
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
}

/// A Spinner's Snare tripwire line placed by Broodmother (Scepter).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiderlingPayload {
    pub level: u8,
    damage: i32,
    reflected: bool,
    count: u8,
    summon_ticks: u32,
    health_bonus: i32,
    mark_ticks: u32,
    slow_ticks: u32,
    slow_pct: i16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpiderlingMark {
    victim: Entity,
    owner: Entity,
    payload: SpiderlingPayload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HungerClock {
    pub caster: Entity,
    level: u8,
    started: u32,
    /// The tick its aura goes out. What it put on lingers past that as any aura's does.
    ends_at: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Spiderling {
    unit: Entity,
    owner: Entity,
    level: u8,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x47)]
pub struct BroodmotherState {
    #[cfg(test)]
    pub charges: Vec<u8>,
    pub webs: Vec<SpinWebZone>,
    pub snares: Vec<StickySnareWire>,
    pub active_hungers: Vec<HungerClock>,
    pub spiderling_marks: Vec<SpiderlingMark>,
    pub spiderlings: Vec<Spiderling>,
}

impl World {
    pub(crate) fn cast_insatiable_hunger(&mut self, caster: Entity, level: usize) -> bool {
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
        true
    }

    pub(super) fn touches_spin_web(&self, caster: Entity, at: Vec2) -> bool {
        let level = self
            .carried_level(caster, AbilityId::SPIN_WEB)
            .saturating_sub(1);
        let radius = self.lv_aoe(caster, &BROODMOTHER_SPIN_WEB_V.radius, usize::from(level));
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

    pub(crate) fn snare_touches_spin_web(&self, caster: Entity, start: Vec2, end: Vec2) -> bool {
        self.broodmother.webs.iter().any(|web| {
            web.owner == caster
                && !web.destroyed
                && segment_distance_squared(web.center, start, end)
                    <= i64::from(rules::units(web.radius).raw).pow(2)
        })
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
    pub(crate) fn cast_sticky_snare(
        &mut self,
        caster: Entity,
        _level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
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
        let data = &BROODMOTHER_SPAWN_SPIDERLINGS_V;
        let speed = self.lv_int(caster, &data.projectile_speed, level).max(1);
        let payload = SpiderlingPayload {
            level: level.min(2) as u8,
            damage: self.lv_int(caster, &data.damage, level),
            reflected: self.item_wave_c.reflecting,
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
        self.apply_ability_stat_mod(
            victim,
            ModifierKind::stat_mod(
                EffectId::SPAWN_SPIDERLINGS_SLOW,
                StatDelta {
                    move_speed_bp: percent_to_bp(-payload.slow_pct),
                    ..StatDelta::ZERO
                },
                ModFlags::NONE,
            ),
            Some(owner),
            AbilityId::SPAWN_SPIDERLINGS,
            Some(payload.slow_ticks),
        );
        let mut hit = Hit::spell_damage(
            Some(owner),
            Some(Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS)),
            victim,
            payload.damage,
            DamageKind::Magical,
        );
        hit.reflected = payload.reflected;
        self.hits.push_back(hit);
    }

    pub(crate) fn on_attack_landed_broodmother(&mut self, by: Entity, on: Entity) {
        if !self.alive(on) || !self.foes(by, on) || self.structure(on) || self.wears_illusion(by) {
            return;
        }
        if self.passive_active(by, AbilityId::INCAPACITATING_BITE) {
            self.apply_incapacitating_bite(by, on);
        }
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
                    .and_then(|held| self.modifiers.cached_radius(held))
            })
            .unwrap_or(0)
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
        self.apply_ability_stat_mod(
            on,
            debuff,
            Some(by),
            AbilityId::SPAWN_SPIDERLINGS,
            Some(duration),
        );
    }

    #[inline(never)]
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
                0,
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
                        ..Default::default()
                    },
                );
                self.ensure_stats(spider);
                self.fill_pools(spider);
            }
        }
        true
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
        let hp = self.stats.get(fallen).map_or(0, |s| s.max_hp.to_int());
        let tenths = self.lv(holder, &data.kill_heal_heroes, 0).0 / 100;
        let keep = if self.is_hero(fallen) {
            100
        } else {
            100 - self.lv_int(holder, &data.kill_creeps_penalty, 0)
        };
        let amount = (i64::from(hp) * i64::from(tenths) * i64::from(keep) / 100_000) as i32;
        let duration = self.lv_ticks(holder, &data.kill_heal_duration, 0);
        let interval = self.lv_ticks(holder, &data.tick_rate, 0) as u16;
        if amount == 0 {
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
                    ),
                    16,
                );
            }
        }
    }

    /// Per-tick pass for Broodmother: charge restoration, Spin Web buff updates,
    /// Insatiable Hunger Shard ramp & spider aura, and Spinner's Snare tripwires.
    #[inline(never)]
    pub(crate) fn tick_broodmother(&mut self) {
        self.tick_spin_webs();
        self.expire_spiderling_marks();
        self.tick_insatiable_hunger();
        self.tick_sticky_snares();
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
        let break_cap = self.lv_int(owner, &BROODMOTHER_SPIN_WEB_V.break_move_cap, idx) > 0;
        let mut flags = ModFlags::FREE_PATHING;
        if break_cap {
            flags = flags.and(ModFlags::UNBOUNDED_SPEED);
        }
        self.apply_ability_stat_mod(
            unit,
            ModifierKind::stat_mod(
                EffectId::SPIN_WEB,
                self.laid_stat(EffectId::SPIN_WEB, owner, idx).delta,
                flags,
            ),
            Some(owner),
            AbilityId::SPIN_WEB,
            Some(2),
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
        let mut victims = Vec::new();
        for seat in &self.seats {
            self.for_each_seat_body(
                seat.slot,
                seat.unit,
                crate::game::BodyFilter::HEROES,
                |unit| {
                    if !self.wears_illusion(unit)
                        && self.team.get(unit) != Some(&snare.team)
                        && !self.is_spell_blocked(unit, true)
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
        self.apply_ability_stat_mod(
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
            Some(snare.owner),
            AbilityId::STICKY_SNARE,
            Some(snare.root_ticks),
        );
    }

    /// Visits every Sticky Snare root sight without heap allocations.
    pub(crate) fn visit_sticky_snare_sights(
        &self,
        mut visit: impl FnMut(Team, Vec2, i32, i32, bool) -> bool,
    ) -> bool {
        for seat in &self.seats {
            let hit = self.visit_seat_bodies(
                seat.slot,
                seat.unit,
                crate::game::BodyFilter::HEROES,
                |unit| {
                    if self.wears_illusion(unit) {
                        return core::ops::ControlFlow::Continue(());
                    }
                    let Some(mods) = self.modifiers.get(unit) else {
                        return core::ops::ControlFlow::Continue(());
                    };
                    let Some(held) = mods.active().find(|held| {
                        held.kind.effect_id() == EffectId::STICKY_SNARE_ROOT
                            && !crate::game::modifier_suppressed_by_immunity(
                                held,
                                crate::game::has_debuff_immunity(mods),
                            )
                    }) else {
                        return core::ops::ControlFlow::Continue(());
                    };
                    let Some(source) = held.source else {
                        return core::ops::ControlFlow::Continue(());
                    };
                    let (Some(&team), Some(pos)) = (self.team.get(source), self.pos(unit)) else {
                        return core::ops::ControlFlow::Continue(());
                    };
                    if visit(team, pos, 80, 80, true) {
                        core::ops::ControlFlow::Break(())
                    } else {
                        core::ops::ControlFlow::Continue(())
                    }
                },
            );
            if hit.is_break() {
                return true;
            }
        }
        false
    }

    /// Cleans Broodmother runtime state on `ResetHero` / despawn.
    #[inline(never)]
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

fn brood_debuff(effect: EffectId, delta: StatDelta) -> dotaoss_core::DeltaModifier {
    ModifierKind::stat_mod(effect, delta, ModFlags::NONE)
}

fn hunger_kind(damage_bp: i32) -> dotaoss_core::DeltaModifier {
    ModifierKind::stat_mod(
        EffectId::INSATIABLE_HUNGER,
        StatDelta {
            damage_bp,
            ..StatDelta::ZERO
        },
        ModFlags::NONE,
    )
}

fn hunger_modifier(
    owner: Entity,
    damage_bp: i32,
    lifesteal: i32,
    bat_cut_ms: u32,
    duration: u32,
) -> crate::game::ModifierWithExtra {
    Modifier::from_delta(
        hunger_kind(damage_bp),
        Some(owner),
        Some(Inflictor::Ability(AbilityId::INSATIABLE_HUNGER)),
        Some(duration),
    )
    .with_extra(crate::game::ModifierExtra {
        cached_radius: Some(lifesteal),
        runtime: (bat_cut_ms > 0).then_some(ModifierRuntime::AttackTimeCut(bat_cut_ms)),
        ..Default::default()
    })
}

pub(super) fn apply_broodmother_stats<'a>(
    now: &mut Stats,
    bat: &mut super::stats::BatPlan,
    active: impl Iterator<Item = &'a Modifier>,
    book: Option<&crate::game::AbilityBook>,
    table: &crate::game::ModifierTable,
) {
    for held in active {
        match held.kind {
            ModifierKind::StatMod {
                effect: EffectId::SPIN_WEB,
                ..
            } => {
                let turn_rate = BROODMOTHER_SPIN_WEB_V.bonus_turn_rate.at(0);
                now.turn_rate = now
                    .turn_rate
                    .saturating_add(dotaoss_core::turn_rate_brads(turn_rate));
            }
            ModifierKind::StatMod {
                effect: EffectId::INSATIABLE_HUNGER,
                ..
            } => {
                let extra = table.extra(held);
                now.lifesteal_pct += extra.cached_radius.unwrap_or(0);
                let cut = if let Some(ModifierRuntime::AttackTimeCut(cut)) = extra.runtime {
                    cut
                } else if let Some(book) = book
                    && book
                        .slots
                        .iter()
                        .any(|slot| slot.id == AbilityId::INSATIABLE_HUNGER && slot.level > 0)
                {
                    book.lv_talented(&BROODMOTHER_INSATIABLE_HUNGER_V.bat_bonus, 0)
                        .0
                        .max(0) as u32
                } else {
                    0
                };
                if cut > 0 {
                    bat.cut_for_insatiable_hunger(cut);
                }
            }
            _ => {}
        }
    }
}

impl BroodmotherState {
    pub fn is_idle(&self) -> bool {
        let Self {
            webs,
            snares,
            active_hungers,
            spiderling_marks,
            spiderlings,
            ..
        } = self;
        webs.is_empty()
            && snares.is_empty()
            && active_hungers.is_empty()
            && spiderling_marks.is_empty()
            && spiderlings.is_empty()
    }

    pub(super) fn mark_spiderling_victim(
        &self,
        blow: Hit,
        stats: &Stats,
        kind: Option<UnitKind>,
        enemy: bool,
        modifiers: &mut crate::game::ModifierTable,
    ) {
        if !blow.attack
            || blow.reflected
            || !enemy
            || kind
                .is_none_or(|kind| dotaoss_core::kind_def(kind).structure || kind == UnitKind::Ward)
        {
            return;
        }
        let Some(source) = blow.source else { return };
        let Some(spider) = self.spiderlings.iter().find(|spider| spider.unit == source) else {
            return;
        };
        if modifiers.get(source).is_some_and(crate::game::has_break) {
            return;
        }
        if modifiers.contains(blow.target) {
            let kind = brood_debuff(EffectId::SPAWN_SPIDERITE_DEBUFF, StatDelta::ZERO);
            let debuff_ticks =
                dotaoss_core::ticks_of_ms(BROODMOTHER_SPAWN_SPIDERITE_V.buff_duration.first().0);
            let duration =
                super::modifiers::resisted_with_amp(Some(stats), kind.kind, debuff_ticks, 0);
            modifiers.put_raw(
                blow.target,
                Modifier::from_delta(
                    kind,
                    Some(spider.owner),
                    Some(Inflictor::Ability(AbilityId::SPAWN_SPIDERLINGS)),
                    Some(duration),
                ),
            );
        }
    }
}
