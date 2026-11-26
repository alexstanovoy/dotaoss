//! Doom (`npc_dota_hero_doom_bringer`) abilities: Devour, Scorched Earth, Infernal Blade,
//! Doom, and Lvl? Pain (innate).

use bota_core::heroes::doom_bringer::data::{
    DOOM_BRINGER_DEVOUR, DOOM_BRINGER_DOOM, DOOM_BRINGER_INFERNAL_BLADE, DOOM_BRINGER_LVL_PAIN,
    DOOM_BRINGER_SCORCHED_EARTH,
};
use bota_core::{
    Dispel as CoreDispel, ModFlags, ModifierKind, NeutralAbility, StatDelta, ability_def, beats,
    kind_def, rules, ticks_of_ms,
};
use bota_proto::game_limits::MAX_ABILITY_SLOTS;
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind};

use crate::engine::{Entity, Fnv, StateHash, state_hash};
use crate::game::{
    AbilityState, CooldownAdjust, HitEffect, Landed, Modifier, RemovalReason, World,
};

const MAX_DEVOUR_STOLEN_SLOTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DevourCharges {
    pub unit: Entity,
    pub charges: u8,
    pub restore_ticks: u16,
}

state_hash!(DevourCharges {
    unit,
    charges,
    restore_ticks
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DevourPayout {
    pub unit: Entity,
    pub bonus_gold: i32,
    pub ticks_left: u16,
}

state_hash!(DevourPayout {
    unit,
    bonus_gold,
    ticks_left
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoomScepterAura {
    pub caster: Entity,
    pub carrier: Entity,
    pub level: u8,
    pub radius: i32,
    pub does_mute: bool,
    pub does_break: bool,
    pub ticks_left: u16,
}

state_hash!(DoomScepterAura {
    caster,
    carrier,
    level,
    radius,
    does_mute,
    does_break,
    ticks_left
});

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LvlPainCurse {
    pub caster: Entity,
    pub target: Entity,
    pub damage: i32,
}

state_hash!(LvlPainCurse {
    caster,
    target,
    damage
});

/// Active Doom runtime state. Empty by default (contributes zero bytes to `StateHash`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DoomBringerState {
    pub devour_charges: Vec<DevourCharges>,
    pub devour_payouts: Vec<DevourPayout>,
    pub doom_auras: Vec<DoomScepterAura>,
    pub lvl_pain_curses: Vec<LvlPainCurse>,
}

impl StateHash for DoomBringerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.devour_charges.is_empty() {
            fnv.u8(0x9a);
            self.devour_charges.state_hash(fnv);
        }
        if !self.devour_payouts.is_empty() {
            fnv.u8(0x9b);
            self.devour_payouts.state_hash(fnv);
        }
        if !self.doom_auras.is_empty() {
            fnv.u8(0x9c);
            self.doom_auras.state_hash(fnv);
        }
        if !self.lvl_pain_curses.is_empty() {
            fnv.u8(0x9d);
            self.lvl_pain_curses.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for DoomBringerState {
    fn low() -> Self {
        Self::default()
    }
    fn high() -> Self {
        Self {
            devour_charges: vec![crate::engine::Specimen::high()],
            devour_payouts: vec![crate::engine::Specimen::high()],
            doom_auras: vec![crate::engine::Specimen::high()],
            lvl_pain_curses: vec![crate::engine::Specimen::high()],
        }
    }
}

impl World {
    fn is_devourable_creep(&self, caster: Entity, target: Entity, lvl: usize) -> bool {
        if !self.alive(target) || self.team.get(target) == self.team.get(caster) {
            return false;
        }
        let Some(&kind) = self.kind.get(target) else {
            return false;
        };
        let is_creep = matches!(
            kind,
            UnitKind::CreepMelee
                | UnitKind::CreepFlagbearer
                | UnitKind::CreepRanged
                | UnitKind::CreepSiege
                | UnitKind::CreepNeutral
        );
        if !is_creep {
            return false;
        }
        let data = &DOOM_BRINGER_DEVOUR;
        let can_ancient = self.ab_int(caster, data, "can_target_ancient", lvl) > 0;
        let is_ancient = self.def.get(target).is_some_and(|d| d.0.ancient);
        if is_ancient && !can_ancient {
            return false;
        }
        let max_level = self.ab_int(caster, data, "creep_level", lvl);
        let creep_lvl = i32::from(self.level.get(target).map_or(1, |l| l.0));
        can_ancient || creep_lvl <= max_level
    }

    /// Q — Devour: consumes a valid enemy or neutral creep, starting digestion (`modifier_doom_bringer_devour`)
    /// for bonus gold on completion and (unless alt-cast toggled on) stealing up to 2 of a neutral
    /// creep's abilities into the caster's `AbilityBook`.
    pub(crate) fn cast_devour(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> Option<CooldownAdjust> {
        let idx = level.min(3);
        let Target::Unit(id) = target else {
            return None;
        };
        let victim = self.of_wire(id).filter(|&u| self.alive(u))?;
        if !self.is_devourable_creep(caster, victim, idx) {
            return None;
        }
        let cast_r = self.reach_of(caster, DOOM_BRINGER_DEVOUR.cast_range[0]);
        if !self.within_reach(
            caster,
            victim,
            rules::units(cast_r + rules::CAST_RANGE_MOTION_BUFFER),
        ) {
            return None;
        }

        let data = &DOOM_BRINGER_DEVOUR;
        let max_charges = self.ab_int(caster, data, "AbilityCharges", idx);
        let adjust = if max_charges > 0 {
            let max_c = max_charges.clamp(1, i32::from(u8::MAX)) as u8;
            let raw_restore = self.ab_ticks(caster, data, "AbilityChargeRestoreTime", idx);
            let restore = self
                .cooldown_after_rate(caster, raw_restore)
                .clamp(1, u32::from(u16::MAX)) as u16;
            let slot_cd = self.spend_devour_charge(caster, max_c, restore)?;
            CooldownAdjust::Set(slot_cd)
        } else {
            CooldownAdjust::None
        };

        if self.kind.get(victim) == Some(&UnitKind::CreepNeutral)
            && !self.ability_auto_cast(caster, AbilityId::DEVOUR)
        {
            self.steal_devour_abilities(caster, victim);
        }

        // Instantly kill the creep via a lethal Pure hit from the caster (granting normal bounty & XP).
        let lethal_dmg = self
            .health
            .get(victim)
            .map_or(10_000, |h| h.hp.to_int().max(1) + 10_000);
        self.push_spell_hit(
            Some(caster),
            AbilityId::DEVOUR,
            victim,
            lethal_dmg,
            DamageKind::Pure,
            rules::NOMINAL_BP,
        );

        self.schedule_devour_payout(caster, idx);
        Some(adjust)
    }

    fn schedule_devour_payout(&mut self, caster: Entity, idx: usize) {
        // Apply digestion buff (`modifier_doom_bringer_devour`, 66s = 1980 ticks) and schedule bonus gold.
        let digest_ticks = ticks_of_ms(66_000);
        let bonus_gold = self.ab_int(caster, &DOOM_BRINGER_DEVOUR, "bonus_gold", idx);
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::DEVOUR,
                dispel: CoreDispel::No,
                stackable: true,
                delta: StatDelta::ZERO,
                flags: ModFlags::NONE,
            },
            Some(caster),
            AbilityId::DEVOUR,
            Some(digest_ticks),
        );
        self.doom_bringer.devour_payouts.push(DevourPayout {
            unit: caster,
            bonus_gold,
            ticks_left: digest_ticks.min(u32::from(u16::MAX)) as u16,
        });
    }

    fn steal_devour_abilities(&mut self, caster: Entity, victim: Entity) {
        let stolen: Vec<_> = self
            .abilities
            .get(victim)
            .into_iter()
            .flat_map(|book| &book.slots)
            .filter(|s| {
                NeutralAbility::of(s.id).is_some() && ability_def(s.id).is_some_and(|d| !d.hidden)
            })
            .take(MAX_DEVOUR_STOLEN_SLOTS)
            .map(|s| AbilityState {
                id: s.id,
                level: s.level.max(1),
                cooldown: 0,
                auto_cast: false,
            })
            .collect();
        if stolen.is_empty() {
            return;
        }
        let Some(book) = self.abilities.get(caster) else {
            return;
        };
        let shown = book
            .slots
            .iter()
            .filter(|s| NeutralAbility::of(s.id).is_none() && self.ad_slot_shown(caster, s))
            .count();
        let room = MAX_ABILITY_SLOTS.saturating_sub(shown);
        let Some(book) = self.abilities.get_mut(caster) else {
            return;
        };
        book.slots.retain(|s| NeutralAbility::of(s.id).is_none());
        let insert_at = book
            .slots
            .iter()
            .position(|s| !crate::game::project::slot_shown(s) || bota_core::is_hero_innate(s.id))
            .unwrap_or(book.slots.len());
        book.slots
            .splice(insert_at..insert_at, stolen.into_iter().take(room));
    }

    fn devour_shard_bonus(&self, caster: Entity, inflictor: Option<Inflictor>, key: &str) -> i32 {
        let Some(Inflictor::Ability(ability)) = inflictor else {
            return 0;
        };
        if NeutralAbility::of(ability).is_none() || !self.has_shard(caster) {
            return 0;
        }
        let level = self.carried_level(caster, AbilityId::DEVOUR);
        if level == 0 || self.carried_level(caster, ability) == 0 {
            return 0;
        }
        self.ab_int(caster, &DOOM_BRINGER_DEVOUR, key, usize::from(level - 1))
    }

    pub(super) fn devour_ability_radius(
        &self,
        caster: Entity,
        inflictor: Option<Inflictor>,
        radius: i32,
    ) -> i32 {
        let bonus = self.devour_shard_bonus(caster, inflictor, "bonus_aoe_pct");
        (radius * (100 + bonus) + 50) / 100
    }

    pub(crate) fn devour_spell_amp_bp(
        &self,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
    ) -> i32 {
        source.map_or(0, |caster| {
            self.devour_shard_bonus(caster, inflictor, "bonus_spell_amp_pct") * 100
        })
    }

    fn spend_devour_charge(&mut self, unit: Entity, max_c: u8, restore: u16) -> Option<u32> {
        let pos = self
            .doom_bringer
            .devour_charges
            .iter()
            .position(|c| c.unit == unit)
            .unwrap_or_else(|| {
                self.doom_bringer.devour_charges.push(DevourCharges {
                    unit,
                    charges: max_c,
                    restore_ticks: 0,
                });
                self.doom_bringer.devour_charges.len() - 1
            });
        let entry = &mut self.doom_bringer.devour_charges[pos];
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_ticks == 0 {
            entry.restore_ticks = restore;
        }
        Some(if entry.charges == 0 {
            u32::from(entry.restore_ticks)
        } else {
            0
        })
    }

    /// W — Scorched Earth: buffs movement speed and HP regen around the caster and deals periodic
    /// AoE Magical damage to nearby enemies. With L25L talent (`is_permanent = 1`), toggles on/off.
    pub(crate) fn cast_scorched_earth(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(3);
        let data = &DOOM_BRINGER_SCORCHED_EARTH;
        let is_perm = self.ab_int(caster, data, "is_permanent", idx) > 0;
        let already_on = self.modifiers.get(caster).is_some_and(|m| {
            m.active()
                .any(|h| h.kind.effect_id() == EffectId::SCORCHED_EARTH)
        });
        if is_perm && already_on {
            self.remove_modifiers_where(caster, RemovalReason::Replaced, |m| {
                m.kind.effect_id() == EffectId::SCORCHED_EARTH
            });
            self.refresh_stats_of(caster);
            return true;
        }
        let ms_pct = self.ab_int(caster, data, "bonus_movement_speed_pct", idx) as i16;
        let hp_regen_milli = self.ab_val(caster, data, "bonus_health_regen", idx).0;
        let hp_regen_tenths = ((hp_regen_milli + 50) / 100) as i16;
        let dur = if is_perm {
            None
        } else {
            Some(self.ab_ticks(caster, data, "duration", idx).max(1))
        };
        let mut m = Modifier::new(
            ModifierKind::StatMod {
                effect: EffectId::SCORCHED_EARTH,
                dispel: CoreDispel::No,
                stackable: false,
                delta: StatDelta {
                    move_speed_pct: ms_pct,
                    hp_regen_tenths,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::NONE,
            },
            Some(caster),
            Some(Inflictor::Ability(AbilityId::SCORCHED_EARTH)),
            dur,
        );
        m.cached_radius = Some(self.tick as i32);
        self.put_modifier(caster, m);
        self.refresh_stats_of(caster);
        // Immediate pulse on cast.
        self.pulse_scorched_earth(caster, idx);
        true
    }

    fn pulse_scorched_earth(&mut self, caster: Entity, lvl: usize) {
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let data = &DOOM_BRINGER_SCORCHED_EARTH;
        let radius = self.ab_int(caster, data, "radius", lvl);
        let dps = self.ab_int(caster, data, "damage_per_second", lvl);
        let amp_bp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        let enemies = self.enemies_in_radius(caster, pos, radius, true);
        for enemy in enemies {
            if self.structure(enemy) || self.kind.get(enemy) == Some(&UnitKind::Ward) {
                continue;
            }
            self.push_spell_hit(
                Some(caster),
                AbilityId::SCORCHED_EARTH,
                enemy,
                dps,
                DamageKind::Magical,
                amp_bp,
            );
        }
    }

    /// E — Infernal Blade (manual cast): launches an orb-empowered melee attack on target enemy.
    pub(crate) fn cast_infernal_blade(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let is_enemy = self
            .team
            .get(caster)
            .is_some_and(|t| self.team.get(on) != Some(t));
        let valid_target = self
            .kind
            .get(on)
            .is_some_and(|&k| kind_def(k).struck_by_area_spells);
        let range = self.reach_of(caster, DOOM_BRINGER_INFERNAL_BLADE.cast_range[0]);
        let ok = self.alive(caster)
            && !self.disarmed(caster)
            && self
                .action
                .get(caster)
                .is_some_and(|a| a.attack_cooldown == 0)
            && !self.attack_immune(on)
            && self.open_to_attack_from(caster, on)
            && is_enemy
            && self.can_see_of(caster, on)
            && valid_target
            && self.within_reach(
                caster,
                on,
                rules::units(range + rules::CAST_RANGE_MOTION_BUFFER),
            );
        if ok {
            let fx = HitEffect::InfernalBlade {
                level: level.min(3) as u8,
            };
            self.launch_orb_attack(caster, on, fx);
            let cycle = self.stats.get(caster).map_or(0, |s| beats(s.attack_time));
            if let Some(action) = self.action.get_mut(caster) {
                action.attack_cooldown = cycle;
            }
        }
        ok
    }

    /// Autocast hook for Infernal Blade on normal melee swings.
    pub(crate) fn maybe_consume_infernal_blade(&mut self, by: Entity, on: Entity) -> HitEffect {
        let ab = AbilityId::INFERNAL_BLADE;
        let Some((slot_idx, lvl, cd, auto_cast)) = self.abilities.get(by).and_then(|book| {
            book.slots
                .iter()
                .enumerate()
                .find(|(_, s)| s.id == ab)
                .map(|(i, s)| (i, s.level, s.cooldown, s.auto_cast))
        }) else {
            return HitEffect::None;
        };
        if lvl == 0
            || cd > 0
            || !auto_cast
            || self.wears_illusion(by)
            || self.silenced(by)
            || self.team.get(by) == self.team.get(on)
            || !self
                .kind
                .get(on)
                .is_some_and(|&k| kind_def(k).struck_by_area_spells)
        {
            return HitEffect::None;
        }
        let cost = self.ability_mana_cost(by, ab, lvl);
        if self.mana.get(by).map_or(0, |m| m.mana.to_int()) < cost {
            return HitEffect::None;
        }
        if let Some(m) = self.mana.get_mut(by) {
            m.mana -= Fixed::from_int(cost);
        }
        let new_cd = self.ability_cooldown(by, ab, lvl);
        if let Some(book) = self.abilities.get_mut(by)
            && let Some(slot) = book.slots.get_mut(slot_idx)
        {
            slot.cooldown = new_cd;
        }
        HitEffect::InfernalBlade { level: lvl - 1 }
    }

    /// Attack-landed hook for Infernal Blade (ministun + max-HP% Magical DoT).
    pub(crate) fn on_attack_landed_doom(&mut self, by: Entity, on: Entity, fx: HitEffect) {
        if let HitEffect::InfernalBlade { level } = fx
            && self.alive(on)
            && self.kind.get(on) != Some(&UnitKind::Courier)
        {
            let idx = usize::from(level).min(3);
            let data = &DOOM_BRINGER_INFERNAL_BLADE;
            let stun = self.ab_ticks(by, data, "ministun_duration", idx).max(1);
            self.apply_ability_mod(
                on,
                ModifierKind::Stunned,
                Some(by),
                AbilityId::INFERNAL_BLADE,
                Some(stun),
            );
            let flat_dps = self.ab_int(by, data, "burn_damage", idx);
            let pct_milli = self.ab_val(by, data, "burn_damage_pct", idx).0;
            let max_hp = self.stats.get(on).map_or(0, |s| s.max_hp.to_int());
            let pct_dps = (i64::from(max_hp) * i64::from(pct_milli) / 100_000) as i32;
            let burn_dur = self.ab_ticks(by, data, "burn_duration", idx).max(1);
            self.apply_ability_mod(
                on,
                ModifierKind::Periodic {
                    effect: EffectId::INFERNAL_BLADE_BURN,
                    dispel: CoreDispel::Basic,
                    interval_ticks: rules::TICKS_PER_SECOND as u16,
                    amount: flat_dps + pct_dps,
                    kind: DamageKind::Magical,
                    is_heal: false,
                    lethal: true,
                    since: self.tick,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(by),
                AbilityId::INFERNAL_BLADE,
                Some(burn_dur),
            );
            self.refresh_stats_of(on);
        }
    }

    /// Accumulates damage in hit order, so an attack starts its curse with its own damage.
    pub(crate) fn record_lvl_pain_damage(&mut self, felt: &[Landed]) {
        for blow in felt {
            let Some(caster) = blow.source else {
                continue;
            };
            let target = blow.target;
            if blow.removal || (blow.amount <= 0 && !blow.attack) {
                continue;
            }
            let damage = blow.amount.max(0);
            if let Some(curse) = self
                .doom_bringer
                .lvl_pain_curses
                .iter_mut()
                .find(|curse| curse.caster == caster && curse.target == target)
            {
                curse.damage = curse.damage.saturating_add(damage);
            } else if blow.attack
                && !blow.reflected
                && blow.inflictor != Some(Inflictor::Ability(AbilityId::HEADSHOT))
                && self.is_hero(target)
                && self.alive(target)
                && self.alive(caster)
                && self.foes(caster, target)
                && !self.wears_illusion(caster)
                && !self.broken(caster)
                && self.has_ability_or_innate(caster, AbilityId::LVL_PAIN)
            {
                self.start_lvl_pain_curse(caster, target, damage);
            }
        }
    }

    fn start_lvl_pain_curse(&mut self, caster: Entity, target: Entity, damage: i32) {
        let duration = self.ab_ticks(caster, &DOOM_BRINGER_LVL_PAIN, "damage_debuff_duration", 0);
        self.store_modifier(
            target,
            Modifier::new(
                ModifierKind::StatMod {
                    effect: EffectId::LVL_PAIN_DEBUFF,
                    dispel: CoreDispel::Basic,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(caster),
                Some(Inflictor::Ability(AbilityId::LVL_PAIN)),
                Some(duration),
            ),
        );
        self.doom_bringer.lvl_pain_curses.push(LvlPainCurse {
            caster,
            target,
            damage,
        });
    }

    pub(super) fn finish_lvl_pain_curse(
        &mut self,
        target: Entity,
        caster: Entity,
        reason: RemovalReason,
    ) {
        let Some(index) = self
            .doom_bringer
            .lvl_pain_curses
            .iter()
            .position(|curse| curse.target == target && curse.caster == caster)
        else {
            return;
        };
        let curse = self.doom_bringer.lvl_pain_curses.remove(index);
        if reason != RemovalReason::Expired || !self.alive(caster) || !self.alive(target) {
            return;
        }
        let Some(center) = self.pos(target) else {
            return;
        };
        let data = &DOOM_BRINGER_LVL_PAIN;
        let divisor = self.ab_int(caster, data, "level_multiplier", 0).max(1);
        let level = self.level.get(target).map_or(1, |level| i32::from(level.0));
        let scale = if level % divisor == 0 {
            100 + self.ab_int(caster, data, "bonus_at_level_pct", 0)
        } else {
            100
        };
        let bonus = self.ab_int(caster, data, "bonus_damage_pct_base", 0);
        let damage = (i64::from(curse.damage) * i64::from(bonus * scale) / 10_000) as i32;
        if damage == 0 {
            return;
        }
        let radius = (self.ab_int(caster, data, "spread_radius", 0) * scale + 50) / 100;
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        for enemy in self.enemies_in_radius(caster, center, radius, true) {
            self.push_spell_hit(
                Some(caster),
                AbilityId::LVL_PAIN,
                enemy,
                damage,
                DamageKind::Magical,
                amp,
            );
        }
    }

    /// R — Doom: pierces Debuff Immunity, silences, prevents all healing (`restoration_bp = 0`),
    /// deals heavy Pure DoT, mutes with L25R talent, breaks & emits an AoE aura with Scepter
    /// (and can be self-cast with Scepter).
    pub(crate) fn cast_doom(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let Target::Unit(id) = target else {
            return false;
        };
        let Some(on) = self.of_wire(id).filter(|&u| self.alive(u)) else {
            return false;
        };
        let idx = level.min(2);
        let data = &DOOM_BRINGER_DOOM;
        let scepter_r = self.ab_int(caster, data, "scepter_aura_radius", idx);
        let self_cast = on == caster;
        if self_cast && scepter_r <= 0 {
            return false;
        }
        if !self_cast {
            let is_enemy = self
                .team
                .get(caster)
                .is_some_and(|t| self.team.get(on) != Some(t));
            if !is_enemy || self.structure(on) || self.def.get(on).is_some_and(|d| d.0.ancient) {
                return false;
            }
        }
        let cast_r = self.reach_of(caster, DOOM_BRINGER_DOOM.cast_range[0]);
        if !self_cast
            && !self.within_reach(
                caster,
                on,
                rules::units(cast_r + rules::CAST_RANGE_MOTION_BUFFER),
            )
        {
            return false;
        }
        let dur = self.ab_ticks(caster, data, "duration", idx).max(1);
        let does_mute = self.ab_int(caster, data, "does_mute", idx) > 0;
        let does_break = self.ab_int(caster, data, "does_break", idx) > 0;

        if self_cast {
            self.apply_ability_mod(
                caster,
                ModifierKind::StatMod {
                    effect: EffectId::DOOM_AURA_SELF,
                    dispel: CoreDispel::No,
                    stackable: false,
                    delta: StatDelta::ZERO,
                    flags: ModFlags::NONE,
                },
                Some(caster),
                AbilityId::DOOM,
                Some(dur),
            );
        } else {
            self.apply_doom_debuff(caster, on, idx, dur, does_mute, does_break);
        }
        if scepter_r > 0 {
            self.doom_bringer
                .doom_auras
                .retain(|a| !(a.caster == caster && a.carrier == on));
            self.doom_bringer.doom_auras.push(DoomScepterAura {
                caster,
                carrier: on,
                level: idx as u8,
                radius: scepter_r,
                does_mute,
                does_break,
                ticks_left: dur.min(u32::from(u16::MAX)) as u16,
            });
        }
        true
    }

    fn apply_doom_debuff(
        &mut self,
        caster: Entity,
        victim: Entity,
        lvl: usize,
        dur: u32,
        does_mute: bool,
        does_break: bool,
    ) {
        let dps = self.ab_int(caster, &DOOM_BRINGER_DOOM, "damage", lvl);
        let mut flags = ModFlags::SILENCED;
        if does_mute {
            flags = flags.and(ModFlags::MUTED);
        }
        if does_break {
            flags = flags.and(ModFlags::BROKEN);
        }
        self.apply_ability_mod(
            victim,
            ModifierKind::Periodic {
                effect: EffectId::DOOM,
                dispel: CoreDispel::No,
                interval_ticks: rules::TICKS_PER_SECOND as u16,
                amount: dps,
                kind: DamageKind::Pure,
                is_heal: false,
                lethal: true,
                since: self.tick,
                delta: StatDelta {
                    heal_amp_pct: -100,
                    ..StatDelta::ZERO
                },
                flags,
            },
            Some(caster),
            AbilityId::DOOM,
            Some(dur),
        );
        self.refresh_stats_of(victim);
    }

    /// Per-tick update for Devour charges/payouts, Scorched Earth pulses, and Scepter Doom auras.
    pub(crate) fn tick_doom_bringer(&mut self) {
        self.tick_devour_charges();
        self.pay_devour_payouts();
        self.tick_scorched_earth();
        self.tick_doom_auras();
    }

    fn tick_devour_charges(&mut self) {
        if !self.doom_bringer.devour_charges.is_empty() {
            let mut charges = std::mem::take(&mut self.doom_bringer.devour_charges);
            charges.retain_mut(|c| {
                let lvl = self.carried_level(c.unit, AbilityId::DEVOUR);
                if lvl == 0 {
                    return false;
                }
                let idx = usize::from(lvl.clamp(1, 4) - 1);
                let max_c = self
                    .ab_int(c.unit, &DOOM_BRINGER_DEVOUR, "AbilityCharges", idx)
                    .clamp(0, i32::from(u8::MAX)) as u8;
                if max_c == 0 {
                    return false;
                }
                if c.charges < max_c {
                    if c.restore_ticks > 1 {
                        c.restore_ticks -= 1;
                    } else {
                        c.charges += 1;
                        if c.charges < max_c {
                            let raw = self.ab_ticks(
                                c.unit,
                                &DOOM_BRINGER_DEVOUR,
                                "AbilityChargeRestoreTime",
                                idx,
                            );
                            c.restore_ticks = self
                                .cooldown_after_rate(c.unit, raw)
                                .clamp(1, u32::from(u16::MAX))
                                as u16;
                        } else {
                            c.restore_ticks = 0;
                        }
                    }
                }
                true
            });
            self.doom_bringer.devour_charges = charges;
        }
    }

    fn pay_devour_payouts(&mut self) {
        if !self.doom_bringer.devour_payouts.is_empty() {
            let mut due = Vec::new();
            let mut payouts = std::mem::take(&mut self.doom_bringer.devour_payouts);
            payouts.retain_mut(|p| {
                if p.ticks_left > 1 {
                    p.ticks_left -= 1;
                    true
                } else {
                    due.push((p.unit, p.bonus_gold));
                    false
                }
            });
            self.doom_bringer.devour_payouts = payouts;
            for (unit, gold) in due {
                if gold > 0
                    && let Some(seat) = self.seats.iter_mut().find(|s| s.unit == Some(unit))
                {
                    seat.adjust_gold(gold);
                }
            }
        }
    }

    fn tick_scorched_earth(&mut self) {
        let scorched_casters: Vec<(Entity, usize)> = self
            .entities
            .iter()
            .filter_map(|u| {
                if !self.alive(u) {
                    return None;
                }
                let since = self.modifiers.get(u)?.active().find_map(|h| {
                    (h.kind.effect_id() == EffectId::SCORCHED_EARTH).then_some(h.cached_radius)
                })??;
                let elapsed = self.tick.saturating_sub(since as u32);
                if elapsed == 0 || !elapsed.is_multiple_of(rules::TICKS_PER_SECOND) {
                    return None;
                }
                let lvl =
                    usize::from(self.carried_level(u, AbilityId::SCORCHED_EARTH).clamp(1, 4) - 1);
                Some((u, lvl))
            })
            .collect();
        for (caster, lvl) in scorched_casters {
            self.pulse_scorched_earth(caster, lvl);
        }
    }

    fn tick_doom_auras(&mut self) {
        if !self.doom_bringer.doom_auras.is_empty() {
            let mut auras = std::mem::take(&mut self.doom_bringer.doom_auras);
            auras.retain_mut(|a| {
                if a.ticks_left == 0 || !self.alive(a.carrier) {
                    return false;
                }
                a.ticks_left -= 1;
                let Some(center) = self.pos(a.carrier) else {
                    return false;
                };
                let enemies = self.enemies_in_radius(a.caster, center, a.radius, true);
                for enemy in enemies {
                    if enemy == a.carrier
                        || self.structure(enemy)
                        || self.kind.get(enemy) == Some(&UnitKind::Ward)
                    {
                        continue;
                    }
                    let already_doomed = self
                        .modifiers
                        .get(enemy)
                        .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == EffectId::DOOM));
                    if !already_doomed {
                        self.apply_doom_debuff(
                            a.caster,
                            enemy,
                            usize::from(a.level),
                            rules::TICKS_PER_SECOND + 2,
                            a.does_mute,
                            a.does_break,
                        );
                    } else if let Some(mods) = self.modifiers.get_mut(enemy)
                        && let Some(h) = mods
                            .0
                            .iter_mut()
                            .find(|h| h.kind.effect_id() == EffectId::DOOM)
                        && let Some(ref mut left) = h.ticks_left
                        && *left < 3
                    {
                        *left = 3;
                    }
                }
                a.ticks_left > 0
            });
            self.doom_bringer.doom_auras = auras;
        }
    }

    /// Cleans up Doom state on death, reincarnation, or `ResetHero` (`full = true`).
    pub(crate) fn teardown_doom_bringer(&mut self, entity: Entity, full: bool) {
        self.doom_bringer
            .doom_auras
            .retain(|a| a.carrier != entity && (!full || a.caster != entity));
        let targets: Vec<_> = self
            .doom_bringer
            .lvl_pain_curses
            .iter()
            .filter(|curse| curse.caster == entity && curse.target != entity)
            .map(|curse| curse.target)
            .collect();
        self.doom_bringer
            .lvl_pain_curses
            .retain(|curse| curse.caster != entity && curse.target != entity);
        for target in targets {
            self.remove_modifiers_where(target, RemovalReason::Teardown, |held| {
                held.kind.effect_id() == EffectId::LVL_PAIN_DEBUFF && held.source == Some(entity)
            });
        }
        if full {
            self.doom_bringer
                .devour_charges
                .retain(|c| c.unit != entity);
            self.doom_bringer
                .devour_payouts
                .retain(|p| p.unit != entity);
            if let Some(book) = self.abilities.get_mut(entity) {
                book.slots.retain(|s| NeutralAbility::of(s.id).is_none());
            }
        }
    }
}
