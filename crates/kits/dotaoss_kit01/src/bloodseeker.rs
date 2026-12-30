use dotaoss_core::heroes::bloodseeker::BLOODRAGE_DRAIN_INTERVAL_MS;
use dotaoss_core::heroes::bloodseeker::data::{
    BLOODSEEKER_BLOOD_BATH_V as BLOOD_RITE_V, BLOODSEEKER_BLOODRAGE_V as BLOODRAGE_V,
    BLOODSEEKER_RUPTURE_V as RUPTURE_V, BLOODSEEKER_SANGUIVORE_V as SANGUIVORE_V,
    BLOODSEEKER_THIRST_V as THIRST_V,
};
use dotaoss_core::{Dispel, Laying, ModFlags, ModifierKind as Mk, StatDelta, isqrt64, kind_def};
use dotaoss_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Period, UnitKind, Vec2,
};
use dotaoss_sim::engine::Entity;
use dotaoss_sim::game::carriers::Carrier;
use dotaoss_sim::game::systems::bloodseeker::{RUPTURE_BEAT_TICKS, RUPTURE_MAX_STEP_UNITS};
use dotaoss_sim::game::systems::cadence::beats;
use dotaoss_sim::game::{
    BloodRite, CastCx, CastResult, Hit, MAX_RUPTURES, Modifier, ModifierExtra, RemovalReason,
    RuptureTrack, WENT_OFF, World, retain_state,
};

#[dotaoss_derive::kit(BloodseekerKit)]
impl World {
    /// Q — Bloodrage (`bloodseeker_bloodrage`): self-cast Attack Speed + Spell Amp buff
    /// that drains max-HP% per second as unamplified non-lethal HP removal.
    pub fn cast_bloodrage(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        if !self.alive(caster) {
            return None;
        }
        let duration = self.lv_ticks(caster, &BLOODRAGE_V.duration, lvl).max(1);
        let kind = self.laid_mod(Ef::BLOODRAGE, caster, lvl);
        self.lay_stat_mod(caster, kind, caster, Ab::BLOODRAGE, duration);
        WENT_OFF
    }

    /// W — Blood Rite (`bloodseeker_blood_bath`): delayed ground AoE dealing Pure damage
    /// and Silence (blocked by Debuff Immunity).
    pub fn cast_blood_rite(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl) = (cast.caster, cast.level);
        let (_, to, side) = self.point_aimed(cast)?;
        let radius = self.lv_int(caster, &BLOOD_RITE_V.radius, lvl);
        let damage = self.lv_int(caster, &BLOOD_RITE_V.damage, lvl);
        let silence_ticks = self.lv_ticks(caster, &BLOOD_RITE_V.silence_duration, lvl);
        let delay_ticks = self.lv_ticks(caster, &BLOOD_RITE_V.delay, lvl).max(1);

        let vision_radius = self.ability_reach(caster, Ab::BLOOD_RITE, radius).to_int();
        self.add_fow_viewer(side, to, vision_radius, delay_ticks + 1);
        self.register_owned_record(BloodRite {
            owner: caster,
            team: side,
            center: to,
            radius,
            damage,
            silence_ticks,
            remaining_ticks: delay_ticks,
        });
        WENT_OFF
    }

    /// R — Rupture (`bloodseeker_rupture`): pierces Debuff Immunity, Linken's/Lotus blockable,
    /// deals initial current-HP% Pure damage + Pure damage per unit moved (1300u step cap),
    /// and gains 2 charges + reduced cooldown + bonus initial HP% with Aghanim's Scepter.
    pub fn cast_rupture(&mut self, cast: CastCx) -> CastResult {
        let (caster, lvl, target) = (cast.caster, cast.level, cast.target);
        let uc = self.validate_unit_cast(caster, Ab::RUPTURE, target, None, true)?;
        let on = uc.target;
        let adjust = self.consume_ability_charge(caster, Ab::RUPTURE)?;

        // Initial casts already handled Linken's pre-cast and Lotus post-cast in `cast.rs`.
        // Only reflected casts need to check the original caster's Linken's Sphere here.
        if self.is_reflecting_cast()
            && !self.resolve_unit_spell_target(caster, on, Ab::RUPTURE, true)
        {
            return Some(adjust);
        }

        let duration = self.lv_ticks(caster, &RUPTURE_V.duration, lvl).max(1);
        let move_dmg_pct = self
            .lv_int(caster, &RUPTURE_V.movement_damage_pct, lvl)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let hp_pct = self.lv_int(caster, &RUPTURE_V.hp_pct, lvl).max(0);

        let cur_hp = self.health.get(on).map_or(0, |h| h.hp.to_int().max(0));
        let init_dmg = (i64::from(cur_hp) * i64::from(hp_pct) / 100) as i32;
        if init_dmg > 0 {
            let hit = Hit::spell_damage(
                Some(caster),
                dotaoss_core::Credit::Ability(Ab::RUPTURE),
                on,
                init_dmg,
                Dk::Pure,
            )
            .with_pierces_immunity(true);
            self.hits.push_back(hit);
        }

        if self.alive(on) {
            let debuff = Mk::state(Ef::BLOODSEEKER_RUPTURE, ModFlags::NONE);
            self.lay_mod(on, debuff, caster, Ab::RUPTURE, duration);
            let pos = self.pos(on).unwrap_or(Vec2::ZERO);
            self.bloodseeker.ruptures.retain(|r| r.target != on);
            if self.bloodseeker.ruptures.len() >= MAX_RUPTURES {
                self.bloodseeker.ruptures.remove(0);
            }
            let origin = self.running_cast_origin(Some(caster));
            self.bloodseeker.ruptures.push(RuptureTrack {
                caster,
                target: on,
                last_pos: pos,
                move_dmg_pct,
                origin,
                accum_milli: 0,
                beat_in: RUPTURE_BEAT_TICKS,
            });
        }
        Some(adjust)
    }

    /// Attack-landed hook for Bloodrage Aghanim's Shard: deals `max_health_dmg_pct`% of the
    /// target's max HP as bonus Pure damage (7.42a: no heal on attack).
    pub fn on_attack_landed_bloodseeker(&mut self, by: Entity, on: Entity) {
        if !self.alive(by)
            || !self.alive(on)
            || self.wears_illusion(by)
            || !self.foes(by, on)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || !self.has_effect(by, Ef::BLOODRAGE)
        {
            return;
        }
        let lvl = usize::from(self.carried_level(by, Ab::BLOODRAGE).saturating_sub(1));
        let pct_milli = self.lv(by, &BLOODRAGE_V.max_health_dmg_pct, lvl).0.max(0);
        if pct_milli <= 0 {
            return;
        }
        let target_max_hp = self.stats.get(on).map_or(0, |s| s.max_hp.to_int().max(0));
        let dmg = ((i64::from(target_max_hp) * i64::from(pct_milli)) / 100_000) as i32;
        if dmg <= 0 {
            return;
        }
        let hit = self.attack_bonus(by, Ab::BLOODRAGE, on, dmg, Dk::Pure);
        self.hits.push_back(hit);
    }

    /// Unit-death hook for Sanguivore innate: a heal for the killer, half of it for whoever has
    /// it near an enemy hero's death.
    #[inline(never)]
    pub fn on_unit_death_bloodseeker(&mut self, fallen: Entity, killer: Option<Entity>) {
        if self.kind.get(fallen).is_some_and(|&k| {
            kind_def(k).structure || k == UnitKind::Ward || k == UnitKind::Courier
        }) || self.wears_illusion(fallen)
        {
            return;
        }
        let fallen_max_hp = self
            .stats
            .get(fallen)
            .map_or(Fixed::ZERO, |s| s.max_hp.max(Fixed::ZERO));
        let fallen_is_hero = self.is_non_illusion_hero(fallen);
        let fallen_pos = self.pos(fallen);
        // 1. Sanguivore heal for the killer (full for heroes, reduced by creep_lifesteal_reduction_pct for creeps).
        if let Some(k) = killer
            && k != fallen
            && self.alive(k)
            && self.passive_active(k, Ab::SANGUIVORE)
            && self.has_ability_or_innate(k, Ab::SANGUIVORE)
        {
            let heal_amt = self.sanguivore_heal_amount(k, fallen_max_hp, fallen_is_hero);
            if heal_amt > Fixed::ZERO {
                self.heal_from_ability(k, k, Ab::SANGUIVORE, heal_amt);
            }
        }

        // 2. Nearby enemy hero deaths grant half Sanguivore heal.
        if !fallen_is_hero {
            return;
        }
        let candidates = self.take_entity_snapshot();
        for u in candidates.iter().copied() {
            if killer != Some(u)
                && self.alive(u)
                && self.foes(u, fallen)
                && self.passive_active(u, Ab::SANGUIVORE)
                && self.has_ability_or_innate(u, Ab::SANGUIVORE)
                && let (Some(upos), Some(fpos)) = (self.pos(u), fallen_pos)
            {
                let aoe = self.ability_reach(
                    u,
                    Ab::SANGUIVORE,
                    self.lv_int(u, &SANGUIVORE_V.half_bonus_aoe, 0),
                );
                if upos.within(fpos, aoe) {
                    let half = self
                        .sanguivore_heal_amount(u, fallen_max_hp, true)
                        .mul_ratio(1, 2);
                    if half > Fixed::ZERO {
                        self.heal_from_ability(u, u, Ab::SANGUIVORE, half);
                    }
                }
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    /// `base_heal` plus `heal_hp_pct` of the fallen unit's maximum health, kept fractional as
    /// Dota's heal is.
    fn sanguivore_heal_amount(&self, healer: Entity, fallen_max_hp: Fixed, is_hero: bool) -> Fixed {
        let base = self.lv_int(healer, &SANGUIVORE_V.base_heal, 0);
        let hp_pct_milli = self.lv(healer, &SANGUIVORE_V.heal_hp_pct, 0).0;
        let raw = (Fixed::from_int(base) + fallen_max_hp.mul_ratio(hp_pct_milli, 100_000))
            .max(Fixed::ZERO);
        if is_hero {
            raw
        } else {
            let cut = self
                .lv_int(healer, &SANGUIVORE_V.creep_lifesteal_reduction_pct, 0)
                .clamp(0, 100);
            raw.mul_ratio(100 - cut, 100)
        }
    }

    /// Per-tick Bloodseeker update: drains Bloodrage HP removal, detonates Blood Rites,
    /// tracks Rupture movement damage, ticks Rupture Scepter charges, and updates Thirst.
    #[inline(never)]
    pub fn tick_bloodseeker(&mut self) {
        self.tick_bloodrage_drain();
        self.tick_blood_rites();
        self.tick_ruptures();
        self.tick_thirst();
    }

    /// Unamplified, non-lethal HP removal for units wearing Bloodrage (1.2%/s, 0.5%/s with L15R),
    /// paid in 0.75s beats.
    fn tick_bloodrage_drain(&mut self) {
        let candidates = self.snapshot_carrier(Carrier::Effect(Ef::BLOODRAGE), self.backwards);
        for u in candidates.iter().copied() {
            if !self.alive(u)
                || self
                    .stats
                    .get(u)
                    .is_some_and(|s| s.invulnerable || s.out_of_world)
            {
                continue;
            }
            let Some(elapsed) = self.modifiers.get(u).and_then(|mods| {
                mods.active()
                    .find(|h| h.kind.effect_id() == Ef::BLOODRAGE)
                    .and_then(|h| Some(h.ticks_total.get()?.saturating_sub(h.ticks_left.get()?)))
            }) else {
                continue;
            };
            if elapsed == 0 || !beats(elapsed, Period::of_millis::<BLOODRAGE_DRAIN_INTERVAL_MS>()) {
                continue;
            }
            let lvl = usize::from(self.carried_level(u, Ab::BLOODRAGE).saturating_sub(1));
            let dmg_pct_milli = self.lv(u, &BLOODRAGE_V.damage_pct, lvl).0.max(0);
            if dmg_pct_milli <= 0 {
                continue;
            }
            let max_hp_raw = self.stats.get(u).map_or(0, |s| s.max_hp.raw.max(0));
            let loss_raw = ((i64::from(max_hp_raw)
                * i64::from(dmg_pct_milli)
                * i64::from(BLOODRAGE_DRAIN_INTERVAL_MS))
                / 100_000_000) as i32;
            self.pay_hp_cost(
                u,
                Inflictor::Ability(Ab::BLOODRAGE),
                Fixed { raw: loss_raw },
                true,
            );
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn tick_blood_rites(&mut self) {
        self.advance_owned_records(|world, rite: &mut BloodRite| {
            if rite.remaining_ticks > 1 {
                rite.remaining_ticks -= 1;
                return true;
            }
            world.detonate_blood_rite(rite);
            false
        });
    }

    fn detonate_blood_rite(&mut self, rite: &BloodRite) {
        // Detonate: non-piercing Pure damage + Basic-dispellable Silence.
        for enemy in self.enemy_area_targets(
            rite.owner,
            rite.center,
            dotaoss_sim::game::Radius::aoe(rite.radius),
            false,
        ) {
            if rite.damage > 0 {
                self.push_spell_hit(
                    Some(rite.owner),
                    Ab::BLOOD_RITE,
                    enemy,
                    rite.damage,
                    Dk::Pure,
                );
            }
            if rite.silence_ticks > 0 && self.alive(enemy) {
                let silence = Mk::state(Ef::SILENCED, ModFlags::SILENCED);
                self.lay_stat_mod(
                    enemy,
                    silence,
                    rite.owner,
                    Ab::BLOOD_RITE,
                    rite.silence_ticks,
                );
            }
        }
    }

    fn tick_ruptures(&mut self) {
        retain_state!(self.bloodseeker.ruptures, |tr| {
            if !self.alive(tr.target) || !self.has_effect(tr.target, Ef::BLOODSEEKER_RUPTURE) {
                return false;
            }
            let Some(pos) = self.pos(tr.target) else {
                return false;
            };
            if pos != tr.last_pos {
                let dist_raw = isqrt64(pos.distance_squared(tr.last_pos));
                let dist_units = dist_raw / i64::from(Fixed::ONE.raw);
                if dist_units <= RUPTURE_MAX_STEP_UNITS {
                    // Convert fixed-point displacement to milli-units, then apply movement_damage_pct%.
                    let dist_milli = (dist_raw * 1000) / i64::from(Fixed::ONE.raw);
                    let add_milli = ((dist_milli * i64::from(tr.move_dmg_pct)) / 100)
                        .clamp(0, i64::from(i32::MAX)) as i32;
                    tr.accum_milli = tr.accum_milli.saturating_add(add_milli);
                }
                tr.last_pos = pos;
            }
            if tr.beat_in <= 1 {
                tr.beat_in = RUPTURE_BEAT_TICKS;
                if tr.accum_milli >= 1000 {
                    let dmg = tr.accum_milli / 1000;
                    tr.accum_milli %= 1000;
                    let hit = Hit::spell_damage(
                        Some(tr.caster),
                        dotaoss_core::Credit::Ability(Ab::RUPTURE),
                        tr.target,
                        dmg,
                        Dk::Pure,
                    )
                    .with_origin(tr.origin)
                    .with_pierces_immunity(true);
                    self.hits.push_back(hit);
                }
            } else {
                tr.beat_in -= 1;
            }
            true
        });
    }

    fn tick_thirst(&mut self) {
        let candidates = self.take_entity_snapshot();
        let mut thirst_owners: Vec<(Entity, usize)> = Vec::new();
        for &e in candidates.iter() {
            let lvl = self.carried_level(e, Ab::THIRST);
            if lvl > 0 && self.alive(e) && !self.wears_illusion(e) {
                thirst_owners.push((e, usize::from(lvl - 1)));
            }
        }
        for &unit in candidates.iter() {
            let stale = |held: &Modifier| {
                matches!(
                    held.kind.effect_id(),
                    Ef::BLOODSEEKER_THIRST_SPEED | Ef::BLOODSEEKER_THIRST_VISION
                ) && !thirst_owners
                    .iter()
                    .any(|&(owner, _)| held.source == Some(owner))
            };
            if self.remove_modifiers_where(unit, RemovalReason::Teardown, stale) > 0 {
                self.ensure_stats(unit);
            }
        }
        if thirst_owners.is_empty() {
            self.recycle_entity_snapshot(candidates);
            return;
        }

        for (owner, lvl) in thirst_owners {
            self.refresh_thirst_of(owner, lvl, &candidates);
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn refresh_thirst_of(&mut self, owner: Entity, lvl: usize, candidates: &[Entity]) {
        if !self.passive_active(owner, Ab::THIRST) {
            self.clear_broken_thirst(owner, candidates);
            return;
        }
        let min_pct = i64::from(self.lv_int(owner, &THIRST_V.min_bonus_pct, lvl));
        let max_pct = i64::from(self.lv_int(owner, &THIRST_V.max_bonus_pct, lvl));
        let vis_pct = i64::from(self.lv_int(owner, &THIRST_V.visibility_threshold_pct, lvl));
        let span_pct = (min_pct - max_pct).max(1);
        let mut missing_sum: i64 = 0;

        for &enemy in candidates {
            if !self.alive(enemy) || !self.is_non_illusion_hero(enemy) || !self.foes(owner, enemy) {
                continue;
            }
            let max_hp_raw = self.stats.get(enemy).map_or(0, |s| s.max_hp.raw);
            let cur_hp_raw = self.health.get(enemy).map_or(0, |h| h.hp.raw.max(0));
            let max_hp = max_hp_raw / Fixed::ONE.raw;
            if max_hp <= 0 || max_hp_raw <= 0 {
                continue;
            }
            let cur_hp = cur_hp_raw / Fixed::ONE.raw;
            let hp_pct = i64::from(cur_hp) * 100 / i64::from(max_hp);
            missing_sum += (min_pct - hp_pct).clamp(0, span_pct);
            self.sync_thirst_vision(
                owner,
                enemy,
                i64::from(cur_hp_raw) * 100 <= vis_pct * i64::from(max_hp_raw),
            );
        }

        if missing_sum > 0 {
            self.sync_thirst_speed(owner, lvl, missing_sum.min(i64::from(u16::MAX)) as u16);
        } else {
            self.clear_thirst_speed(owner);
        }
    }

    fn sync_thirst_vision(&mut self, owner: Entity, enemy: Entity, visible: bool) {
        let has_ours = self.modifiers.get(enemy).is_some_and(|mods| {
            mods.active().any(|h| {
                h.kind.effect_id() == Ef::BLOODSEEKER_THIRST_VISION
                    && h.source == Some(owner)
                    && h.ticks_left.get().is_none()
            })
        });
        if visible {
            if !has_ours {
                let vis_mod = Mk::state(Ef::BLOODSEEKER_THIRST_VISION, ModFlags::NONE);
                self.apply_ability_stat_mod(enemy, vis_mod, Some(owner), Ab::THIRST, None);
            }
        } else if self.remove_modifiers_where(enemy, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::BLOODSEEKER_THIRST_VISION && h.source == Some(owner)
        }) > 0
        {
            self.ensure_stats(enemy);
        }
    }

    fn sync_thirst_speed(&mut self, owner: Entity, lvl: usize, stacks: u16) {
        let haste_bp = {
            let values = self.caster_values(owner);
            let laying = Laying::new(lvl, &values).with_stacks(stacks);
            Self::effect_stat(Ef::BLOODSEEKER_THIRST_SPEED, &laying)
                .delta
                .move_speed_bp
        };
        if haste_bp <= 0 {
            self.clear_thirst_speed(owner);
            return;
        }
        let already = self.modifiers.get(owner).is_some_and(|mods| {
            mods.active().any(|h| {
                matches!(
                    h.kind,
                    Mk::Stacks {
                        effect: Ef::BLOODSEEKER_THIRST_SPEED,
                        stacks: cur,
                        ..
                    } if cur == stacks
                ) && h.ticks_left.get().is_none()
                    && self.modifiers.extra(h).move_speed_bp == haste_bp
            })
        });
        if !already {
            let kind = Mk::stacks_mod(
                Ef::BLOODSEEKER_THIRST_SPEED,
                Dispel::No,
                stacks,
                u16::MAX,
                StatDelta::ZERO,
            );
            let held = Modifier::from_delta(
                kind,
                Some(owner),
                Some(Inflictor::Ability(Ab::THIRST)),
                None,
            )
            .with_extra(ModifierExtra {
                move_speed_bp: haste_bp,
                ..Default::default()
            });
            self.put_modifier(owner, held);
            self.ensure_stats(owner);
        }
    }

    fn clear_thirst_speed(&mut self, owner: Entity) {
        if self.remove_effect(owner, RemovalReason::Teardown, Ef::BLOODSEEKER_THIRST_SPEED) > 0 {
            self.ensure_stats(owner);
        }
    }

    fn clear_broken_thirst(&mut self, owner: Entity, candidates: &[Entity]) {
        self.clear_thirst_speed(owner);
        for &enemy in candidates {
            if self.remove_modifiers_where(enemy, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::BLOODSEEKER_THIRST_VISION && h.source == Some(owner)
            }) > 0
            {
                self.ensure_stats(enemy);
            }
        }
    }

    /// Cleans up Bloodseeker runtime state on death, reincarnation, ResetHero, or despawn.
    #[inline(never)]
    pub fn teardown_bloodseeker(&mut self, entity: Entity, full: bool) {
        self.bloodseeker.ruptures.retain(|r| r.target != entity);
        if full {
            self.bloodseeker.ruptures.retain(|r| r.caster != entity);
        }
        let candidates = self.take_entity_snapshot();
        self.clear_broken_thirst(entity, &candidates);
        self.recycle_entity_snapshot(candidates);
    }
}
