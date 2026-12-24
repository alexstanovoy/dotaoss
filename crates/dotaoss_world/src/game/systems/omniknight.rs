//! Omniknight (`npc_dota_hero_omniknight`) abilities: Purification (with Shard recast),
//! Repel (`omniknight_martyr`), Hammer of Purity, Degen Aura (innate), and Guardian Angel
//! (with Scepter global + buildings + heal amp).

use dotaoss_core::{Damage, ModFlags, ModifierKind, StatTalent, primary_damage, stat_talent};
use dotaoss_proto::{
    AbilityId, DamageKind, EffectId, Fixed, Inflictor, TalentSlot, Target, UnitKind,
};

use super::cadence::period_of;
use crate::engine::Entity;
use crate::game::{
    CastOrigin, CooldownAdjust, Hit, HitEffect, Landed, MAX_PENDING_PURIFICATIONS, Modifier,
    PendingPurification, World,
};
use dotaoss_core::heroes::omniknight::data::{
    OMNIKNIGHT_DEGEN_AURA_V as DEGEN_AURA_V, OMNIKNIGHT_GUARDIAN_ANGEL_V as GUARDIAN_ANGEL_V,
    OMNIKNIGHT_HAMMER_OF_PURITY_V as HAMMER_OF_PURITY_V, OMNIKNIGHT_MARTYR_V as REPEL_V,
    OMNIKNIGHT_PURIFICATION_V as PURIFICATION_V,
};

impl World {
    /// Casts Purification on a friendly unit: heals the target and deals Pure AoE damage to
    /// enemies around it (piercing Debuff Immunity per Dota 7.42). With Aghanim's Shard, schedules
    /// a delayed second Purification at reduced effectiveness and applies the recast indicator.
    pub(crate) fn cast_purification(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::PURIFICATION, target, None, false)
        else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster) {
            return false;
        }
        let heal = self.lv_int(caster, &PURIFICATION_V.heal, level);
        let radius = self.lv_int(caster, &PURIFICATION_V.radius, level);
        let origin = self.running_cast_origin(Some(caster));
        self.execute_purification(origin, caster, uc.target, heal, radius);

        let recast_delay = self.lv_ticks(caster, &PURIFICATION_V.recast_delay, level);
        let recast_pct = self.lv_int(caster, &PURIFICATION_V.recast_effectiveness_pct, level);
        if recast_delay > 0 && recast_pct > 0 {
            let recast_heal = (i64::from(heal) * i64::from(recast_pct) / 100) as i32;
            if self.omniknight.pending_purifications.len() >= MAX_PENDING_PURIFICATIONS {
                self.omniknight.pending_purifications.remove(0);
            }
            self.omniknight
                .pending_purifications
                .push(PendingPurification {
                    caster,
                    target: uc.target,
                    level: level as u8,
                    heal: recast_heal,
                    radius,
                    origin,
                    fire_tick: self.tick.saturating_add(recast_delay),
                });
            self.apply_ability_mod(
                uc.target,
                ModifierKind::state(EffectId::PURIFICATION_RECAST, ModFlags::NONE),
                Some(caster),
                AbilityId::PURIFICATION,
                Some(recast_delay),
            );
        }
        true
    }

    fn execute_purification(
        &mut self,
        origin: CastOrigin,
        caster: Entity,
        target: Entity,
        amount: i32,
        radius: i32,
    ) {
        if !self.alive(target) || amount <= 0 {
            return;
        }
        self.heal_from_ability(
            caster,
            target,
            AbilityId::PURIFICATION,
            Fixed::from_int(amount),
        );
        let Some(center) = self.pos(target) else {
            return;
        };
        // VPK 6989: `omniknight_purification` has `pierces_immunity: Some(true)`.
        for enemy in self.enemy_area_targets(caster, center, crate::game::Radius::aoe(radius), true)
        {
            self.hits.push_back(
                Hit::spell_damage(
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::PURIFICATION)),
                    enemy,
                    amount,
                    DamageKind::Pure,
                )
                .with_origin(origin)
                .with_pierces_immunity(true),
            );
        }
    }

    /// Casts Repel (`omniknight_martyr`) on a friendly hero: grants Debuff Immunity,
    /// +60% Magic Resistance, and bonus HP regeneration (7.42a: no basic dispel).
    pub(crate) fn cast_repel(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::REPEL, target, None, false)
        else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster) || !self.is_hero(uc.target) {
            return false;
        }
        let duration = self.lv_ticks(caster, &REPEL_V.duration, level);
        self.apply_ability_stat_mod(
            uc.target,
            ModifierKind::stat_mod(
                EffectId::OMNIKNIGHT_MARTYR,
                self.laid_stat(EffectId::OMNIKNIGHT_MARTYR, caster, level)
                    .delta,
                ModFlags::DEBUFF_IMMUNE,
            ),
            Some(caster),
            AbilityId::REPEL,
            Some(duration),
        );
        true
    }

    /// Manually casts Hammer of Purity on an enemy unit: obeys attack cooldown, rejects casts
    /// while Broken, and launches an orb attack so Pure damage/slow/heal only proc if the strike
    /// lands (never on miss/evasion).
    pub(crate) fn cast_hammer_of_purity(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        if !self.alive(caster)
            || !self.passive_active(caster, AbilityId::HAMMER_OF_PURITY)
            || self.disarmed(caster)
        {
            return None;
        }
        let st = self.stats.get(caster).copied()?;
        let range = self.ability_cast_range(
            caster,
            AbilityId::HAMMER_OF_PURITY,
            (level + 1) as u8,
            false,
        );
        let Some((on, false)) = self.resolve_ability_unit_target(
            caster,
            AbilityId::HAMMER_OF_PURITY,
            target,
            Some(range),
            false,
        ) else {
            return None;
        };
        if self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || !self.foes(caster, on)
            || !self.open_to_attack_from(caster, on)
        {
            return None;
        }
        if !self.consume_orb_attack_cooldown(caster, &st) {
            return None;
        }
        self.launch_orb_attack(caster, on, HitEffect::HammerOfPurity { level: level as u8 });
        // Only a hammer that lands goes on cooldown.
        Some(CooldownAdjust::Set(0))
    }

    /// The Hammer of Purity a normal swing carries, if autocast, ready, and legal.
    pub(crate) fn maybe_consume_hammer_of_purity(&mut self, by: Entity, on: Entity) -> HitEffect {
        if self.wears_illusion(by)
            || !self.alive(by)
            || !self.passive_active(by, AbilityId::HAMMER_OF_PURITY)
            || !self.foes(by, on)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
        {
            return HitEffect::None;
        }
        let ab = AbilityId::HAMMER_OF_PURITY;
        if !self.ability_auto_cast(by, ab) {
            return HitEffect::None;
        }
        self.abilities
            .get(by)
            .and_then(|book| book.slots.iter().find(|held| held.id == ab))
            .filter(|held| held.level > 0 && held.cooldown == 0)
            .map_or(HitEffect::None, |held| HitEffect::HammerOfPurity {
                level: held.level - 1,
            })
    }

    /// Attack-landed hook for Hammer of Purity: only triggers when a Hammer of Purity orb strike
    /// actually lands (never on miss/evasion).
    pub(crate) fn on_attack_landed_omniknight(&mut self, blow: &Landed, heal_factor: Option<i32>) {
        if let (Some(by), HitEffect::HammerOfPurity { level }) = (blow.source, blow.effect) {
            let ability = AbilityId::HAMMER_OF_PURITY;
            let cooldown = self.ability_cooldown(by, ability, level + 1);
            if let Some(book) = self.abilities.get_mut(by)
                && let Some(held) = book.slots.iter_mut().find(|held| held.id == ability)
            {
                held.cooldown = held.cooldown.max(cooldown);
            }
            self.apply_hammer_of_purity(
                by,
                blow.target,
                usize::from(level),
                blow.raw_amount,
                heal_factor,
            );
        }
    }

    /// The least base (white) attack damage of `unit` (unit base + primary attribute + base damage
    /// talents), excluding green flat item/buff bonus damage.
    fn white_base_damage(&self, unit: Entity) -> i32 {
        let Some(def) = self.def.get(unit).map(|d| d.0) else {
            return 0;
        };
        let Some(st) = self.stats.get(unit) else {
            return def.damage;
        };
        let attr_dmg = primary_damage(st.attributes, st.primary);
        let mut talent_base = 0i32;
        if let Some(book) = self.abilities.get(unit)
            && book.has_tree()
        {
            for t_slot in (0..TalentSlot::COUNT).filter_map(TalentSlot::new) {
                if book.talents.has(t_slot)
                    && let Some(key) = book.talent_key(t_slot)
                    && let Some(StatTalent::AttackBaseDamage(v)) = stat_talent(key)
                {
                    talent_base += v;
                }
            }
        }
        def.damage + attr_dmg + talent_base
    }

    fn apply_hammer_of_purity(
        &mut self,
        caster: Entity,
        target: Entity,
        level: usize,
        physical: Damage,
        heal_factor: Option<i32>,
    ) {
        let base_pct = self.lv_int(caster, &HAMMER_OF_PURITY_V.base_damage, level);
        let flat_bonus = self.lv_int(caster, &HAMMER_OF_PURITY_V.bonus_damage, level);
        let (spread, rolls) = self
            .stats
            .get(caster)
            .map_or((0, 1), |stats| (stats.base_attack_spread, stats.roll_count));
        let white_dmg = self.white_base_damage(caster) + self.roll_damage(spread, rolls);
        let pure_dmg = flat_bonus + (white_dmg * base_pct) / 100;
        self.hits.push_back(
            Hit::spell_damage(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY)),
                target,
                pure_dmg,
                DamageKind::Pure,
            )
            .with_pierces_immunity(true),
        );

        let slow_ticks = self.lv_ticks(caster, &HAMMER_OF_PURITY_V.duration, level);
        if slow_ticks > 0 {
            self.apply_ability_stat_mod(
                target,
                ModifierKind::stat_mod(
                    EffectId::HAMMER_OF_PURITY_SLOW,
                    self.laid_stat(EffectId::HAMMER_OF_PURITY_SLOW, caster, level)
                        .delta,
                    ModFlags::NONE,
                ),
                Some(caster),
                AbilityId::HAMMER_OF_PURITY,
                Some(slow_ticks),
            );
        }

        let Some(heal_factor) = heal_factor else {
            return;
        };
        let heal_pct = self.lv_int(caster, &HAMMER_OF_PURITY_V.heal_pct, level);
        let heal_dur = self.lv_ticks(caster, &HAMMER_OF_PURITY_V.heal_duration, level);
        let total_ticks = self
            .lv_int(caster, &HAMMER_OF_PURITY_V.total_ticks, level)
            .max(1);
        let amp_bp = self.spell_amp_bp_now(caster, DamageKind::Pure);
        // Both portions count before the target's armor or barriers, and the
        // creep factor applies only once, before dividing into healing pulses.
        let pulse = physical
            .saturating_add(Damage::whole(pure_dmg).basis_points(amp_bp))
            .ratio(
                i64::from(heal_pct) * i64::from(heal_factor),
                10_000 * i64::from(total_ticks),
            );
        if heal_dur == 0 || pulse == Damage::ZERO {
            return;
        }
        let (amount, fraction) = Modifier::split_damage_amount(pulse);
        self.put_modifier(
            caster,
            Modifier::from_delta(
                ModifierKind::periodic(
                    EffectId::HAMMER_OF_PURITY_HEAL,
                    period_of(heal_dur / total_ticks as u32),
                    amount,
                    DamageKind::Pure,
                    true,
                    false,
                    self.tick,
                    dotaoss_core::PeriodicStats::ZERO,
                    ModFlags::NONE,
                ),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY)),
                Some(heal_dur),
            )
            .with_damage_fraction(fraction),
        );
    }

    /// Casts Guardian Angel: grants the self aura buff for `duration`, immediately protecting
    /// nearby allies (or all allies and allied buildings globally with Aghanim's Scepter).
    pub(crate) fn cast_guardian_angel(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let duration = self.lv_ticks(caster, &GUARDIAN_ANGEL_V.duration, level);
        self.apply_ability_mod(
            caster,
            ModifierKind::state(EffectId::GUARDIAN_ANGEL_SELF, ModFlags::NONE),
            Some(caster),
            AbilityId::GUARDIAN_ANGEL,
            Some(duration),
        );
        self.pulse_guardian_angel(caster);
        true
    }

    fn pulse_guardian_angel(&mut self, caster: Entity) {
        let (Some(team), Some(origin)) = (self.team.get(caster).copied(), self.pos(caster)) else {
            return;
        };
        let lvl = self.carried_level(caster, AbilityId::GUARDIAN_ANGEL);
        let idx = usize::from(lvl.max(1) - 1);
        let radius = self.lv_int(caster, &GUARDIAN_ANGEL_V.radius, idx);
        let reach = self.ability_reach(caster, AbilityId::GUARDIAN_ANGEL, radius);
        let global = self.lv_int(caster, &GUARDIAN_ANGEL_V.is_global, idx) > 0;
        let affects_buildings = self.lv_int(caster, &GUARDIAN_ANGEL_V.affects_buildings, idx) > 0;

        let allies: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&e| {
                if !self.alive(e)
                    || self.team.get(e) != Some(&team)
                    || self.stats.get(e).is_some_and(|s| s.out_of_world)
                {
                    return false;
                }
                let Some(kind) = self.kind.get(e).copied() else {
                    return false;
                };
                let eligible = matches!(
                    kind,
                    UnitKind::Hero
                        | UnitKind::CreepMelee
                        | UnitKind::CreepFlagbearer
                        | UnitKind::CreepRanged
                        | UnitKind::CreepSiege
                        | UnitKind::CreepNeutral
                ) || (affects_buildings
                    && matches!(
                        kind,
                        UnitKind::Tower | UnitKind::Barracks | UnitKind::Ancient | UnitKind::Filler
                    ));
                if !eligible {
                    return false;
                }
                if global || e == caster {
                    return true;
                }
                let hull = self.hull.get(e).map_or(Fixed::ZERO, |h| h.bound);
                self.pos(e).is_some_and(|p| p.within(origin, reach + hull))
            })
            .collect();

        let kind = ModifierKind::stat_mod(
            EffectId::GUARDIAN_ANGEL,
            self.laid_stat(EffectId::GUARDIAN_ANGEL, caster, idx).delta,
            ModFlags::PHYSICAL_IMMUNE,
        );
        for ally in allies {
            self.apply_ability_stat_mod(
                ally,
                kind,
                Some(caster),
                AbilityId::GUARDIAN_ANGEL,
                Some(2),
            );
        }
    }

    /// Runs every tick: fires due Shard Purification recasts, pulses Degen Aura, and pulses
    /// active Guardian Angel auras.
    #[inline(never)]
    pub(crate) fn tick_omniknight(&mut self) {
        self.tick_purifications();
        let mut degen_carriers = Vec::new();
        let mut ga_carriers = Vec::new();
        for e in self.entities.iter() {
            if !self.alive(e) {
                continue;
            }
            // An illusion carries it as its hero does.
            if self.passive_active(e, AbilityId::DEGEN_AURA)
                && self.carried_level(e, AbilityId::DEGEN_AURA) > 0
            {
                degen_carriers.push(e);
            }
            if self.has_effect(e, EffectId::GUARDIAN_ANGEL_SELF) {
                ga_carriers.push(e);
            }
        }

        for carrier in degen_carriers {
            let Some(pos) = self.pos(carrier) else {
                continue;
            };
            let radius = self.lv_int(carrier, &DEGEN_AURA_V.radius, 0);
            let slow = self
                .laid_stat(EffectId::DEGEN_AURA_EFFECT, carrier, 0)
                .delta;
            let linger = self
                .lv_ticks(carrier, &DEGEN_AURA_V.linger_duration, 0)
                .max(1);
            let enemies =
                self.enemy_area_targets(carrier, pos, crate::game::Radius::aoe(radius), false);
            for enemy in enemies {
                self.apply_ability_stat_mod(
                    enemy,
                    ModifierKind::stat_mod(EffectId::DEGEN_AURA_EFFECT, slow, ModFlags::NONE),
                    Some(carrier),
                    AbilityId::DEGEN_AURA,
                    Some(linger),
                );
            }
        }

        for caster in ga_carriers {
            self.pulse_guardian_angel(caster);
        }
    }

    fn tick_purifications(&mut self) {
        if !self.omniknight.pending_purifications.is_empty() {
            let mut pending = std::mem::take(&mut self.omniknight.pending_purifications);
            let mut kept = Vec::with_capacity(pending.len());
            for entry in pending.drain(..) {
                if self.tick < entry.fire_tick {
                    kept.push(entry);
                    continue;
                }
                if self.alive(entry.target) {
                    self.execute_purification(
                        entry.origin,
                        entry.caster,
                        entry.target,
                        entry.heal,
                        entry.radius,
                    );
                }
            }
            self.omniknight.pending_purifications = kept;
        }
    }

    /// Cleans up pending Omniknight state on death, despawn, or `ResetHero`.
    #[inline(never)]
    pub(crate) fn teardown_omniknight(&mut self, entity: Entity, full: bool) {
        if full {
            self.omniknight
                .pending_purifications
                .retain(|p| p.caster != entity && p.target != entity);
        } else {
            self.omniknight
                .pending_purifications
                .retain(|p| p.target != entity);
        }
    }
}
