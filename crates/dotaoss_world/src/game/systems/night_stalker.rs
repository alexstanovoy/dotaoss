//! Night Stalker (`npc_dota_hero_night_stalker`) abilities: Void, Crippling Fear,
//! Midnight Feast, Hunter in the Night (innate), and Dark Ascension.

use dotaoss_core::{Damage, ModFlags, ModifierKind, Ms, PeriodicStats, ability_def, rules};
use dotaoss_proto::{AbilityId, DamageKind, EffectId, Inflictor, Target, UnitKind};

use super::cadence::period_of_ms;
use crate::engine::Entity;
use crate::game::{Landed, Modifier, World};
use dotaoss_core::heroes::night_stalker::data::{
    NIGHT_STALKER_CRIPPLING_FEAR_V, NIGHT_STALKER_DARKNESS_V, NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V,
    NIGHT_STALKER_MIDNIGHT_FEAST_V, NIGHT_STALKER_VOID_V,
};

/// Void night-time ministun duration (0.1s = 3 ticks).
const VOID_NIGHT_MINISTUN_TICKS: u32 = 3;

/// Resets basic ability cooldowns for a hero holding Hunter in the Night with Aghanim's Scepter
/// upon scoring a hero kill (Dota 7.42a).
pub(crate) fn reset_scepter_basic_cooldowns(book: &mut crate::game::AbilityBook, scepter: bool) {
    let has_hunter = book
        .slots
        .iter()
        .any(|s| s.id == AbilityId::HUNTER_IN_THE_NIGHT && s.level > 0);
    if !has_hunter {
        return;
    }
    let resets = NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V
        .reset_cooldowns
        .value
        .talented(0, |key| {
            (scepter && key == "special_bonus_scepter") || book.has_talent_key(key)
        })
        .int()
        > 0;
    if !resets {
        return;
    }
    for state in &mut book.slots {
        if state.id != AbilityId::CEASELESS_DIRGE
            && ability_def(dotaoss_core::learn_group(state.id)).is_some_and(|def| !def.ultimate)
        {
            state.cooldown = 0;
        }
    }
}

impl World {
    fn apply_void_to(&mut self, caster: Entity, victim: Entity, level: usize, night: bool) {
        let dmg = self.lv_int(caster, &NIGHT_STALKER_VOID_V.damage, level);
        self.push_spell_hit(
            Some(caster),
            AbilityId::VOID,
            victim,
            dmg,
            DamageKind::Magical,
        );

        let duration = if night {
            &NIGHT_STALKER_VOID_V.duration_night
        } else {
            &NIGHT_STALKER_VOID_V.duration_day
        };
        let dur = self.lv_ticks(caster, duration, level);
        let slow = ModifierKind::stat_mod(
            EffectId::NIGHT_STALKER_VOID,
            self.laid_stat(EffectId::NIGHT_STALKER_VOID, caster, level)
                .delta,
            ModFlags::NONE,
        );
        self.apply_ability_mod(victim, slow, Some(caster), AbilityId::VOID, Some(dur));
        if night {
            self.apply_ability_mod(
                victim,
                ModifierKind::Stunned,
                Some(caster),
                AbilityId::VOID,
                Some(VOID_NIGHT_MINISTUN_TICKS),
            );
        }
        self.ensure_stats(victim);
    }

    /// Clears Night Stalker's artificial Dark Ascension night when the caster resets.
    #[inline(never)]
    pub(crate) fn clear_dark_ascension_on_reset(&mut self, entity: Entity) {
        if self.has_ability_slot(entity, AbilityId::DARK_ASCENSION)
            || self.wears_effect(entity, EffectId::DARK_ASCENSION)
        {
            self.dark_ascension_until = crate::game::DarkAscensionNight(0);
        }
    }

    /// Q — Void: Magical nuke + MS/AS slow (longer duration and 0.1s ministun at Night).
    /// With Aghanim's Shard (`cast_radius > 0`), strikes all the enemies around its target too.
    pub(crate) fn cast_void(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let night = self.time_of_day().night;
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::VOID, target, None, false) else {
            return false;
        };
        self.apply_void_to(caster, uc.target, level, night);
        self.apply_void_around(caster, uc.target, level, night);
        true
    }

    /// A spell block saves the target of a Void and none of the enemies around it.
    pub(crate) fn void_past_block(&mut self, caster: Entity, level: usize, target: Target) {
        if let Some(on) = self.unit_aimed_at(target) {
            let night = self.time_of_day().night;
            self.apply_void_around(caster, on, level, night);
        }
    }

    fn apply_void_around(&mut self, caster: Entity, on: Entity, level: usize, night: bool) {
        let radius = self.lv_int(caster, &NIGHT_STALKER_VOID_V.cast_radius, level);
        let Some(center) = self.pos(on).filter(|_| radius > 0) else {
            return;
        };
        let radius = crate::game::Radius::aoe(radius);
        for enemy in self.enemy_area_targets(caster, center, radius, true) {
            if enemy != on {
                self.apply_void_to(caster, enemy, level, night);
            }
        }
    }

    /// W — Crippling Fear: undispellable aura around caster silencing and dealing Magical DPS
    /// to nearby enemies (longer duration at Night).
    pub(crate) fn cast_crippling_fear(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let night = self.time_of_day().night;
        let duration = if night {
            &NIGHT_STALKER_CRIPPLING_FEAR_V.duration_night
        } else {
            &NIGHT_STALKER_CRIPPLING_FEAR_V.duration_day
        };
        let dur = self.lv_ticks(caster, duration, level);
        self.put_modifier(
            caster,
            Modifier::from_delta(
                ModifierKind::state(EffectId::CRIPPLING_FEAR_AURA, ModFlags::NONE),
                Some(caster),
                Some(Inflictor::Ability(AbilityId::CRIPPLING_FEAR)),
                Some(dur),
            )
            .with_cached_radius(Some(level as i32)),
        );
        self.keep_crippling_fear(caster, level);
        true
    }

    /// Lays on the enemies around `caster` the fear that silences and burns them, on their own
    /// clock and for a while after they leave.
    fn keep_crippling_fear(&mut self, caster: Entity, level: usize) {
        let Some(pos) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return;
        };
        let data = &NIGHT_STALKER_CRIPPLING_FEAR_V;
        let radius = self.lv_int(caster, &data.radius, level);
        let dps = self.lv_int(caster, &data.dps, level);
        let beat = Ms(self.lv(caster, &data.tick_rate, level).0 as u32);
        let (damage, fraction) =
            Modifier::split_damage_amount(Damage::whole(dps).ratio(i64::from(beat.0), 1000));
        let fear = ModifierKind::periodic(
            EffectId::CRIPPLING_FEAR,
            period_of_ms(beat),
            damage,
            DamageKind::Magical,
            false,
            true,
            self.tick,
            PeriodicStats::ZERO,
            ModFlags::SILENCED,
        );
        // Build 6997: the aura keeps refreshing its silence on debuff-immune
        // enemies, dormant until immunity ends, so its linger can still land
        // (only spell-immune couriers are left out).
        for enemy in self.enemy_area_targets(caster, pos, crate::game::Radius::aoe(radius), true) {
            if self.is_spell_blocked(enemy, false) {
                continue;
            }
            let worn = Modifier::from_delta(
                fear,
                Some(caster),
                Some(Inflictor::Ability(AbilityId::CRIPPLING_FEAR)),
                Some(rules::AURA_LINGER_TICKS),
            );
            self.keep_worn(enemy, worn.with_damage_fraction(fraction));
        }
    }

    /// E — Midnight Feast active: devours an enemy or neutral non-ancient creep during Night,
    /// killing it instantly and restoring a percentage of the caster's max HP and max Mana.
    pub(crate) fn cast_midnight_feast(
        &mut self,
        caster: Entity,
        level: usize,
        target: Target,
    ) -> bool {
        if !self.time_of_day().night {
            return false;
        }
        let Some(uc) =
            self.validate_unit_cast(caster, AbilityId::MIDNIGHT_FEAST, target, None, false)
        else {
            return false;
        };
        let is_creep = matches!(
            self.kind.get(uc.target).copied(),
            Some(
                UnitKind::CreepMelee
                    | UnitKind::CreepRanged
                    | UnitKind::CreepFlagbearer
                    | UnitKind::CreepSiege
                    | UnitKind::CreepNeutral
            )
        );
        let is_ancient = self.def.get(uc.target).is_some_and(|d| d.0.ancient);
        if !is_creep || is_ancient {
            return false;
        }
        self.kill_by_hp_removal(caster, uc.target);
        let hp_pct = self.lv_int(caster, &NIGHT_STALKER_MIDNIGHT_FEAST_V.hp_restore, level);
        let mp_pct = self.lv_int(caster, &NIGHT_STALKER_MIDNIGHT_FEAST_V.mp_restore, level);
        if let Some(st) = self.stats.get(caster).copied() {
            let heal = st.max_hp.scale_pct(hp_pct);
            self.heal_from_ability(caster, caster, AbilityId::MIDNIGHT_FEAST, heal);
            let mana_add = st.max_mana.scale_pct(mp_pct);
            self.restore_mana_from_ability(caster, caster, AbilityId::MIDNIGHT_FEAST, mana_add);
        }
        true
    }

    /// E — Midnight Feast passive: heals the attacker on attack landed (breakable, AD-ready).
    pub(crate) fn on_attack_landed_night_stalker(&mut self, blow: &Landed, heal_factor: i32) {
        let Some(by) = blow.source else {
            return;
        };
        let lvl = self.carried_level(by, AbilityId::MIDNIGHT_FEAST);
        if lvl == 0 {
            return;
        }
        let idx = usize::from(lvl - 1);
        let heal = self.lv_fixed(by, &NIGHT_STALKER_MIDNIGHT_FEAST_V.attack_heal, idx);
        self.heal_from_ability(
            by,
            by,
            AbilityId::MIDNIGHT_FEAST,
            heal.scale_pct(heal_factor),
        );
    }

    /// R — Dark Ascension: forces artificial Night, grants flying movement/vision and bonus
    /// attack damage.
    pub(crate) fn cast_dark_ascension(&mut self, caster: Entity, level: usize) -> bool {
        if !self.alive(caster) {
            return false;
        }
        let dur = self.lv_ticks(caster, &NIGHT_STALKER_DARKNESS_V.duration, level);
        self.dark_ascension_until.0 = self
            .dark_ascension_until
            .0
            .max(self.tick.saturating_add(dur));
        self.apply_ability_mod(
            caster,
            ModifierKind::stat_mod(
                EffectId::DARK_ASCENSION,
                self.laid_stat(EffectId::DARK_ASCENSION, caster, level)
                    .delta,
                ModFlags::FLIES
                    .and(ModFlags::FLYING_VISION)
                    .and(ModFlags::FREE_PATHING),
            ),
            Some(caster),
            AbilityId::DARK_ASCENSION,
            Some(dur),
        );
        self.refresh_stats();
        true
    }

    /// Per-tick pass for Night Stalker: renews what the active Crippling Fear auras lay.
    #[inline(never)]
    pub(crate) fn tick_night_stalker(&mut self) {
        let mut active: Vec<(Entity, usize)> = Vec::new();
        for e in self.entities.iter() {
            if !self.alive(e) || self.is_swallowed(e) {
                continue;
            }
            let Some(mods) = self.modifiers.get(e) else {
                continue;
            };
            for held in mods.active() {
                if held.kind.effect_id() == EffectId::CRIPPLING_FEAR_AURA {
                    let lvl = self.modifiers.cached_radius(held).unwrap_or(0).max(0) as usize;
                    active.push((e, lvl));
                }
            }
        }
        for (caster, lvl) in active {
            self.keep_crippling_fear(caster, lvl);
        }
    }
}
