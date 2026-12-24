//! Undying (`npc_dota_hero_undying`):
//! - Q — Decay (`undying_decay`)
//! - W — Soul Rip (`undying_soul_rip`)
//! - E — Tombstone (`undying_tombstone`) + Deathlust Zombies
//! - D (Shard) — Undying Bite (`undying_bite`)
//! - Innate — Ceaseless Dirge (`undying_ceaseless_dirge`)
//! - R — Flesh Golem (`undying_flesh_golem`)

use dotaoss_core::heroes::undying::stats::DeathlustForm;
use dotaoss_core::heroes::undying::{TOMBSTONE_UNITS, TOMBSTONE_ZOMBIE_UNIT};
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, QUARTERS_A_PIP, StatDelta,
    UnitTargets, move_towards, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, UnitKind, Vec2,
};

use super::cadence::{beats, period_of};
use crate::engine::Entity;
use crate::game::{
    AreaQuery, Def, Hit, InstantAttackSpec, Landed, Modifier, Pierce, StatBonus, World,
};
use dotaoss_core::heroes::undying::data::{
    UNDYING_BITE_V, UNDYING_CEASELESS_DIRGE_V, UNDYING_DECAY_V, UNDYING_FLESH_GOLEM_V,
    UNDYING_SOUL_RIP_V, UNDYING_TOMBSTONE_V,
};

pub(super) fn apply_bite_attack_form(
    stats: &mut crate::game::Stats,
    modifiers: Option<&crate::game::Modifiers>,
) {
    if stats.projectile_speed.is_some()
        && modifiers.is_some_and(|mods| {
            !crate::game::has_debuff_immunity(mods)
                && mods
                    .active()
                    .any(|held| held.kind.effect_id() == Ef::UNDYING_BITE)
        })
    {
        stats.projectile_speed = None;
        stats.attack_range = Fixed::from_int(150);
    }
}

impl World {
    /// Whether `entity` is an Undying Tombstone summon.
    pub(crate) fn is_tombstone_unit(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(def, _)| TOMBSTONE_UNITS.iter().any(|row| core::ptr::eq(*def, row)))
    }

    /// Whether `entity` is an Undying Tombstone Zombie summon.
    pub(crate) fn is_tombstone_zombie(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d, _)| core::ptr::eq(*d, &TOMBSTONE_ZOMBIE_UNIT))
    }

    /// Q — Decay: AoE Magical damage (2x vs creeps) and temporary Strength steal from enemy heroes.
    pub(crate) fn cast_decay(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, _side)) = self.validate_point_cast(u, Ab::DECAY, target, None) else {
            return false;
        };
        let d = &UNDYING_DECAY_V;
        let radius = self.lv_int(u, &d.radius, lvl);
        let base_dmg = self.lv_int(u, &d.decay_damage, lvl);
        let creep_mult = self.lv_int(u, &d.creep_damage_multiplier, lvl).max(1);
        let dur = self.lv_ticks(u, &d.decay_duration, lvl);
        let enemies = self.enemy_area_targets(u, to, crate::game::Radius::aoe(radius), true);
        let steal = self.laid_stat(Ef::DECAY_DEBUFF, u, lvl).delta;
        let mut victims: u16 = 0;
        for &v in &enemies {
            // Dota 7.42a build 6997: Decay Strength steal pierces Debuff Immunity.
            if self.is_non_illusion_hero(v)
                && !self.blocks_instant_effect(v, true)
                && steal.str_tenths != 0
            {
                self.put_decay_steal(v, u, Ef::DECAY_DEBUFF, steal, dur);
                victims = victims.saturating_add(1);
            }
        }
        if victims > 0 {
            let gain = {
                let values = self.caster_values(u);
                let laying = Laying::new(lvl, &values).with_stacks(victims);
                Self::effect_stat(Ef::DECAY_BUFF, &laying).delta
            };
            self.put_decay_steal(u, u, Ef::DECAY_BUFF, gain, dur);
        }
        for v in enemies {
            let dmg = if self.is_hero(v) {
                base_dmg
            } else {
                base_dmg * creep_mult
            };
            self.push_spell_hit(Some(u), Ab::DECAY, v, dmg, Dk::Magical);
        }
        true
    }

    /// One Decay's Strength steal on `unit`, the change `delta` for `ticks`. Every cast's steal
    /// runs out on its own clock, as each of Dota's Decay instances does: a recast refreshes none
    /// of the earlier ones.
    fn put_decay_steal(
        &mut self,
        unit: Entity,
        undying: Entity,
        effect: Ef,
        delta: StatDelta,
        ticks: u32,
    ) {
        let kind = Mk::stat_mod_stackable(effect, delta, ModFlags::NONE);
        let decay = Some(Inflictor::Ability(Ab::DECAY));
        let steal = Modifier::from_delta(kind, Some(undying), decay, Some(ticks));
        self.put_stat_modifier(unit, steal);
    }

    /// Each independent steal contributes its Strength to one visible Decay counter.
    pub(crate) fn decay_counter_strength(kind: Mk, delta: StatDelta) -> Option<u32> {
        match kind {
            Mk::StatMod {
                effect: Ef::DECAY_BUFF | Ef::DECAY_DEBUFF,
                ..
            } => Some(u32::from(delta.str_tenths.unsigned_abs()) / 10),
            _ => None,
        }
    }

    /// W — Soul Rip: draws non-lethal Magical HP Removal from up to `max_units` units around
    /// the target to heal an allied unit (or restore pip health on Tombstone) or damage an enemy unit.
    pub(crate) fn cast_soul_rip(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        let d = &UNDYING_SOUL_RIP_V;
        let Some(uc) = self.validate_unit_cast(u, Ab::SOUL_RIP, target, None, false) else {
            return false;
        };
        let Some(&t_kind) = self.kind.get(uc.target) else {
            return false;
        };
        let is_ally = self.team.get(uc.target) == Some(&uc.side);
        let is_tomb = self.is_tombstone_unit(uc.target);
        if dotaoss_core::kind_def(t_kind).structure
            || t_kind == UnitKind::Courier
            || (t_kind == UnitKind::Ward && !(is_ally && is_tomb))
        {
            return false;
        }
        if !is_ally
            && !self.resolve_unit_spell_target(
                u,
                uc.target,
                Ab::SOUL_RIP,
                self.item_wave_c.reflecting,
            )
        {
            return true;
        }
        let inf = Inflictor::Ability(Ab::SOUL_RIP);
        let total = self.rip_soul_sources(u, uc.target, uc.side, uc.to, lvl);
        if is_ally && is_tomb {
            let pips = self.lv_int(u, &d.tombstone_heal, lvl).max(0);
            let add = Fixed::from_int(pips * QUARTERS_A_PIP);
            if let (Some(hp), Some(s)) = (self.health.get_mut(uc.target), self.stats.get(uc.target))
            {
                let before = hp.hp;
                hp.hp = (hp.hp + add).min(s.max_hp);
                let healed = (hp.hp - before).to_int();
                if healed > 0 {
                    self.tell_healed((u, inf), uc.target, healed, 0);
                }
            }
        } else if is_ally {
            if total > 0 {
                let healed = super::restoration::heal_from(
                    Some(u),
                    uc.target,
                    Fixed::from_int(total),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                )
                .to_int();
                if healed > 0 {
                    self.tell_healed((u, inf), uc.target, healed, 0);
                }
            }
        } else if total > 0 {
            self.push_spell_hit(Some(u), Ab::SOUL_RIP, uc.target, total, Dk::Magical);
        }
        true
    }

    fn rip_soul_sources(
        &mut self,
        u: Entity,
        target: Entity,
        side: dotaoss_proto::Team,
        center: Vec2,
        lvl: usize,
    ) -> i32 {
        let d = &UNDYING_SOUL_RIP_V;
        let radius = self.ability_reach(u, Ab::SOUL_RIP, self.lv_int(u, &d.radius, lvl));
        let max_units = self.lv_int(u, &d.max_units, lvl).max(0) as usize;
        let dmg_per_unit = self.lv_int(u, &d.damage_per_unit, lvl).max(0);
        if dmg_per_unit == 0 {
            return 0;
        }
        let inf = Inflictor::Ability(Ab::SOUL_RIP);
        let query = AreaQuery::both(side, center, radius, Pierce::Bkb)
            .of_kinds(UnitTargets::HERO.and(UnitTargets::CREEP))
            .seen_by(side);
        let mut total = 0;
        let mut sources = self.area_targets(query);
        sources.retain(|&e| e != target && self.pos(e).is_some_and(|p| center.within(p, radius)));
        for e in sources.into_iter().take(max_units) {
            total += dmg_per_unit;
            // Dota 7.42a (build 7029): rank 4 takes 50 off each, through magic resistance, and no
            // more with spell amplification or under a Veil of Discord.
            self.push_sparing_hit(
                Hit::spell_damage(Some(u), Some(inf), e, dmg_per_unit, Dk::Pure)
                    .with_removal(true)
                    .unamplified(),
            );
        }
        total
    }

    /// E — Tombstone: summons a Tombstone at target point (7.42+: Shard ally-bunker removed).
    pub(crate) fn cast_tombstone(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        let Some((_from, to, _side)) = self.validate_point_cast(u, Ab::TOMBSTONE, target, None)
        else {
            return false;
        };
        self.spawn_tombstone_at(u, lvl, to);
        true
    }

    pub(crate) fn spawn_tombstone_at(&mut self, u: Entity, lvl: usize, at: Vec2) -> Entity {
        let d = &UNDYING_TOMBSTONE_V;
        let dur = self.lv_ticks(u, &d.duration, lvl);
        let hits = self.lv_int(u, &d.tombstone_health, lvl).max(1) as u16;
        let tomb = self.spawn_timed_summon(
            u,
            Ab::TOMBSTONE,
            &TOMBSTONE_UNITS[lvl.min(TOMBSTONE_UNITS.len() - 1)],
            at,
            dur,
            Some(hits),
            4,
        );
        self.spawn_tombstone_zombies(u, tomb, lvl);
        tomb
    }

    pub(crate) fn spawn_tombstone_zombies(&mut self, u: Entity, tomb: Entity, lvl: usize) {
        let Some(center) = self.alive(tomb).then(|| self.pos(tomb)).flatten() else {
            return;
        };
        let Some(side) = self.team.get(u).copied() else {
            return;
        };
        let d = &UNDYING_TOMBSTONE_V;
        let radius = self.lv_int(u, &d.radius, lvl);
        let z_hits = self.lv_int(u, &d.zombie_health, lvl).max(1) as u16;
        let rem = self
            .modifiers
            .get(tomb)
            .and_then(|m| {
                m.active()
                    .find(|h| h.kind == Mk::TimedLife)
                    .and_then(|h| h.ticks_left.get())
            })
            .unwrap_or(450);
        let enemies = self.enemy_area_targets(u, center, crate::game::Radius::aoe(radius), true);
        for v in enemies {
            if self
                .kind
                .get(v)
                .is_some_and(|&k| k == UnitKind::Ward || k == UnitKind::Courier)
            {
                continue;
            }
            if !self.shows(side, v) {
                continue;
            }
            self.spawn_zombie_for_target(u, v, rem, z_hits);
        }
    }

    pub(crate) fn spawn_zombie_for_target(
        &mut self,
        u: Entity,
        target: Entity,
        dur: u32,
        hits: u16,
    ) -> Option<Entity> {
        let at = self.pos(target)?;
        let z = self.spawn_summon_with(
            u,
            Ab::UNDYING_BITE,
            &TOMBSTONE_ZOMBIE_UNIT,
            at,
            dur.max(1),
            Some(hits.max(1)),
            24,
            super::spawn::SummonSpec {
                bound_target: Some(target),
                initial_intent: super::spawn::SummonIntent::Attack {
                    target,
                    last_seen: at,
                },
                ..Default::default()
            },
        );
        let bonus_dmg = self.lv_int(u, &UNDYING_TOMBSTONE_V.zombie_bonus_damage, 0);
        if bonus_dmg > 0 {
            let max_hp = self.stat_bonus.get(z).map_or(0, |b| b.max_hp);
            self.stat_bonus.insert(
                z,
                StatBonus {
                    max_hp,
                    damage: bonus_dmg,
                    ..Default::default()
                },
            );
            self.ensure_stats(z);
        }
        Some(z)
    }

    /// D (Shard) — Undying Bite: lunges toward the target over `lunge_duration`, then turns
    /// bitten heroes into zombies temporarily or converts non-Ancient creeps into zombies.
    pub(crate) fn cast_undying_bite(&mut self, u: Entity, lvl: usize, target: Target) -> bool {
        if !self.has_shard(u) {
            return false;
        }
        let d = &UNDYING_BITE_V;
        let Some(uc) = self.validate_unit_cast(u, Ab::UNDYING_BITE, target, None, false) else {
            return false;
        };
        let dist = self.lv_int(u, &d.lunge_distance, lvl).max(0);
        let to = if dist > 0 {
            dotaoss_core::clamp_to_map(move_towards(uc.from, uc.to, r::units(dist)))
        } else {
            uc.from
        };
        let lunge_ticks = self.lv_ticks(u, &d.lunge_duration, lvl);
        if lunge_ticks == 0 {
            if dist > 0 {
                let landing = self.resolve_landing_for(u, to);
                self.place_unit(u, landing.at, dotaoss_proto::RelocationCause::Forced);
                self.forget_walk(u);
            }
            self.resolve_undying_bite(u, uc.target, lvl);
            return true;
        }
        self.forget_walk(u);
        self.register_owned_record(crate::game::owned_effect_records::UndyingBiteLunge {
            owner: u,
            team: uc.side,
            target: uc.target,
            level: lvl as u8,
            from: uc.from,
            to,
            total_ticks: lunge_ticks.min(u32::from(u16::MAX)) as u16,
            elapsed: 0,
        });
        true
    }

    fn resolve_undying_bite(&mut self, u: Entity, target: Entity, lvl: usize) {
        if !self.alive(u) || !self.alive(target) || self.is_out_of_world(target) {
            return;
        }
        let Some(target_pos) = self.pos(target) else {
            return;
        };
        let d = &UNDYING_BITE_V;
        if !self.is_ancient_or_creep_hero(target)
            && self
                .kind
                .get(target)
                .is_some_and(|&kind| dotaoss_core::kind_def(kind).creep)
            && self.spell_can_hit(Ab::UNDYING_BITE, target)
        {
            let duration = self.lv_ticks(u, &d.creep_zombie_duration, lvl).max(1);
            let hits = self.lv_int(u, &d.zombie_health, lvl).max(1) as u16;
            let z = self.spawn_timed_summon(
                u,
                Ab::UNDYING_BITE,
                &TOMBSTONE_ZOMBIE_UNIT,
                target_pos,
                duration,
                Some(hits),
                24,
            );
            let bonus_dmg = self.lv_int(u, &UNDYING_TOMBSTONE_V.zombie_bonus_damage, 0);
            if bonus_dmg > 0 {
                let max_hp = self.stat_bonus.get(z).map_or(0, |b| b.max_hp);
                self.stat_bonus.insert(
                    z,
                    StatBonus {
                        max_hp,
                        damage: bonus_dmg,
                        ..Default::default()
                    },
                );
                self.ensure_stats(z);
            }
            self.kill_by_hp_removal(u, target);
            return;
        }

        // Flesh Golem's plague amplifies the very bite that brings it.
        if self.has_effect(u, Ef::FLESH_GOLEM) {
            self.lay_flesh_golem_plague(u, target);
        }
        self.perform_instant_attack(InstantAttackSpec {
            inflictor: Some(Inflictor::Ability(Ab::UNDYING_BITE)),
            roll_damage: true,
            bonus_flat_damage: self.lv_int(u, &d.damage, lvl),
            can_miss: false,
            ..InstantAttackSpec::with_procs(u, target)
        });
    }

    /// Heals Undying for what his Bite took and lays its debuff. It makes a ranged hero melee, so it
    /// waits for the bite, which would meet the innate block of melee heroes otherwise.
    #[inline(never)]
    pub(crate) fn on_damage_undying_bite(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.inflictor != Some(Inflictor::Ability(Ab::UNDYING_BITE)) || blow.removal {
                continue;
            }
            let Some(caster) = blow.source else {
                continue;
            };
            if self.alive(blow.target) && self.is_hero(blow.target) {
                self.lay_undying_bite(caster, blow.target);
            }
            if self.alive(caster) {
                let amount = blow.health_lost.min(blow.target_hp_before);
                self.heal_from_ability(caster, caster, Ab::UNDYING_BITE, amount);
            }
        }
    }

    fn lay_undying_bite(&mut self, by: Entity, on: Entity) {
        let lvl = usize::from(self.carried_level(by, Ab::UNDYING_BITE).max(1) - 1);
        let bite = Mk::stat_mod(
            Ef::UNDYING_BITE,
            self.laid_stat(Ef::UNDYING_BITE, by, lvl).delta,
            ModFlags::NONE,
        );
        let duration = self.lv_ticks(by, &UNDYING_BITE_V.zombie_duration, lvl);
        self.apply_ability_stat_mod(on, bite, Some(by), Ab::UNDYING_BITE, Some(duration));
    }

    /// R — Flesh Golem: transforms Undying for 40s, granting percentage Strength, MS, and plague attacks.
    pub(crate) fn cast_flesh_golem(&mut self, u: Entity, lvl: usize) -> bool {
        if !self.alive(u) {
            return false;
        }
        let d = &UNDYING_FLESH_GOLEM_V;
        let dur = self.lv_ticks(u, &d.duration, lvl);
        let buff = Mk::stat_mod(
            Ef::FLESH_GOLEM,
            self.laid_stat(Ef::FLESH_GOLEM, u, lvl).delta,
            ModFlags::NONE,
        );
        self.apply_ability_stat_mod(u, buff, Some(u), Ab::FLESH_GOLEM, Some(dur));
        true
    }

    /// Per-tick Undying update: Undying Bite lunges and periodic Tombstone zombie waves.
    pub(crate) fn tick_undying(&mut self) {
        self.advance_owned_records(
            |world, lunge: &mut crate::game::owned_effect_records::UndyingBiteLunge| {
                if !world.alive(lunge.owner) || world.motion_interrupted_by_cyclone(lunge.owner) {
                    return false;
                }
                lunge.elapsed = lunge.elapsed.saturating_add(1);
                let dur = i64::from(lunge.total_ticks.max(1));
                let age = i64::from(lunge.elapsed.min(lunge.total_ticks));
                let interp = |a: Fixed, b: Fixed| Fixed {
                    raw: (i64::from(a.raw) + (i64::from(b.raw) - i64::from(a.raw)) * age / dur)
                        as i32,
                };
                if lunge.elapsed >= lunge.total_ticks {
                    let landing = world.resolve_landing_for(lunge.owner, lunge.to);
                    world.place_unit(
                        lunge.owner,
                        landing.at,
                        dotaoss_proto::RelocationCause::Forced,
                    );
                    world.forget_walk(lunge.owner);
                    world.resolve_undying_bite(lunge.owner, lunge.target, usize::from(lunge.level));
                    return false;
                }
                let next = Vec2 {
                    x: interp(lunge.from.x, lunge.to.x),
                    y: interp(lunge.from.y, lunge.to.y),
                };
                if let Some(t) = world.transform.get_mut(lunge.owner) {
                    t.step_to(next);
                }
                world.forget_walk(lunge.owner);
                true
            },
        );
        let mut waves = Vec::new();
        for s in &self.timed_summons.0 {
            if s.ability == Ab::TOMBSTONE && self.alive(s.entity) {
                let Some((left, total)) = self.modifiers.get(s.entity).and_then(|m| {
                    m.active()
                        .find(|h| h.kind == Mk::TimedLife)
                        .and_then(|h| h.ticks_left.zip(h.ticks_total))
                }) else {
                    continue;
                };
                let elapsed = total.saturating_sub(left);
                let lvl = usize::from(self.carried_level(s.owner, Ab::TOMBSTONE).max(1) - 1).min(3);
                let interval = self
                    .lv_ticks(s.owner, &UNDYING_TOMBSTONE_V.zombie_interval, lvl)
                    .max(1);
                if elapsed > 0 && beats(elapsed, period_of(interval)) {
                    waves.push((s.owner, s.entity, lvl));
                }
            }
        }
        for (owner, tomb, lvl) in waves {
            self.spawn_tombstone_zombies(owner, tomb, lvl);
        }
    }

    /// Applies Flesh Golem plague/zombie procs and Tombstone Zombie Deathlust slow/frenzy on attack.
    pub(crate) fn on_attack_landed_undying(&mut self, by: Entity, on: Entity) {
        if !self.alive(on)
            || self.kind.get(on).is_some_and(|&k| {
                dotaoss_core::kind_def(k).structure || k == UnitKind::Ward || k == UnitKind::Courier
            })
        {
            return;
        }
        if !self.wears_illusion(by)
            && self
                .modifiers
                .get(by)
                .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::FLESH_GOLEM))
        {
            self.apply_flesh_golem_attack(by, on);
        }

        if self.is_tombstone_zombie(by) {
            self.add_modifier_stacks(
                on,
                Some(by),
                Some(Inflictor::Ability(Ab::TOMBSTONE)),
                Ef::TOMBSTONE_ZOMBIE_DEATHLUST,
                CoreDispel::Basic,
                1,
                50,
                Self::effect_stat(
                    Ef::TOMBSTONE_ZOMBIE_DEATHLUST,
                    &Laying::unbonused(0).with_form(DeathlustForm::Chill),
                )
                .delta,
                Some(75),
            );
            self.ensure_stats(on);

            let low_hp = self
                .health
                .get(on)
                .zip(self.stats.get(on))
                .is_some_and(|(h, s)| {
                    s.max_hp > Fixed::ZERO
                        && i64::from(h.hp.raw) * 100 < i64::from(s.max_hp.raw) * 40
                });
            if low_hp {
                let owner = self
                    .timed_summons
                    .0
                    .iter()
                    .find(|s| s.entity == by)
                    .map(|s| s.owner);
                let tomb_lvl = owner.map_or(0, |u| {
                    usize::from(self.carried_level(u, Ab::TOMBSTONE).max(1) - 1).min(3)
                });
                let frenzy = Mk::stat_mod(
                    Ef::TOMBSTONE_ZOMBIE_DEATHLUST,
                    Self::effect_stat(
                        Ef::TOMBSTONE_ZOMBIE_DEATHLUST,
                        &Laying::unbonused(tomb_lvl).with_form(DeathlustForm::Frenzy),
                    )
                    .delta,
                    ModFlags::UNDISPELLABLE,
                );
                self.apply_ability_stat_mod(by, frenzy, Some(by), Ab::TOMBSTONE, Some(75));
            }
        }
    }

    fn lay_flesh_golem_plague(&mut self, by: Entity, on: Entity) {
        let lvl = usize::from(self.carried_level(by, Ab::FLESH_GOLEM).max(1) - 1).min(2);
        let d = &UNDYING_FLESH_GOLEM_V;
        let dur = self.lv_ticks(by, &d.slow_duration, lvl);
        let plague = Mk::stat_mod(
            Ef::FLESH_GOLEM_PLAGUE,
            self.laid_stat(Ef::FLESH_GOLEM_PLAGUE, by, lvl).delta,
            ModFlags::NONE,
        );
        self.apply_ability_stat_mod(on, plague, Some(by), Ab::FLESH_GOLEM, Some(dur));
    }

    fn apply_flesh_golem_attack(&mut self, by: Entity, on: Entity) {
        self.lay_flesh_golem_plague(by, on);
        let lvl = usize::from(self.carried_level(by, Ab::FLESH_GOLEM).max(1) - 1).min(2);
        let d = &UNDYING_FLESH_GOLEM_V;
        if self.lv_int(by, &d.spawn_zombie_on_attack, lvl) > 0 {
            let z_dur = self.lv_ticks(by, &d.zombie_duration, lvl).max(30);
            self.spawn_zombie_for_target(by, on, z_dur, 1);
        }
    }

    /// Handles L25 "Tombstone on Death" talent.
    #[inline(never)]
    pub(crate) fn on_death_undying(&mut self, entity: Entity) {
        if self.is_non_illusion_hero(entity)
            && self.carried_level(entity, Ab::TOMBSTONE) > 0
            && self.has_bonus_key(entity, "special_bonus_unique_undying_3")
            && let Some(at) = self.pos(entity)
        {
            let lvl = usize::from(self.carried_level(entity, Ab::TOMBSTONE) - 1).min(3);
            self.spawn_tombstone_at(entity, lvl, at);
        }
    }

    /// Innate Ceaseless Dirge: when off cooldown, triggers rapid fountain respawn on death.
    pub(crate) fn adjust_respawn_ceaseless_dirge(
        &mut self,
        entity: Entity,
        index: usize,
        wait: u32,
    ) -> (u32, bool) {
        if self.carried_level(entity, Ab::CEASELESS_DIRGE) == 0 || self.wears_illusion(entity) {
            return (wait, false);
        }
        let ready = self.abilities.get(entity).is_some_and(|b| {
            b.slots
                .iter()
                .any(|s| s.id == Ab::CEASELESS_DIRGE && s.level > 0 && s.cooldown == 0)
        });
        if !ready {
            return (wait, false);
        }
        // Ceaseless Dirge takes no cooldown reduction: its authored wait, whatever the rate.
        let cd = if self.wtf {
            0
        } else {
            dotaoss_core::ability_cooldown(Ab::CEASELESS_DIRGE, 1)
        };
        if let Some(b) = self.abilities.get_mut(entity)
            && let Some(slot) = b.slots.iter_mut().find(|s| s.id == Ab::CEASELESS_DIRGE)
        {
            slot.cooldown = cd;
        }
        let delay = self
            .lv_ticks(entity, &UNDYING_CEASELESS_DIRGE_V.respawn_delay, 0)
            .max(1);
        self.seats[index].respawn_spot.at = None;
        (wait.min(delay), true)
    }

    /// Whether `seat` is dead and awaiting Undying's Ceaseless Dirge 2.0s auto-respawn
    /// (`ECON-08`: blocks `Order::Buyback`).
    pub(crate) fn has_ceaseless_dirge_pending(&self, seat: &crate::game::Seat) -> bool {
        seat.dead()
            && seat.unit.is_some_and(|hero| {
                self.modifiers.get(hero).is_some_and(|m| {
                    m.active()
                        .any(|h| h.kind.effect_id() == Ef::CEASELESS_DIRGE_BUFF)
                })
            })
    }

    /// Marks a dead hero (after `lay_hero_down`) as respawning via Ceaseless Dirge.
    pub(crate) fn mark_ceaseless_dirge_pending(&mut self, entity: Entity, wait: u32) {
        let delay = self
            .lv_ticks(entity, &UNDYING_CEASELESS_DIRGE_V.respawn_delay, 0)
            .max(60);
        let buff = Mk::Marker {
            effect: Ef::CEASELESS_DIRGE_BUFF,
        };
        self.apply_ability_mod(
            entity,
            buff,
            Some(entity),
            Ab::CEASELESS_DIRGE,
            Some(wait.saturating_add(delay)),
        );
    }

    /// Refreshes `Ef::CEASELESS_DIRGE_BUFF` to exact `respawn_delay` (`2.0s = 60 ticks`) on respawn
    /// ONLY when the respawn was triggered by Ceaseless Dirge.
    pub(crate) fn on_hero_respawn_undying(&mut self, index: usize) {
        let Some(hero) = self.seats.get(index).and_then(|s| s.unit) else {
            return;
        };
        if !self.alive(hero) {
            return;
        }
        let pending = self.modifiers.get(hero).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == Ef::CEASELESS_DIRGE_BUFF)
        });
        if !pending {
            return;
        }
        let dur = self
            .lv_ticks(hero, &UNDYING_CEASELESS_DIRGE_V.respawn_delay, 0)
            .max(60);
        let buff = Mk::Marker {
            effect: Ef::CEASELESS_DIRGE_BUFF,
        };
        self.apply_ability_stat_mod(hero, buff, Some(hero), Ab::CEASELESS_DIRGE, Some(dur));
    }
}
