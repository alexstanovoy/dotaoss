use dotaoss_core::heroes::undying::data::{
    UNDYING_BITE_V, UNDYING_CEASELESS_DIRGE_V, UNDYING_DECAY_V, UNDYING_FLESH_GOLEM_V,
    UNDYING_SOUL_RIP_V, UNDYING_TOMBSTONE_V,
};
use dotaoss_core::heroes::undying::stats::DeathlustForm;
use dotaoss_core::heroes::undying::{TOMBSTONE_UNITS, TOMBSTONE_ZOMBIE_UNIT};
use dotaoss_core::{
    Dispel as CoreDispel, Laying, ModFlags, ModifierKind as Mk, QUARTERS_A_PIP, StatDelta,
    UnitTargets, move_towards, rules as r,
};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::systems::cadence::{beats, period_of};
use dotaoss_sim::game::{
    AreaQuery, CastCx, CastResult, Def, Hit, InstantAttackSpec, Landed, Modifier, Pierce,
    StatBonus, WENT_OFF, World,
};

#[dotaoss_derive::kit(UndyingKit)]
impl World {
    /// Whether `entity` is an Undying Tombstone summon.
    pub fn is_tombstone_unit(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(def, _)| TOMBSTONE_UNITS.iter().any(|row| core::ptr::eq(*def, row)))
    }

    /// Whether `entity` is an Undying Tombstone Zombie summon.
    pub fn is_tombstone_zombie(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d, _)| core::ptr::eq(*d, &TOMBSTONE_ZOMBIE_UNIT))
    }

    /// Q — Decay: AoE Magical damage (2x vs creeps) and temporary Strength steal from enemy heroes.
    pub fn cast_decay(&mut self, cast: CastCx) -> CastResult {
        let (u, lvl) = (cast.caster, cast.level);
        let (_from, to, _side) = self.point_aimed(cast)?;
        let d = &UNDYING_DECAY_V;
        let radius = self.lv_int(u, &d.radius, lvl);
        let base_dmg = self.lv_int(u, &d.decay_damage, lvl);
        let creep_mult = self.lv_int(u, &d.creep_damage_multiplier, lvl).max(1);
        let dur = self.lv_ticks(u, &d.decay_duration, lvl);
        let enemies = self.enemy_area_targets(u, to, dotaoss_sim::game::Radius::aoe(radius), true);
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
            self.magic_hit(u, Ab::DECAY, v, dmg);
        }
        WENT_OFF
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

    /// W — Soul Rip: draws non-lethal Magical HP Removal from up to `max_units` units around
    /// the target to heal an allied unit (or restore pip health on Tombstone) or damage an enemy unit.
    pub fn cast_soul_rip(&mut self, cast: CastCx) -> CastResult {
        let (u, lvl) = (cast.caster, cast.level);
        let d = &UNDYING_SOUL_RIP_V;
        let uc = self.unit_aimed(cast)?;
        let &t_kind = self.kind.get(uc.target)?;
        let is_ally = self.team.get(uc.target) == Some(&uc.side);
        let is_tomb = self.is_tombstone_unit(uc.target);
        if dotaoss_core::kind_def(t_kind).structure
            || t_kind == UnitKind::Courier
            || (t_kind == UnitKind::Ward && !(is_ally && is_tomb))
        {
            return None;
        }
        let inf = Inflictor::Ability(Ab::SOUL_RIP);
        let total = self.rip_soul_sources(u, uc.target, uc.side, uc.to, lvl);
        if !is_ally
            && !self.resolve_unit_spell_target(
                u,
                uc.target,
                Ab::SOUL_RIP,
                self.is_reflecting_cast(),
            )
        {
            return WENT_OFF;
        }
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
                let healed = dotaoss_sim::game::systems::restoration::heal_from(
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
            self.magic_hit(u, Ab::SOUL_RIP, uc.target, total);
        }
        WENT_OFF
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
                Hit::spell_damage(
                    Some(u),
                    dotaoss_core::Credit::from_inflictor(inf),
                    e,
                    dmg_per_unit,
                    Dk::Pure,
                )
                .with_removal(true)
                .unamplified(),
            );
        }
        total
    }

    /// E — Tombstone: summons a Tombstone at target point (7.42+: Shard ally-bunker removed).
    pub fn cast_tombstone(&mut self, cast: CastCx) -> CastResult {
        let (u, lvl) = (cast.caster, cast.level);
        let (_from, to, _side) = self.point_aimed(cast)?;
        self.spawn_tombstone_at(u, lvl, to);
        WENT_OFF
    }

    pub fn spawn_tombstone_at(&mut self, u: Entity, lvl: usize, at: Vec2) -> Entity {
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

    pub fn spawn_tombstone_zombies(&mut self, u: Entity, tomb: Entity, lvl: usize) {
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
        let enemies =
            self.enemy_area_targets(u, center, dotaoss_sim::game::Radius::aoe(radius), true);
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
            self.spawn_zombie_for_target(u, v, Some(tomb), rem, z_hits);
        }
    }

    pub fn spawn_zombie_for_target(
        &mut self,
        u: Entity,
        target: Entity,
        parent: Option<Entity>,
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
            dotaoss_sim::game::systems::spawn::SummonSpec {
                bound_target: Some(target),
                bound_parent: parent,
                initial_intent: dotaoss_sim::game::systems::spawn::SummonIntent::Attack {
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
    pub fn cast_undying_bite(&mut self, cast: CastCx) -> CastResult {
        let (u, lvl) = (cast.caster, cast.level);
        if !self.has_shard(u) {
            return None;
        }
        let d = &UNDYING_BITE_V;
        let uc = self.unit_aimed(cast)?;
        let dist = self.lv_int(u, &d.lunge_distance, lvl).max(0);
        let to = if dist > 0 {
            dotaoss_core::clamp_to_map(move_towards(uc.from, uc.to, r::units(dist)))
        } else {
            uc.from
        };
        let lunge_ticks = self.lv_ticks(u, &d.lunge_duration, lvl);
        if lunge_ticks == 0 {
            if dist > 0 {
                let landing = self.settle_landing_for(u, to);
                self.place_unit(u, landing.at, dotaoss_proto::RelocationCause::Forced);
                self.forget_walk(u);
            }
            self.resolve_undying_bite(u, uc.target, lvl, uc.to);
            return WENT_OFF;
        }
        self.forget_walk(u);
        self.register_owned_record(dotaoss_sim::game::owned_effect_records::UndyingBiteLunge {
            owner: u,
            team: uc.side,
            target: uc.target,
            level: lvl as u8,
            from: uc.from,
            to,
            target_origin: uc.to,
            total_ticks: lunge_ticks.min(u32::from(u16::MAX)) as u16,
            elapsed: 0,
        });
        WENT_OFF
    }

    fn resolve_undying_bite(&mut self, u: Entity, target: Entity, lvl: usize, target_origin: Vec2) {
        if !self.alive(u) || !self.alive(target) || self.is_out_of_world(target) {
            return;
        }
        let Some(target_pos) = self.pos(target) else {
            return;
        };
        let d = &UNDYING_BITE_V;
        let miss_dist = self.lv_int(u, &d.miss_distance, lvl);
        if miss_dist > 0 && !target_pos.within(target_origin, r::units(miss_dist)) {
            return;
        }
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
            roll_damage: true,
            bonus_flat_damage: self.lv_int(u, &d.damage, lvl),
            can_miss: false,
            ..InstantAttackSpec::with_procs(
                u,
                target,
                dotaoss_core::Credit::Ability(dotaoss_proto::AbilityId::UNDYING_BITE),
            )
        });
    }

    /// Heals Undying for what his Bite took and lays its debuff. It makes a ranged hero melee, so it
    /// waits for the bite, which would meet the innate block of melee heroes otherwise.
    #[inline(never)]
    pub fn on_damage_undying_bite(&mut self, felt: &[Landed]) {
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
        let lvl = dotaoss_core::Rank::learned(self.carried_level(by, Ab::UNDYING_BITE))
            .map_or(0, dotaoss_core::Rank::index);
        let bite = self.laid_mod(Ef::UNDYING_BITE, by, lvl);
        let duration = self.lv_ticks(by, &UNDYING_BITE_V.zombie_duration, lvl);
        self.lay_stat_mod(on, bite, by, Ab::UNDYING_BITE, duration);
    }

    /// R — Flesh Golem: transforms Undying for 40s, granting percentage Strength, MS, and plague attacks.
    pub fn cast_flesh_golem(&mut self, cast: CastCx) -> CastResult {
        let (u, lvl) = (cast.caster, cast.level);
        if !self.alive(u) {
            return None;
        }
        let d = &UNDYING_FLESH_GOLEM_V;
        let dur = self.lv_ticks(u, &d.duration, lvl);
        let buff = self.laid_mod(Ef::FLESH_GOLEM, u, lvl);
        self.lay_stat_mod(u, buff, u, Ab::FLESH_GOLEM, dur);
        WENT_OFF
    }

    /// Per-tick Undying update: Undying Bite lunges and periodic Tombstone zombie waves.
    ///
    /// When `settle_bites` is `false` (`Phase::Effects`), advances each lunge over its exact
    /// `total_ticks` (0.2 s = 6 ticks) and ticks Tombstone zombie waves. When `settle_bites` is
    /// `true` (`Phase::Actions`, right after `run_actions()`), settles lunges two ticks after the
    /// lunge finishes (`UNDYING_BITE_SETTLE_TICKS`) so Blink orders through one tick after the
    /// lunge ends dodge cleanly while damage and silence land two ticks after, matching live Dota 2.
    pub fn tick_undying(&mut self, settle_bites: bool) {
        if settle_bites {
            self.settle_undying_bites();
            return;
        }
        self.advance_undying_bites();
        self.tick_tombstone_waves();
    }

    fn settle_undying_bites(&mut self) {
        let settle_delay = dotaoss_data::measured::UNDYING_BITE_SETTLE_TICKS;
        self.advance_owned_records(
            |world, lunge: &mut dotaoss_sim::game::owned_effect_records::UndyingBiteLunge| {
                if !world.alive(lunge.owner) || world.motion_interrupted_by_cyclone(lunge.owner) {
                    return false;
                }
                if lunge.elapsed < lunge.total_ticks.saturating_add(settle_delay) {
                    return true;
                }
                world.resolve_undying_bite(
                    lunge.owner,
                    lunge.target,
                    usize::from(lunge.level),
                    lunge.target_origin,
                );
                false
            },
        );
    }

    fn advance_undying_bites(&mut self) {
        self.advance_owned_records(
            |world, lunge: &mut dotaoss_sim::game::owned_effect_records::UndyingBiteLunge| {
                if !world.alive(lunge.owner) || world.motion_interrupted_by_cyclone(lunge.owner) {
                    return false;
                }
                lunge.elapsed = lunge.elapsed.saturating_add(1);
                if lunge.elapsed > lunge.total_ticks {
                    return true;
                }
                if lunge.elapsed == lunge.total_ticks {
                    let landing = world.settle_landing_for(lunge.owner, lunge.to);
                    world.place_unit(
                        lunge.owner,
                        landing.at,
                        dotaoss_proto::RelocationCause::Forced,
                    );
                } else {
                    let dur = i64::from(lunge.total_ticks.max(1));
                    let age = i64::from(lunge.elapsed);
                    let interp = |a: Fixed, b: Fixed| Fixed {
                        raw: (i64::from(a.raw) + (i64::from(b.raw) - i64::from(a.raw)) * age / dur)
                            as i32,
                    };
                    let next = Vec2 {
                        x: interp(lunge.from.x, lunge.to.x),
                        y: interp(lunge.from.y, lunge.to.y),
                    };
                    if let Some(t) = world.transform.get_mut(lunge.owner) {
                        t.step_to(next);
                    }
                }
                world.forget_walk(lunge.owner);
                true
            },
        );
    }

    fn tick_tombstone_waves(&mut self) {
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
                let lvl = dotaoss_core::Rank::learned(self.carried_level(s.owner, Ab::TOMBSTONE))
                    .map_or(0, dotaoss_core::Rank::index)
                    .min(3);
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
    pub fn on_attack_landed_undying(&mut self, by: Entity, on: Entity) {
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
                    dotaoss_core::Rank::learned(self.carried_level(u, Ab::TOMBSTONE))
                        .map_or(0, dotaoss_core::Rank::index)
                        .min(3)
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
                self.lay_stat_mod(by, frenzy, by, Ab::TOMBSTONE, 75);
            }
        }
    }

    fn lay_flesh_golem_plague(&mut self, by: Entity, on: Entity) {
        let lvl = dotaoss_core::Rank::learned(self.carried_level(by, Ab::FLESH_GOLEM))
            .map_or(0, dotaoss_core::Rank::index)
            .min(2);
        let d = &UNDYING_FLESH_GOLEM_V;
        let dur = self.lv_ticks(by, &d.slow_duration, lvl);
        let plague = self.laid_mod(Ef::FLESH_GOLEM_PLAGUE, by, lvl);
        self.lay_stat_mod(on, plague, by, Ab::FLESH_GOLEM, dur);
    }

    fn apply_flesh_golem_attack(&mut self, by: Entity, on: Entity) {
        self.lay_flesh_golem_plague(by, on);
        let lvl = dotaoss_core::Rank::learned(self.carried_level(by, Ab::FLESH_GOLEM))
            .map_or(0, dotaoss_core::Rank::index)
            .min(2);
        let d = &UNDYING_FLESH_GOLEM_V;
        if dotaoss_core::Rank::learned(self.carried_level(by, Ab::TOMBSTONE)).is_some()
            && self.lv_int(by, &d.spawn_zombie_on_attack, lvl) > 0
        {
            let z_dur = self.lv_ticks(by, &d.zombie_duration, lvl).max(30);
            self.spawn_zombie_for_target(by, on, None, z_dur, 1);
        }
    }

    /// Handles L25 "Tombstone on Death" talent.
    #[inline(never)]
    pub fn on_death_undying(&mut self, entity: Entity) {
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
    pub fn adjust_respawn_ceaseless_dirge(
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

    /// Marks a dead hero (after `lay_hero_down`) as respawning via Ceaseless Dirge.
    pub fn mark_ceaseless_dirge_pending(&mut self, entity: Entity, wait: u32) {
        let delay = self
            .lv_ticks(entity, &UNDYING_CEASELESS_DIRGE_V.respawn_delay, 0)
            .max(60);
        let buff = Mk::Marker {
            effect: Ef::CEASELESS_DIRGE_BUFF,
        };
        self.lay_mod(
            entity,
            buff,
            entity,
            Ab::CEASELESS_DIRGE,
            wait.saturating_add(delay),
        );
    }

    /// Refreshes `Ef::CEASELESS_DIRGE_BUFF` to exact `respawn_delay` (`2.0s = 60 ticks`) on respawn
    /// ONLY when the respawn was triggered by Ceaseless Dirge.
    pub fn on_hero_respawn_undying(&mut self, index: usize) {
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
        self.lay_stat_mod(hero, buff, hero, Ab::CEASELESS_DIRGE, dur);
    }
}
