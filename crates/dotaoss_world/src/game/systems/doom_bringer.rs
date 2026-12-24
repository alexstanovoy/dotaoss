//! Doom (`npc_dota_hero_doom_bringer`) abilities: Devour, Scorched Earth, Infernal Blade,
//! Doom, and Lvl? Pain (innate).

use dotaoss_core::heroes::doom_bringer::data::{
    DOOM_BRINGER_DEVOUR, DOOM_BRINGER_DOOM, DOOM_BRINGER_INFERNAL_BLADE,
};
use dotaoss_core::{
    Damage, Lv, ModFlags, ModifierKind, NeutralAbility, StatDelta, ability_def, beats, kind_def,
    rules, ticks_of_ms,
};
use dotaoss_proto::game_limits::MAX_ABILITY_SLOTS;
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Period, Target, UnitKind};

use super::cadence::{self, period_of};
use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::carriers::Carrier;
use crate::game::{
    AbilityState, CooldownAdjust, HitEffect, Landed, Modifier, RemovalReason, World,
};
use dotaoss_core::heroes::doom_bringer::data::{
    DOOM_BRINGER_DEVOUR_V, DOOM_BRINGER_DOOM_V, DOOM_BRINGER_INFERNAL_BLADE_V,
    DOOM_BRINGER_LVL_PAIN_V, DOOM_BRINGER_SCORCHED_EARTH_V,
};

const MAX_DEVOUR_STOLEN_SLOTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DevourPayout {
    pub unit: Entity,
    pub bonus_gold: i32,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DoomScepterAura {
    pub caster: Entity,
    pub carrier: Entity,
    pub level: u8,
    pub radius: i32,
    pub does_mute: bool,
    pub does_break: bool,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LvlPainCurse {
    pub caster: Entity,
    pub team: dotaoss_proto::Team,
    pub target: Entity,
    pub damage: Fixed,
}

/// Active Doom runtime state. Empty by default (contributes zero bytes to `StateHash`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct DoomBringerState {
    #[cfg(test)]
    pub devour_charges: [u8; 0],
    pub devour_payouts: Vec<DevourPayout>,
    pub doom_auras: Vec<DoomScepterAura>,
    /// Who switched a permanent Scorched Earth off: it stays off until cast again.
    pub scorched_earth_off: Vec<Entity>,
}

impl DoomBringerState {
    pub fn is_idle(&self) -> bool {
        let Self {
            devour_payouts,
            doom_auras,
            scorched_earth_off,
            ..
        } = self;
        devour_payouts.is_empty() && doom_auras.is_empty() && scorched_earth_off.is_empty()
    }
}

impl StateHash for DoomBringerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.devour_payouts.is_empty() {
            fnv.u8(0x9b);
            self.devour_payouts.state_hash(fnv);
        }
        if !self.doom_auras.is_empty() {
            fnv.u8(0x9c);
            self.doom_auras.state_hash(fnv);
        }
        if !self.scorched_earth_off.is_empty() {
            fnv.u8(0x9d);
            self.scorched_earth_off.state_hash(fnv);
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
        if !is_creep || self.is_creep_hero(target) {
            return false;
        }
        let data = &DOOM_BRINGER_DEVOUR_V;
        let can_ancient = self.lv_int(caster, &data.can_target_ancient, lvl) > 0;
        let is_ancient = self.def.get(target).is_some_and(|d| d.0.ancient);
        if is_ancient {
            return can_ancient;
        }
        let max_level = self.lv_int(caster, &data.creep_level, lvl);
        let creep_lvl = i32::from(self.neutral.get(target).map_or_else(
            || self.level.get(target).map_or(1, |l| l.0),
            |kind| kind.neutral().creep_level,
        ));
        creep_lvl <= max_level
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

        let adjust = self.consume_ability_charge(caster, AbilityId::DEVOUR)?;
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
        );

        self.schedule_devour_payout(caster, idx);
        Some(adjust)
    }

    fn schedule_devour_payout(&mut self, caster: Entity, idx: usize) {
        // Apply digestion buff (`modifier_doom_bringer_devour`, 66s = 1980 ticks) and schedule bonus gold.
        let digest_ticks = ticks_of_ms(66_000);
        let bonus_gold = self.lv_int(caster, &DOOM_BRINGER_DEVOUR_V.bonus_gold, idx);
        self.apply_ability_mod(
            caster,
            ModifierKind::stat_mod_stackable(EffectId::DEVOUR, StatDelta::ZERO, ModFlags::NONE),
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
            .position(|s| {
                !crate::game::project::slot_shown(s) || dotaoss_core::is_hero_innate(s.id)
            })
            .unwrap_or(book.slots.len());
        book.slots
            .splice(insert_at..insert_at, stolen.into_iter().take(room));
    }

    fn devour_shard_bonus(&self, caster: Entity, inflictor: Option<Inflictor>, bonus: &Lv) -> i32 {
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
        self.lv_int(caster, bonus, usize::from(level - 1))
    }

    pub(super) fn devour_ability_radius(
        &self,
        caster: Entity,
        inflictor: Option<Inflictor>,
        radius: i32,
    ) -> i32 {
        let bonus =
            self.devour_shard_bonus(caster, inflictor, &DOOM_BRINGER_DEVOUR_V.bonus_aoe_pct);
        (radius * (100 + bonus) + 50) / 100
    }

    pub(crate) fn devour_spell_amp_bp(
        &self,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
    ) -> i32 {
        source.map_or(0, |caster| {
            self.devour_shard_bonus(
                caster,
                inflictor,
                &DOOM_BRINGER_DEVOUR_V.bonus_spell_amp_pct,
            ) * 100
        })
    }

    /// W — Scorched Earth: buffs movement speed and HP regen around the caster and deals periodic
    /// AoE Magical damage to nearby enemies. With L25L talent (`is_permanent = 1`) it is on from the
    /// moment the talent is learned, and a cast toggles it off and on again.
    pub(crate) fn cast_scorched_earth(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let idx = level.min(3);
        let data = &DOOM_BRINGER_SCORCHED_EARTH_V;
        let is_perm = self.lv_int(caster, &data.is_permanent, idx) > 0;
        let already_on = self.has_effect(caster, EffectId::SCORCHED_EARTH);
        if is_perm && already_on {
            self.remove_stat_modifiers_where(caster, RemovalReason::Replaced, |m| {
                m.kind.effect_id() == EffectId::SCORCHED_EARTH
            });
            self.doom_bringer.scorched_earth_off.push(caster);
            return true;
        }
        self.doom_bringer
            .scorched_earth_off
            .retain(|&unit| unit != caster);
        let dur = (!is_perm).then(|| self.lv_ticks(caster, &data.duration, idx).max(1));
        self.light_scorched_earth(caster, idx, dur);
        true
    }

    /// Keeps the permanent Scorched Earth burning on whoever has it and has not switched it off.
    fn keep_permanent_scorched_earth(&mut self) {
        let carriers = self.snapshot_carrier(Carrier::Ability(AbilityId::SCORCHED_EARTH), false);
        for &caster in &carriers {
            let Some(idx) = self
                .carried_level(caster, AbilityId::SCORCHED_EARTH)
                .checked_sub(1)
                .map(usize::from)
            else {
                continue;
            };
            if self.alive(caster)
                && !self.wears_illusion(caster)
                && self.lv_int(caster, &DOOM_BRINGER_SCORCHED_EARTH_V.is_permanent, idx) > 0
                && !self.has_effect(caster, EffectId::SCORCHED_EARTH)
                && !self.doom_bringer.scorched_earth_off.contains(&caster)
            {
                self.light_scorched_earth(caster, idx, None);
            }
        }
        self.entity_scratch.recycle(carriers);
    }

    fn light_scorched_earth(&mut self, caster: Entity, idx: usize, duration: Option<u32>) {
        let m = Modifier::from_delta(
            ModifierKind::stat_mod(
                EffectId::SCORCHED_EARTH,
                self.laid_stat(EffectId::SCORCHED_EARTH, caster, idx).delta,
                ModFlags::NONE,
            ),
            Some(caster),
            Some(Inflictor::Ability(AbilityId::SCORCHED_EARTH)),
            duration,
        );
        let m = m.with_cached_radius(Some(self.tick as i32));
        self.put_stat_modifier(caster, m);
    }

    pub(crate) fn pulse_scorched_earth(&mut self, caster: Entity, lvl: usize) {
        let Some(pos) = self.pos(caster) else {
            return;
        };
        let data = &DOOM_BRINGER_SCORCHED_EARTH_V;
        let radius = self.lv_int(caster, &data.radius, lvl);
        let dps = self.lv_int(caster, &data.damage_per_second, lvl);
        let enemies = self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), true);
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
        if !self.pay_attack_modifier_cost(by, ab, lvl) {
            return HitEffect::None;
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
            let data = &DOOM_BRINGER_INFERNAL_BLADE_V;
            let stun = self.lv_ticks(by, &data.ministun_duration, idx).max(1);
            self.apply_ability_mod(
                on,
                ModifierKind::Stunned,
                Some(by),
                AbilityId::INFERNAL_BLADE,
                Some(stun),
            );
            let max_hp = self.stats.get(on).map_or(Fixed::ZERO, |s| s.max_hp);
            let pct_milli = i64::from(self.lv(by, &data.burn_damage_pct, idx).0);
            let burn = Damage::whole(self.lv_int(by, &data.burn_damage, idx))
                .saturating_add(Damage::fixed(max_hp).ratio(pct_milli, 100_000));
            let (whole, fraction) = Modifier::split_damage_amount(burn);
            let burn_dur = self.lv_ticks(by, &data.burn_duration, idx).max(1);
            let kind = ModifierKind::periodic(
                EffectId::INFERNAL_BLADE_BURN,
                Period::SECOND,
                whole,
                DamageKind::Magical,
                false,
                true,
                self.tick,
                dotaoss_core::PeriodicStats::ZERO,
                ModFlags::NONE,
            );
            self.put_stat_modifier(
                on,
                Modifier::from_delta(
                    kind,
                    Some(by),
                    Some(Inflictor::Ability(AbilityId::INFERNAL_BLADE)),
                    Some(burn_dur),
                )
                .with_damage_fraction(fraction),
            );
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
            let damage = blow.health_lost;
            if let Some(curse) = self
                .owned_effects
                .records
                .lvl_pain_curses
                .iter_mut()
                .find(|curse| curse.caster == caster && curse.target == target)
            {
                curse.damage += damage;
            } else if blow.attack
                && !blow.reflected
                && blow.inflictor != Some(Inflictor::Ability(AbilityId::HEADSHOT))
                && self.is_hero(target)
                && self.alive(target)
                && self.alive(caster)
                && self.foes(caster, target)
                && !self.wears_illusion(caster)
                && self.passive_active(caster, AbilityId::LVL_PAIN)
                && self.has_ability_or_innate(caster, AbilityId::LVL_PAIN)
            {
                self.start_lvl_pain_curse(caster, target, damage);
            }
        }
    }

    fn start_lvl_pain_curse(&mut self, caster: Entity, target: Entity, damage: Fixed) {
        let duration = self.lv_ticks(caster, &DOOM_BRINGER_LVL_PAIN_V.damage_debuff_duration, 0);
        self.apply_modifier(
            super::modifiers::ApplyCtx::fixed(target),
            Modifier::from_delta(
                ModifierKind::state(EffectId::LVL_PAIN_DEBUFF, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::LVL_PAIN)),
                Some(duration),
            ),
        );
        self.register_owned_record(LvlPainCurse {
            caster,
            team: *self.team.get(caster).expect("attacker has a team"),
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
        let Some(curse) = self
            .owned_effects
            .records
            .lvl_pain_curses
            .extract(|curse| curse.target == target && curse.caster == caster)
            .pop()
        else {
            return;
        };
        if reason != RemovalReason::Expired || !self.alive(target) {
            return;
        }
        let Some(center) = self.pos(target) else {
            return;
        };
        let data = &DOOM_BRINGER_LVL_PAIN_V;
        let divisor = self.lv_int(caster, &data.level_multiplier, 0).max(1);
        let level = self.level.get(target).map_or(1, |level| i32::from(level.0));
        let scale = if level % divisor == 0 {
            100 + self.lv_int(caster, &data.bonus_at_level_pct, 0)
        } else {
            100
        };
        let bonus = self.lv_int(caster, &data.bonus_damage_pct_base, 0);
        let damage = curse.damage.mul_ratio(bonus * scale, 10_000);
        if damage == Fixed::ZERO {
            return;
        }
        let radius = self.lv_int(caster, &data.spread_radius, 0);
        for enemy in self.enemy_area_targets(caster, center, crate::game::Radius::aoe(radius), true)
        {
            self.hits.push_back(crate::game::Hit::spell_damage(
                Some(caster),
                Some(Inflictor::Ability(AbilityId::LVL_PAIN)),
                enemy,
                damage,
                DamageKind::Magical,
            ));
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
        let data = &DOOM_BRINGER_DOOM_V;
        let scepter_r = self.lv_int(caster, &data.scepter_aura_radius, idx);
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
        let dur = self.lv_ticks(caster, &data.duration, idx).max(1);
        let does_mute = self.lv_int(caster, &data.does_mute, idx) > 0;
        let does_break = self.lv_int(caster, &data.does_break, idx) > 0;

        if self_cast {
            self.apply_ability_mod(
                caster,
                ModifierKind::state(EffectId::DOOM_AURA_SELF, ModFlags::NONE),
                Some(caster),
                AbilityId::DOOM,
                Some(dur),
            );
        } else {
            self.dispel(
                on,
                crate::game::Dispel::Buffs,
                crate::game::DispelPower::Basic,
            );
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
        let dps = self.lv_int(caster, &DOOM_BRINGER_DOOM_V.damage, lvl);
        let mut flags = ModFlags::SILENCED.and(ModFlags::DISABLE_HEALING);
        if does_mute {
            flags = flags.and(ModFlags::MUTED);
        }
        if does_break {
            flags = flags.and(ModFlags::BROKEN);
        }
        self.apply_ability_stat_mod(
            victim,
            ModifierKind::periodic(
                EffectId::DOOM,
                Period::SECOND,
                dps,
                DamageKind::Pure,
                false,
                true,
                self.tick,
                dotaoss_core::PeriodicStats::ZERO,
                flags,
            ),
            Some(caster),
            AbilityId::DOOM,
            Some(dur),
        );
    }

    /// Per-tick update for Devour charges/payouts, Scorched Earth pulses, and Scepter Doom auras.
    #[inline(never)]
    pub(crate) fn tick_doom_bringer(&mut self) {
        self.pay_devour_payouts();
        self.sync_devour_neutral_levels();
        self.keep_permanent_scorched_earth();
        self.tick_scorched_earth();
        self.tick_doom_auras();
    }

    fn sync_devour_neutral_levels(&mut self) {
        let target = dotaoss_core::neutral_ability_level(self.clock(), self.schedule());
        if target <= 1 {
            return;
        }
        let carriers: Vec<Entity> = self
            .entities
            .iter()
            .filter(|&u| {
                self.alive(u)
                    && !self.wears_illusion(u)
                    && self.carried_level(u, AbilityId::DEVOUR) > 0
            })
            .collect();
        for hero in carriers {
            if let Some(book) = self.abilities.get_mut(hero) {
                for slot in &mut book.slots {
                    if NeutralAbility::of(slot.id).is_some()
                        && let Some(def) = ability_def(slot.id)
                    {
                        let want = target.min(def.max_level);
                        if slot.level < want {
                            slot.level = want;
                        }
                    }
                }
            }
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
                    (h.kind.effect_id() == EffectId::SCORCHED_EARTH)
                        .then_some(self.modifiers.cached_radius(h))
                })??;
                let elapsed = self.tick.saturating_sub(since as u32);
                if elapsed == 0 || !cadence::beats(elapsed, period_of(rules::TICKS_PER_SECOND)) {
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
                let enemies = self.enemy_area_targets(
                    a.caster,
                    center,
                    crate::game::Radius::aoe(a.radius),
                    true,
                );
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
                            .iter_mut()
                            .find(|h| h.kind.effect_id() == EffectId::DOOM)
                    {
                        h.prolong_to(3);
                    }
                }
                a.ticks_left > 0
            });
            self.doom_bringer.doom_auras = auras;
        }
    }

    /// Cleans up Doom state on death, reincarnation, or `ResetHero` (`full = true`).
    #[inline(never)]
    pub(crate) fn teardown_doom_bringer(&mut self, entity: Entity, full: bool) {
        self.doom_bringer
            .doom_auras
            .retain(|a| a.carrier != entity && (!full || a.caster != entity));
        self.owned_effects
            .records
            .lvl_pain_curses
            .retain(|curse| curse.target != entity);
        if full {
            self.doom_bringer
                .scorched_earth_off
                .retain(|&unit| unit != entity);
            self.doom_bringer
                .devour_payouts
                .retain(|p| p.unit != entity);
            if let Some(book) = self.abilities.get_mut(entity) {
                book.slots.retain(|s| NeutralAbility::of(s.id).is_none());
            }
        }
    }
}
