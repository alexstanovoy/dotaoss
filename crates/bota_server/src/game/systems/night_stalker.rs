//! Night Stalker (`npc_dota_hero_night_stalker`) abilities: Void, Crippling Fear,
//! Midnight Feast, Hunter in the Night (innate), and Dark Ascension.

use bota_core::{Dispel, ModFlags, ModifierKind, StatDelta, ability_def, rules};
use bota_proto::{AbilityId, DamageKind, EffectId, Fixed, Inflictor, Target, UnitKind};

use crate::engine::Entity;
use crate::game::{Modifier, World};
use bota_core::heroes::night_stalker::data::{
    NIGHT_STALKER_CRIPPLING_FEAR_V, NIGHT_STALKER_DARKNESS_V, NIGHT_STALKER_HUNTER_IN_THE_NIGHT_V,
    NIGHT_STALKER_MIDNIGHT_FEAST_V, NIGHT_STALKER_VOID_V,
};

/// Void night-time ministun duration (0.1s = 3 ticks).
const VOID_NIGHT_MINISTUN_TICKS: u32 = 3;

/// Crippling Fear aura silence linger duration (0.5s = 15 ticks).
const CRIPPLING_FEAR_LINGER_TICKS: u32 = 15;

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
            && ability_def(bota_core::learn_group(state.id)).is_some_and(|def| !def.ultimate)
        {
            state.cooldown = 0;
        }
    }
}

impl World {
    fn heal_with_restoration(&mut self, unit: Entity, amount: Fixed) {
        if amount <= Fixed::ZERO || !self.alive(unit) {
            return;
        }
        let healed = super::restoration::heal_from(
            Some(unit),
            unit,
            amount,
            None,
            &self.stats,
            &mut self.health,
            &mut self.modifiers,
        );
        if healed > Fixed::ZERO {
            self.tell_healed(
                (unit, Inflictor::Ability(AbilityId::MIDNIGHT_FEAST)),
                unit,
                healed.to_int(),
                0,
            );
        }
    }

    fn apply_void_to(&mut self, caster: Entity, victim: Entity, level: usize, night: bool) {
        let dmg = self.lv_int(caster, &NIGHT_STALKER_VOID_V.damage, level);
        let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
        self.push_spell_hit(
            Some(caster),
            AbilityId::VOID,
            victim,
            dmg,
            DamageKind::Magical,
            amp,
        );

        let slow_ms = self.lv_int(caster, &NIGHT_STALKER_VOID_V.movespeed_slow, level);
        let slow_as = self.lv_int(caster, &NIGHT_STALKER_VOID_V.attackspeed_slow, level);
        let duration = if night {
            &NIGHT_STALKER_VOID_V.duration_night
        } else {
            &NIGHT_STALKER_VOID_V.duration_day
        };
        let dur = self.lv_ticks(caster, duration, level);
        let slow = ModifierKind::StatMod {
            effect: EffectId::NIGHT_STALKER_VOID,
            dispel: Dispel::Basic,
            delta: StatDelta {
                move_speed_pct: -(slow_ms as i16),
                attack_speed: -(slow_as as i16),
                ..StatDelta::ZERO
            },
            flags: ModFlags::NONE,
            stackable: false,
        };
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
    pub(crate) fn clear_dark_ascension_on_reset(&mut self, entity: Entity) {
        if self.has_ability_slot(entity, AbilityId::DARK_ASCENSION)
            || self.wears_effect(entity, EffectId::DARK_ASCENSION)
        {
            self.dark_ascension_until = crate::game::DarkAscensionNight(0);
        }
    }

    /// Q — Void: Magical nuke + MS/AS slow (longer duration and 0.1s ministun at Night).
    /// With Aghanim's Shard (`cast_radius > 0`), becomes a ground/unit-targeted AoE spell.
    pub(crate) fn cast_void(&mut self, caster: Entity, level: usize, target: Target) -> bool {
        let cast_radius = self.lv_int(caster, &NIGHT_STALKER_VOID_V.cast_radius, level);
        let night = self.time_of_day().night;
        if cast_radius > 0 {
            let Some((_, aim, _)) = self.validate_point_cast(caster, AbilityId::VOID, target, None)
            else {
                return false;
            };
            for enemy in self.enemy_area_targets(caster, aim, cast_radius, true) {
                self.apply_void_to(caster, enemy, level, night);
            }
            return true;
        }
        let Some(uc) = self.validate_unit_cast(caster, AbilityId::VOID, target, None, false) else {
            return false;
        };
        self.apply_void_to(caster, uc.target, level, night);
        true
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
            Modifier {
                cached_radius: Some(level as i32),
                ..Modifier::new(
                    ModifierKind::StatMod {
                        effect: EffectId::CRIPPLING_FEAR_AURA,
                        dispel: Dispel::No,
                        delta: StatDelta::ZERO,
                        flags: ModFlags::NONE,
                        stackable: false,
                    },
                    Some(caster),
                    Some(Inflictor::Ability(AbilityId::CRIPPLING_FEAR)),
                    Some(dur),
                )
            },
        );
        self.pulse_crippling_fear_silence(caster, level);
        true
    }

    fn pulse_crippling_fear_silence(&mut self, caster: Entity, level: usize) {
        let Some(pos) = self.pos(caster).filter(|_| self.alive(caster)) else {
            return;
        };
        let radius = self.lv_int(caster, &NIGHT_STALKER_CRIPPLING_FEAR_V.radius, level);
        let silence = ModifierKind::StatMod {
            effect: EffectId::CRIPPLING_FEAR,
            dispel: Dispel::No,
            delta: StatDelta::ZERO,
            flags: ModFlags::SILENCED,
            stackable: false,
        };
        // Build 6997: the aura keeps refreshing its silence on debuff-immune
        // enemies, dormant until immunity ends, so its linger can still land
        // (only spell-immune couriers are left out).
        for enemy in self.enemy_area_targets(caster, pos, radius, true) {
            if self.is_spell_blocked(enemy, false) {
                continue;
            }
            self.apply_ability_stat_mod(
                enemy,
                silence,
                Some(caster),
                AbilityId::CRIPPLING_FEAR,
                Some(CRIPPLING_FEAR_LINGER_TICKS),
            );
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
            let heal = Fixed {
                raw: (i64::from(st.max_hp.raw) * i64::from(hp_pct) / 100) as i32,
            };
            self.heal_with_restoration(caster, heal);
            let mana_add = Fixed {
                raw: (i64::from(st.max_mana.raw) * i64::from(mp_pct) / 100) as i32,
            };
            if mana_add > Fixed::ZERO
                && let Some(m) = self.mana.get_mut(caster)
            {
                m.restore(mana_add, st.max_mana);
            }
        }
        true
    }

    /// E — Midnight Feast passive: heals the attacker on attack landed (breakable, AD-ready).
    pub(crate) fn on_attack_landed_night_stalker(&mut self, by: Entity, on: Entity) {
        let lvl = self.carried_level(by, AbilityId::MIDNIGHT_FEAST);
        if lvl == 0
            || self.broken(by)
            || self.wears_illusion(by)
            || !self.alive(by)
            || self.structure(on)
            || self.kind.get(on) == Some(&UnitKind::Ward)
        {
            return;
        }
        let idx = usize::from(lvl - 1);
        let heal = self.lv_int(by, &NIGHT_STALKER_MIDNIGHT_FEAST_V.attack_heal, idx);
        if heal > 0 {
            self.heal_with_restoration(by, Fixed::from_int(heal));
        }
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
        let bonus_dmg = self.lv_int(caster, &NIGHT_STALKER_DARKNESS_V.bonus_damage, level);
        self.apply_ability_mod(
            caster,
            ModifierKind::StatMod {
                effect: EffectId::DARK_ASCENSION,
                dispel: Dispel::No,
                delta: StatDelta {
                    damage: bonus_dmg as i16,
                    ..StatDelta::ZERO
                },
                flags: ModFlags::FLIES
                    .and(ModFlags::FLYING_VISION)
                    .and(ModFlags::FREE_PATHING),
                stackable: false,
            },
            Some(caster),
            AbilityId::DARK_ASCENSION,
            Some(dur),
        );
        self.refresh_stats();
        true
    }

    /// Per-tick pass for Night Stalker: ticks active Crippling Fear auras (silence + Magical DPS).
    pub(crate) fn tick_night_stalker(&mut self) {
        let mut active: Vec<(Entity, usize, u32)> = Vec::new();
        for e in self.entities.iter() {
            if !self.alive(e) || self.is_swallowed(e) {
                continue;
            }
            let Some(mods) = self.modifiers.get(e) else {
                continue;
            };
            for held in mods.active() {
                if held.kind.effect_id() == EffectId::CRIPPLING_FEAR_AURA
                    && let (Some(left), Some(total)) = (held.ticks_left, held.ticks_total)
                {
                    let lvl = held.cached_radius.unwrap_or(0).max(0) as usize;
                    active.push((e, lvl, total.saturating_sub(left)));
                }
            }
        }
        for (caster, lvl, elapsed) in active {
            self.pulse_crippling_fear_silence(caster, lvl);
            let tick_rate = self
                .lv_ticks(caster, &NIGHT_STALKER_CRIPPLING_FEAR_V.tick_rate, lvl)
                .max(1);
            if elapsed == 0 || !elapsed.is_multiple_of(tick_rate) {
                continue;
            }
            let Some(pos) = self.pos(caster) else {
                continue;
            };
            let radius = self.lv_int(caster, &NIGHT_STALKER_CRIPPLING_FEAR_V.radius, lvl);
            let dps = self.lv_int(caster, &NIGHT_STALKER_CRIPPLING_FEAR_V.dps, lvl);
            let beats_per_sec = (rules::TICKS_PER_SECOND / tick_rate).max(1) as i32;
            let beat = (elapsed / tick_rate).saturating_sub(1) as i32;
            let beat_dmg = (dps * (beat + 1)) / beats_per_sec - (dps * beat) / beats_per_sec;
            if beat_dmg <= 0 {
                continue;
            }
            let amp = self.outgoing_spell_amp_bp(Some(caster), DamageKind::Magical);
            for enemy in self.enemy_area_targets(caster, pos, radius, true) {
                self.push_spell_hit(
                    Some(caster),
                    AbilityId::CRIPPLING_FEAR,
                    enemy,
                    beat_dmg,
                    DamageKind::Magical,
                    amp,
                );
            }
        }
    }
}
