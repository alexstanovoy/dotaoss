//! Omniknight (`npc_dota_hero_omniknight`) abilities: Purification (with Shard recast),
//! Repel (`omniknight_martyr`), Hammer of Purity, Degen Aura (innate), and Guardian Angel
//! (with Scepter global + buildings + heal amp).

use bota_core::{Dispel, ModFlags, ModifierKind, StatDelta, StatTalent, stat_talent};
use bota_proto::{
    AbilityId, Attribute, DamageKind, EffectId, Fixed, Inflictor, TalentSlot, Target, UnitKind,
};

use crate::engine::Entity;
use crate::game::{Hit, HitEffect, MAX_PENDING_PURIFICATIONS, PendingPurification, World};
use bota_core::heroes::omniknight::data::{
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
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Pure);
        self.execute_purification(caster, uc.target, heal, radius, amp);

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
                    damage_amp_bp: amp,
                    fire_tick: self.tick.saturating_add(recast_delay),
                });
            self.apply_ability_mod(
                uc.target,
                ModifierKind::StatMod {
                    effect: EffectId::PURIFICATION_RECAST,
                    dispel: Dispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(caster),
                AbilityId::PURIFICATION,
                Some(recast_delay),
            );
        }
        true
    }

    fn execute_purification(
        &mut self,
        caster: Entity,
        target: Entity,
        amount: i32,
        radius: i32,
        damage_amp_bp: i32,
    ) {
        if !self.alive(target) || amount <= 0 {
            return;
        }
        let healed = super::restoration::heal(
            target,
            Fixed::from_int(amount),
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if healed > Fixed::ZERO {
            self.tell_healed(
                (caster, Inflictor::Ability(AbilityId::PURIFICATION)),
                target,
                healed.to_int(),
                0,
            );
        }
        let Some(center) = self.pos(target) else {
            return;
        };
        // VPK 6989: `omniknight_purification` has `pierces_immunity: Some(true)`.
        for enemy in self.enemy_area_targets(caster, center, radius, true) {
            self.hits.push_back(
                Hit::spell(
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::PURIFICATION)),
                    enemy,
                    amount,
                    DamageKind::Pure,
                    damage_amp_bp,
                )
                .with_pierces_immunity(true),
            );
        }
    }

    /// Casts Repel (`omniknight_martyr`) on a friendly hero: applies a Basic Dispel and grants
    /// Debuff Immunity, +60% Magic Resistance, and bonus HP regeneration.
    pub(crate) fn cast_repel(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::REPEL, target, None, false)
        else {
            return false;
        };
        if self.team.get(uc.target) != self.team.get(caster) || !self.is_hero(uc.target) {
            return false;
        }
        self.dispel(
            uc.target,
            crate::game::Dispel::Debuffs,
            crate::game::DispelPower::Basic,
        );
        let hp_regen = self.lv_int(caster, &REPEL_V.base_hpregen, level);
        let duration = self.lv_ticks(caster, &REPEL_V.duration, level);
        let mr = self.lv_int(caster, &REPEL_V.magic_resist, level);
        self.apply_ability_mod(
            uc.target,
            ModifierKind::StatMod {
                effect: EffectId::OMNIKNIGHT_MARTYR,
                dispel: Dispel::Basic,
                stackable: false,
                delta: StatDelta {
                    magic_resist_pct: mr as i16,
                    hp_regen_tenths: (hp_regen * 10) as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::DEBUFF_IMMUNE,
            },
            Some(caster),
            AbilityId::REPEL,
            Some(duration),
        );
        self.refresh_stats_of(uc.target);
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
    ) -> bool {
        if !self.alive(caster) || self.broken(caster) || self.disarmed(caster) {
            return false;
        }
        let Some(st) = self.stats.get(caster).copied() else {
            return false;
        };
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
            return false;
        };
        if self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
            || !self.foes(caster, on)
            || !self.open_to_attack_from(caster, on)
        {
            return false;
        }
        if !self.consume_orb_attack_cooldown(caster, &st) {
            return false;
        }
        self.launch_orb_attack(caster, on, HitEffect::HammerOfPurity { level: level as u8 });
        true
    }

    /// Consumes autocast Hammer of Purity cooldown on a normal swing if enabled, ready, and legal.
    pub(crate) fn maybe_consume_hammer_of_purity(&mut self, by: Entity, on: Entity) -> HitEffect {
        if self.wears_illusion(by)
            || !self.alive(by)
            || self.broken(by)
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
        let Some((idx, lvl)) = self.abilities.get(by).and_then(|b| {
            b.slots.iter().enumerate().find_map(|(i, s)| {
                (s.id == ab && s.level > 0 && s.cooldown == 0).then_some((i, s.level))
            })
        }) else {
            return HitEffect::None;
        };
        let cd = self.ability_cooldown(by, ab, lvl);
        if let Some(b) = self.abilities.get_mut(by)
            && let Some(s) = b.slots.get_mut(idx)
        {
            s.cooldown = cd;
        }
        HitEffect::HammerOfPurity { level: lvl - 1 }
    }

    /// Attack-landed hook for Hammer of Purity: only triggers when a Hammer of Purity orb strike
    /// actually lands (never on miss/evasion).
    pub(crate) fn on_attack_landed_omniknight(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        if let HitEffect::HammerOfPurity { level } = fx {
            self.apply_hammer_of_purity(by, on, usize::from(level));
        }
    }

    /// Computes `unit`'s base (white) attack damage (unit base + primary attribute + base damage
    /// talents), excluding green flat item/buff bonus damage.
    fn white_base_damage(&self, unit: Entity) -> i32 {
        let Some(def) = self.def.get(unit).map(|d| d.0) else {
            return 0;
        };
        let Some(st) = self.stats.get(unit) else {
            return def.damage;
        };
        let attr_dmg = match def.primary {
            Some(Attribute::Strength) => st.attributes.strength.to_int(),
            Some(Attribute::Agility) => st.attributes.agility.to_int(),
            Some(Attribute::Intelligence) => st.attributes.intelligence.to_int(),
            None => 0,
        };
        let mut talent_base = 0i32;
        if let Some(book) = self.abilities.get(unit)
            && book.has_tree()
        {
            for slot in 0..TalentSlot::COUNT {
                let t_slot = TalentSlot(slot);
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

    fn apply_hammer_of_purity(&mut self, caster: Entity, target: Entity, level: usize) {
        if self.broken(caster) || !self.alive(target) || self.structure(target) {
            return;
        }
        let base_dmg = self.lv_int(caster, &HAMMER_OF_PURITY_V.base_damage, level);
        let bonus_pct = self.lv_int(caster, &HAMMER_OF_PURITY_V.bonus_damage, level);
        let white_dmg = self.white_base_damage(caster);
        let pure_dmg = base_dmg + (white_dmg * bonus_pct) / 100;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Pure);
        self.hits.push_back(
            Hit::spell(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::HAMMER_OF_PURITY)),
                target,
                pure_dmg,
                DamageKind::Pure,
                amp,
            )
            .with_pierces_immunity(true),
        );

        let slow_pct = self.lv_int(caster, &HAMMER_OF_PURITY_V.movement_slow, level);
        let slow_ticks = self.lv_ticks(caster, &HAMMER_OF_PURITY_V.duration, level);
        if slow_ticks > 0
            && !self.is_debuff_immune(target)
            && !self.stats.get(target).is_some_and(|s| s.spell_immune)
        {
            self.apply_ability_mod(
                target,
                ModifierKind::StatMod {
                    effect: EffectId::HAMMER_OF_PURITY_SLOW,
                    dispel: Dispel::Basic,
                    stackable: false,
                    delta: StatDelta {
                        move_speed_pct: -(slow_pct as i16),
                        ..StatDelta::ZERO
                    },
                    flags: ModFlags::NONE,
                },
                Some(caster),
                AbilityId::HAMMER_OF_PURITY,
                Some(slow_ticks),
            );
            self.refresh_stats_of(target);
        }

        let heal_pct = self.lv_int(caster, &HAMMER_OF_PURITY_V.heal_pct, level);
        let heal_dur = self.lv_ticks(caster, &HAMMER_OF_PURITY_V.heal_duration, level);
        let total_ticks = self
            .lv_int(caster, &HAMMER_OF_PURITY_V.total_ticks, level)
            .max(1);
        let total_heal = (pure_dmg * heal_pct) / 100;
        if total_heal > 0 && heal_dur > 0 && self.alive(caster) {
            let per_beat = (total_heal / total_ticks).max(1);
            let interval = (heal_dur / total_ticks as u32).max(1) as u16;
            self.apply_ability_mod(
                caster,
                ModifierKind::Periodic {
                    effect: EffectId::HAMMER_OF_PURITY_HEAL,
                    dispel: Dispel::Basic,
                    interval_ticks: interval,
                    amount: per_beat,
                    kind: DamageKind::Pure,
                    is_heal: true,
                    lethal: false,
                    since: self.tick,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(caster),
                AbilityId::HAMMER_OF_PURITY,
                Some(heal_dur),
            );
        }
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
            ModifierKind::StatMod {
                effect: EffectId::GUARDIAN_ANGEL_SELF,
                dispel: Dispel::No,
                stackable: false,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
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
        let reach = self.widened_of(caster, radius);
        let global = self.lv_int(caster, &GUARDIAN_ANGEL_V.is_global, idx) > 0;
        let affects_buildings = self.lv_int(caster, &GUARDIAN_ANGEL_V.affects_buildings, idx) > 0;
        let heal_amp = self.lv_int(caster, &GUARDIAN_ANGEL_V.heal_and_regen_amp, idx);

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

        let kind = ModifierKind::StatMod {
            effect: EffectId::GUARDIAN_ANGEL,
            dispel: Dispel::No,
            stackable: false,
            delta: StatDelta {
                heal_amp_pct: heal_amp as i16,
                ..StatDelta::ZERO
            },
            flags: ModFlags::PHYSICAL_IMMUNE,
        };
        for ally in allies {
            self.apply_ability_mod(ally, kind, Some(caster), AbilityId::GUARDIAN_ANGEL, Some(2));
            self.refresh_stats_of(ally);
        }
    }

    /// Runs every tick: fires due Shard Purification recasts, pulses Degen Aura, and pulses
    /// active Guardian Angel auras.
    pub(crate) fn tick_omniknight(&mut self) {
        self.tick_purifications();
        let mut degen_carriers = Vec::new();
        let mut ga_carriers = Vec::new();
        for e in self.entities.iter() {
            if !self.alive(e) {
                continue;
            }
            if !self.broken(e)
                && !self.wears_illusion(e)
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
            let slow = self.lv_int(carrier, &DEGEN_AURA_V.speed_bonus, 0);
            let linger = self
                .lv_ticks(carrier, &DEGEN_AURA_V.linger_duration, 0)
                .max(1);
            let enemies = self.enemy_area_targets(carrier, pos, radius, false);
            for enemy in enemies {
                self.apply_ability_mod(
                    enemy,
                    ModifierKind::StatMod {
                        effect: EffectId::DEGEN_AURA_EFFECT,
                        dispel: Dispel::No,
                        stackable: false,
                        delta: StatDelta {
                            move_speed_pct: -(slow as i16),
                            ..StatDelta::ZERO
                        },
                        flags: ModFlags::NONE,
                    },
                    Some(carrier),
                    AbilityId::DEGEN_AURA,
                    Some(linger),
                );
                self.refresh_stats_of(enemy);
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
                        entry.caster,
                        entry.target,
                        entry.heal,
                        entry.radius,
                        entry.damage_amp_bp,
                    );
                }
            }
            self.omniknight.pending_purifications = kept;
        }
    }

    /// Cleans up pending Omniknight state on death, despawn, or `ResetHero`.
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
