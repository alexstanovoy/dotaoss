//! Bloodseeker (`npc_dota_hero_bloodseeker`): Bloodrage, Blood Rite, Thirst,
//! Sanguivore (innate), and Rupture.

use bota_core::heroes::bloodseeker::{
    BLOOD_RITE_DATA, BLOODRAGE_DATA, RUPTURE_DATA, SANGUIVORE_DATA, THIRST_DATA,
};
use bota_core::{Dispel as CoreDispel, ModFlags, ModifierKind as Mk, StatDelta, isqrt64, kind_def};
use bota_proto::{
    AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Inflictor, Target, Team, UnitKind,
    Vec2,
};

use crate::engine::Entity;
use crate::game::carriers::Carrier;
use crate::game::{
    BloodRite, CooldownAdjust, Hit, MAX_BLOOD_RITES, MAX_RUPTURES, MAX_THIRST_LINGERS,
    RemovalReason, RuptureTrack, ThirstLinger, World,
};

/// Maximum single-tick displacement (world units) that deals Rupture movement damage.
/// Teleports and long blinks exceeding 1300 units deal zero damage.
const RUPTURE_MAX_STEP_UNITS: i64 = 1300;

/// Ticks between Rupture movement damage instances (~0.25s at 30 TPS).
const RUPTURE_BEAT_TICKS: u8 = 8;

/// Vision and True Sight radius granted on enemy heroes revealed by Thirst.
const THIRST_VISION_RADIUS: i32 = 200;

impl World {
    /// Q — Bloodrage (`bloodseeker_bloodrage`): self-cast Attack Speed + Spell Amp buff
    /// that drains max-HP% per second as unamplified non-lethal HP removal.
    pub(crate) fn cast_bloodrage(&mut self, caster: Entity, lvl: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let duration = self
            .ab_ticks(caster, BLOODRAGE_DATA, "duration", lvl)
            .max(1);
        let attack_speed = self
            .ab_int(caster, BLOODRAGE_DATA, "attack_speed", lvl)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let spell_amp_pct = self
            .ab_int(caster, BLOODRAGE_DATA, "spell_amp", lvl)
            .clamp(0, i32::from(i16::MAX)) as i16;
        let kind = Mk::StatMod {
            effect: Ef::BLOODRAGE,
            dispel: CoreDispel::Basic,
            stackable: false,
            delta: StatDelta {
                attack_speed,
                spell_amp_pct,
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
        };
        self.apply_ability_mod(caster, kind, Some(caster), Ab::BLOODRAGE, Some(duration));
        self.refresh_stats_of(caster);
        true
    }

    /// W — Blood Rite (`bloodseeker_blood_bath`): delayed ground AoE dealing Pure damage
    /// and Silence (blocked by Debuff Immunity).
    pub(crate) fn cast_blood_rite(&mut self, caster: Entity, lvl: usize, target: Target) -> bool {
        let Some((_, to, side)) = self.validate_point_cast(caster, Ab::BLOOD_RITE, target, None)
        else {
            return false;
        };
        let radius = self.ab_int(caster, BLOOD_RITE_DATA, "radius", lvl);
        let damage = self.ab_int(caster, BLOOD_RITE_DATA, "damage", lvl);
        let silence_ticks = self.ab_ticks(caster, BLOOD_RITE_DATA, "silence_duration", lvl);
        let delay_ticks = self.ab_ticks(caster, BLOOD_RITE_DATA, "delay", lvl).max(1);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Pure);

        let vision_radius = self.widened_of(caster, radius).to_int();
        self.add_fow_viewer(side, to, vision_radius, delay_ticks + 1);
        if self.bloodseeker.rites.len() >= MAX_BLOOD_RITES {
            self.bloodseeker.rites.remove(0);
        }
        self.bloodseeker.rites.push(BloodRite {
            owner: caster,
            team: side,
            center: to,
            radius,
            damage,
            silence_ticks,
            damage_amp_bp: amp,
            remaining_ticks: delay_ticks,
        });
        true
    }

    /// Spends a Scepter Rupture charge when a cast is blocked by Linken's Sphere / Spell Block.
    pub(crate) fn spend_blocked_rupture(&mut self, caster: Entity) -> Option<CooldownAdjust> {
        let lvl = usize::from(self.carried_level(caster, Ab::RUPTURE).max(1) - 1);
        self.spend_rupture_charge(caster, lvl)
    }

    fn spend_rupture_charge(&mut self, caster: Entity, lvl: usize) -> Option<CooldownAdjust> {
        if self.item_wave_c.reflecting {
            return Some(CooldownAdjust::None);
        }
        let max_charges = self
            .ab_int(caster, RUPTURE_DATA, "AbilityCharges", lvl)
            .max(0) as u8;
        if max_charges == 0 {
            return Some(CooldownAdjust::None);
        }
        let restore = self
            .ab_ticks(caster, RUPTURE_DATA, "AbilityCooldown", lvl)
            .max(1);
        self.spend_ability_charge(caster, Ab::RUPTURE, max_charges, restore)
    }

    /// R — Rupture (`bloodseeker_rupture`): pierces Debuff Immunity, Linken's/Lotus blockable,
    /// deals initial current-HP% Pure damage + Pure damage per unit moved (1300u step cap),
    /// and gains 2 charges + reduced cooldown + bonus initial HP% with Aghanim's Scepter.
    pub(crate) fn cast_rupture(
        &mut self,
        caster: Entity,
        lvl: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let uc = self.validate_unit_cast(caster, Ab::RUPTURE, target, None, true)?;
        let on = uc.target;
        let adjust = self.spend_rupture_charge(caster, lvl)?;

        // Initial casts already handled Linken's pre-cast and Lotus post-cast in `cast.rs`.
        // Only reflected casts need to check the original caster's Linken's Sphere here.
        if self.item_wave_c.reflecting
            && !self.resolve_unit_spell_target(caster, on, Ab::RUPTURE, true)
        {
            return Some(adjust);
        }

        let duration = self.ab_ticks(caster, RUPTURE_DATA, "duration", lvl).max(1);
        let move_dmg_pct = self
            .ab_int(caster, RUPTURE_DATA, "movement_damage_pct", lvl)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let hp_pct = self.ab_int(caster, RUPTURE_DATA, "hp_pct", lvl).max(0);
        let amp = self.outgoing_spell_amp_bp(Some(caster), Dk::Pure);

        let cur_hp = self.health.get(on).map_or(0, |h| h.hp.to_int().max(0));
        let init_dmg = (i64::from(cur_hp) * i64::from(hp_pct) / 100) as i32;
        if init_dmg > 0 {
            let hit = Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(Ab::RUPTURE)),
                on,
                init_dmg,
                Dk::Pure,
                amp,
            )
            .with_pierces_immunity(true);
            self.hits.push_back(hit);
        }

        if self.alive(on) {
            let debuff = Mk::StatMod {
                effect: Ef::BLOODSEEKER_RUPTURE,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            };
            self.apply_ability_mod(on, debuff, Some(caster), Ab::RUPTURE, Some(duration));
            let pos = self.pos(on).unwrap_or(Vec2::ZERO);
            self.bloodseeker.ruptures.retain(|r| r.target != on);
            if self.bloodseeker.ruptures.len() >= MAX_RUPTURES {
                self.bloodseeker.ruptures.remove(0);
            }
            self.bloodseeker.ruptures.push(RuptureTrack {
                caster,
                target: on,
                last_pos: pos,
                move_dmg_pct,
                damage_amp_bp: amp,
                accum_milli: 0,
                beat_in: RUPTURE_BEAT_TICKS,
            });
        }
        Some(adjust)
    }

    /// Attack-landed hook for Bloodrage Aghanim's Shard: deals `max_health_dmg_pct`% of the
    /// target's max HP as bonus Pure damage and heals the attacker for the same amount.
    pub(crate) fn on_attack_landed_bloodseeker(&mut self, by: Entity, on: Entity) {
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
        let pct_milli = self
            .ab_val(by, BLOODRAGE_DATA, "max_health_dmg_pct", lvl)
            .0
            .max(0);
        if pct_milli <= 0 {
            return;
        }
        let target_max_hp = self.stats.get(on).map_or(0, |s| s.max_hp.to_int().max(0));
        let dmg = ((i64::from(target_max_hp) * i64::from(pct_milli)) / 100_000) as i32;
        if dmg <= 0 {
            return;
        }
        let amp = self.outgoing_damage_amp_bp(Some(by), Dk::Pure);
        let mut hit = Hit::spell(
            Some(by),
            Some(Inflictor::Ability(Ab::BLOODRAGE)),
            on,
            dmg,
            Dk::Pure,
            amp,
        );
        hit.spell = false;
        self.hits.push_back(hit);
        super::restoration::heal(
            by,
            Fixed::from_int(dmg),
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
    }

    /// Unit-death hook for Sanguivore innate (kill + nearby hero death half-heal) and Thirst
    /// post-kill movement speed linger.
    pub(crate) fn on_unit_death_bloodseeker(&mut self, fallen: Entity, killer: Option<Entity>) {
        if self.kind.get(fallen).is_some_and(|&k| {
            kind_def(k).structure || k == UnitKind::Ward || k == UnitKind::Courier
        }) {
            return;
        }
        let fallen_max_hp = self
            .stats
            .get(fallen)
            .map_or(0, |s| s.max_hp.to_int().max(0));
        let fallen_is_hero = self.is_real_hero(fallen);
        let fallen_pos = self.pos(fallen);
        // 1. Sanguivore heal for the killer (full for heroes, reduced by creep_lifesteal_reduction_pct for creeps).
        if let Some(k) = killer
            && k != fallen
            && self.alive(k)
            && !self.wears_illusion(k)
            && !self.broken(k)
            && self.has_ability_or_innate(k, Ab::SANGUIVORE)
        {
            let heal_amt = self.sanguivore_heal_amount(k, fallen_max_hp, fallen_is_hero);
            if heal_amt > 0 {
                super::restoration::heal(
                    k,
                    Fixed::from_int(heal_amt),
                    None,
                    &self.stats,
                    &mut self.health,
                    &mut self.modifiers,
                );
            }
        }

        // 2. Nearby enemy hero deaths grant half Sanguivore heal + trigger Thirst linger.
        if !fallen_is_hero {
            return;
        }
        let candidates = self.take_entity_snapshot();
        for u in candidates.iter().copied() {
            if u == fallen
                || !self.alive(u)
                || self.wears_illusion(u)
                || self.broken(u)
                || !self.foes(u, fallen)
            {
                continue;
            }
            if killer != Some(u)
                && self.has_ability_or_innate(u, Ab::SANGUIVORE)
                && let (Some(upos), Some(fpos)) = (self.pos(u), fallen_pos)
            {
                let aoe = self.widened_of(u, self.ab_int(u, SANGUIVORE_DATA, "half_bonus_aoe", 0));
                if upos.within(fpos, aoe) {
                    let half = self.sanguivore_heal_amount(u, fallen_max_hp, true) / 2;
                    if half > 0 {
                        super::restoration::heal(
                            u,
                            Fixed::from_int(half),
                            None,
                            &self.stats,
                            &mut self.health,
                            &mut self.modifiers,
                        );
                    }
                }
            }
            self.begin_thirst_linger(u);
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn begin_thirst_linger(&mut self, u: Entity) {
        let thirst_lvl = self.carried_level(u, Ab::THIRST);
        if thirst_lvl > 0 {
            let idx = usize::from(thirst_lvl - 1);
            let bonus_pct = self
                .ab_int(u, THIRST_DATA, "bonus_movement_speed", idx)
                .clamp(0, i32::from(u16::MAX)) as u16;
            let linger_ticks = self.ab_ticks(u, THIRST_DATA, "linger_duration", idx);
            if bonus_pct > 0 && linger_ticks > 0 {
                if self.bloodseeker.thirst_lingers.len() >= MAX_THIRST_LINGERS {
                    self.bloodseeker.thirst_lingers.remove(0);
                }
                self.bloodseeker.thirst_lingers.push(ThirstLinger {
                    owner: u,
                    bonus_pct,
                    remaining_ticks: linger_ticks,
                });
            }
        }
    }

    fn sanguivore_heal_amount(&self, healer: Entity, fallen_max_hp: i32, is_hero: bool) -> i32 {
        let base = self.ab_int(healer, SANGUIVORE_DATA, "base_heal", 0);
        let hp_pct_milli = self.ab_val(healer, SANGUIVORE_DATA, "heal_hp_pct", 0).0;
        let raw = base + ((i64::from(fallen_max_hp) * i64::from(hp_pct_milli)) / 100_000) as i32;
        if is_hero {
            raw.max(0)
        } else {
            let cut = self
                .ab_int(healer, SANGUIVORE_DATA, "creep_lifesteal_reduction_pct", 0)
                .clamp(0, 100);
            (i64::from(raw.max(0)) * i64::from(100 - cut) / 100) as i32
        }
    }

    /// Per-tick Bloodseeker update: drains Bloodrage HP removal, detonates Blood Rites,
    /// tracks Rupture movement damage, ticks Rupture Scepter charges, and updates Thirst.
    pub(crate) fn tick_bloodseeker(&mut self) {
        self.tick_bloodrage_drain();
        self.tick_blood_rites();
        self.tick_ruptures();
        self.tick_rupture_charges();
        self.tick_thirst();
    }

    /// Unamplified, non-lethal HP removal for units wearing Bloodrage (1.2%/s, 0.5%/s with L15R).
    fn tick_bloodrage_drain(&mut self) {
        let candidates = self.snapshot_carrier(Carrier::Effect(Ef::BLOODRAGE), self.backwards);
        for u in candidates.iter().copied() {
            if !self.alive(u)
                || !self.has_effect(u, Ef::BLOODRAGE)
                || self
                    .stats
                    .get(u)
                    .is_some_and(|s| s.invulnerable || s.out_of_world)
            {
                continue;
            }
            let lvl = usize::from(self.carried_level(u, Ab::BLOODRAGE).saturating_sub(1));
            let dmg_pct_milli = self.ab_val(u, BLOODRAGE_DATA, "damage_pct", lvl).0.max(0);
            if dmg_pct_milli <= 0 {
                continue;
            }
            let max_hp_raw = self.stats.get(u).map_or(0, |s| s.max_hp.raw.max(0));
            let loss_raw = ((i64::from(max_hp_raw) * i64::from(dmg_pct_milli))
                / (100_000 * i64::from(bota_core::rules::TICKS_PER_SECOND)))
                as i32;
            if loss_raw > 0
                && let Some(h) = self.health.get_mut(u)
                && h.hp > Fixed::ONE
            {
                h.hp = (h.hp - Fixed { raw: loss_raw }).max(Fixed::ONE);
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn tick_blood_rites(&mut self) {
        if self.bloodseeker.rites.is_empty() {
            return;
        }
        let rites = std::mem::take(&mut self.bloodseeker.rites);
        let mut kept = Vec::with_capacity(rites.len());
        for mut rite in rites {
            if rite.remaining_ticks > 1 {
                rite.remaining_ticks -= 1;
                kept.push(rite);
                continue;
            }
            // Detonate: non-piercing Pure damage + Basic-dispellable Silence.
            for enemy in self.enemy_area_targets(rite.owner, rite.center, rite.radius, false) {
                if rite.damage > 0 {
                    self.push_spell_hit(
                        Some(rite.owner),
                        Ab::BLOOD_RITE,
                        enemy,
                        rite.damage,
                        Dk::Pure,
                        rite.damage_amp_bp,
                    );
                }
                if rite.silence_ticks > 0
                    && self.alive(enemy)
                    && !self.is_debuff_immune(enemy)
                    && !self.stats.get(enemy).is_some_and(|s| s.spell_immune)
                {
                    let silence = Mk::StatMod {
                        effect: Ef::SILENCED,
                        dispel: CoreDispel::Basic,
                        stackable: false,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::SILENCED,
                    };
                    self.apply_ability_mod(
                        enemy,
                        silence,
                        Some(rite.owner),
                        Ab::BLOOD_RITE,
                        Some(rite.silence_ticks),
                    );
                    self.refresh_stats_of(enemy);
                }
            }
        }
        self.bloodseeker.rites = kept;
    }

    fn tick_ruptures(&mut self) {
        if self.bloodseeker.ruptures.is_empty() {
            return;
        }
        let tracks = std::mem::take(&mut self.bloodseeker.ruptures);
        let mut kept = Vec::with_capacity(tracks.len());
        for mut tr in tracks {
            if !self.alive(tr.target) || !self.has_effect(tr.target, Ef::BLOODSEEKER_RUPTURE) {
                continue;
            }
            let Some(pos) = self.pos(tr.target) else {
                continue;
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
                    let hit = Hit::spell(
                        Some(tr.caster),
                        Some(Inflictor::Ability(Ab::RUPTURE)),
                        tr.target,
                        dmg,
                        Dk::Pure,
                        tr.damage_amp_bp,
                    )
                    .with_pierces_immunity(true);
                    self.hits.push_back(hit);
                }
            } else {
                tr.beat_in -= 1;
            }
            kept.push(tr);
        }
        self.bloodseeker.ruptures = kept;
    }

    fn tick_rupture_charges(&mut self) {
        let candidates = self.snapshot_carrier(Carrier::Ability(Ab::RUPTURE), self.backwards);
        for e in candidates.iter().copied() {
            let Some(l) = self.carried_level(e, Ab::RUPTURE).checked_sub(1) else {
                continue;
            };
            let lvl = usize::from(l);
            let mc = self.ab_int(e, RUPTURE_DATA, "AbilityCharges", lvl).max(0) as u8;
            if mc == 0 {
                continue;
            }
            let restore = self
                .ab_ticks(e, RUPTURE_DATA, "AbilityCooldown", lvl)
                .max(1);
            let rec = self.cooldown_after_rate(e, restore);
            if self.death_prophet.tick_charge(e, Ab::RUPTURE, mc, rec)
                && let Some(book) = self.abilities.get_mut(e)
                && let Some(s) = book.slots.iter_mut().find(|s| s.id == Ab::RUPTURE)
            {
                s.cooldown = 0;
            }
        }
        self.recycle_entity_snapshot(candidates);
    }

    fn tick_thirst(&mut self) {
        // Decay post-kill linger entries.
        self.bloodseeker.thirst_lingers.retain_mut(|l| {
            if l.remaining_ticks <= 1 {
                false
            } else {
                l.remaining_ticks -= 1;
                true
            }
        });

        let candidates = self.take_entity_snapshot();
        let mut thirst_owners: Vec<(Entity, usize)> = Vec::new();
        for &e in candidates.iter() {
            let lvl = self.carried_level(e, Ab::THIRST);
            if lvl > 0 && self.alive(e) && !self.wears_illusion(e) {
                thirst_owners.push((e, usize::from(lvl - 1)));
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
        if self.broken(owner) {
            self.clear_broken_thirst(owner, candidates);
            return;
        }
        let min_pct = i64::from(self.ab_int(owner, THIRST_DATA, "min_bonus_pct", lvl));
        let max_pct = i64::from(self.ab_int(owner, THIRST_DATA, "max_bonus_pct", lvl));
        let bonus_ms = i64::from(self.ab_int(owner, THIRST_DATA, "bonus_movement_speed", lvl));
        let vis_pct = i64::from(self.ab_int(owner, THIRST_DATA, "visibility_threshold_pct", lvl));
        let span_milli = ((min_pct - max_pct) * 1000).max(1);
        let min_milli = min_pct * 1000;
        let vis_milli = vis_pct * 1000;

        let mut total_pct: i64 = self
            .bloodseeker
            .thirst_lingers
            .iter()
            .filter(|l| l.owner == owner)
            .map(|l| i64::from(l.bonus_pct))
            .sum();

        for &enemy in candidates {
            if !self.alive(enemy) || !self.is_real_hero(enemy) || !self.foes(owner, enemy) {
                continue;
            }
            let max_hp = self.stats.get(enemy).map_or(0, |s| s.max_hp.raw);
            let cur_hp = self.health.get(enemy).map_or(0, |h| h.hp.raw.max(0));
            if max_hp <= 0 {
                continue;
            }
            let hp_pct_milli = (i64::from(cur_hp) * 100_000) / i64::from(max_hp);
            if hp_pct_milli < min_milli {
                let missing = (min_milli - hp_pct_milli).clamp(0, span_milli);
                total_pct += (bonus_ms * missing) / span_milli;
            }
            if hp_pct_milli <= vis_milli {
                let vis_mod = Mk::StatMod {
                    effect: Ef::BLOODSEEKER_THIRST_VISION,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::REVEALED,
                };
                self.apply_ability_mod(enemy, vis_mod, Some(owner), Ab::THIRST, Some(2));
                self.refresh_stats_of(enemy);
            }
        }

        if total_pct > 0 {
            let speed_mod = Mk::StatMod {
                effect: Ef::BLOODSEEKER_THIRST_SPEED,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: total_pct.clamp(0, i64::from(i16::MAX)) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            };
            self.apply_ability_mod(owner, speed_mod, Some(owner), Ab::THIRST, Some(2));
            self.refresh_stats_of(owner);
        } else {
            self.clear_thirst_speed(owner);
        }
    }

    fn clear_thirst_speed(&mut self, owner: Entity) {
        if self.remove_modifiers_where(owner, RemovalReason::Teardown, |h| {
            h.kind.effect_id() == Ef::BLOODSEEKER_THIRST_SPEED
        }) > 0
        {
            self.refresh_stats_of(owner);
        }
    }

    fn clear_broken_thirst(&mut self, owner: Entity, candidates: &[Entity]) {
        self.clear_thirst_speed(owner);
        for &enemy in candidates {
            if self.remove_modifiers_where(enemy, RemovalReason::Teardown, |h| {
                h.kind.effect_id() == Ef::BLOODSEEKER_THIRST_VISION && h.source == Some(owner)
            }) > 0
            {
                self.refresh_stats_of(enemy);
            }
        }
    }

    /// Vision + True Sight circles granted by Bloodseeker's Thirst on low-HP enemy heroes.
    pub(crate) fn bloodseeker_true_sights(&self) -> Vec<(Team, Vec2, i32, i32, bool)> {
        let mut sights = Vec::new();
        for entity in self.entities.iter() {
            let Some(on_it) = self.modifiers.get(entity) else {
                continue;
            };
            let Some(pos) = self.pos(entity) else {
                continue;
            };
            for held in on_it.active() {
                if held.kind.effect_id() == Ef::BLOODSEEKER_THIRST_VISION
                    && let Some(source) = held.source
                    && let Some(team) = self.team.get(source).copied()
                {
                    sights.push((team, pos, THIRST_VISION_RADIUS, THIRST_VISION_RADIUS, false));
                }
            }
        }
        sights
    }

    /// Cleans up Bloodseeker runtime state on death, reincarnation, ResetHero, or despawn.
    pub(crate) fn teardown_bloodseeker(&mut self, entity: Entity, full: bool) {
        self.bloodseeker.ruptures.retain(|r| r.target != entity);
        self.bloodseeker
            .thirst_lingers
            .retain(|l| l.owner != entity);
        if full {
            self.bloodseeker.rites.retain(|r| r.owner != entity);
            self.bloodseeker.ruptures.retain(|r| r.caster != entity);
        }
    }
}
