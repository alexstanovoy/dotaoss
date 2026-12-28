//! Snapfire (`npc_dota_hero_snapfire`) abilities: Scatterblast, Firesnap Cookie, Lil' Shredder,
//! Gobble Up / Spit Out (Scepter), Mortimer Kisses, and Boomstick (innate).

use dotaoss_core::heroes::snapfire::MAX_SHRED_STACKS;
use dotaoss_core::{Dispel as CoreDispel, Lv, ModifierKind as Mk, StatDelta, isqrt64, rules};
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Inflictor, UnitKind};

use super::hitting::{HitCx, apply_hit_armor_cut};
use super::modifiers::resisted_with_amp;
use crate::engine::Entity;
use crate::game::{Hit, HitEffect, Modifier, Stats, World};
use dotaoss_core::heroes::snapfire::data::{
    SNAPFIRE_BOOMSTICK_V as BOOMSTICK_V, SNAPFIRE_MORTIMER_KISSES_V as MORTIMER_KISSES_V,
    SNAPFIRE_SPIT_CREEP_V as SPIT_CREEP_V,
};

/// The values a magma lob reads to fly: how fast it goes and how short or long a flight may be.
pub struct LobTravel {
    pub speed: &'static Lv,
    pub min_time: &'static Lv,
    pub max_time: &'static Lv,
}

pub const SPIT_CREEP_TRAVEL: LobTravel = LobTravel {
    speed: &SPIT_CREEP_V.projectile_speed,
    min_time: &SPIT_CREEP_V.min_lob_travel_time,
    max_time: &SPIT_CREEP_V.max_lob_travel_time,
};

pub const MORTIMER_KISSES_TRAVEL: LobTravel = LobTravel {
    speed: &MORTIMER_KISSES_V.projectile_speed,
    min_time: &MORTIMER_KISSES_V.min_lob_travel_time,
    max_time: &MORTIMER_KISSES_V.max_lob_travel_time,
};

impl HitCx<'_> {
    /// Lays the armor reduction of a Lil' Shredder shot, which counts against the shot's own damage
    /// (measured on build 7029).
    pub fn shred_with_lil_shredder(&mut self, blow: Hit, stat: &mut Stats, attacker_amp: i32) {
        let HitEffect::LilShredder {
            armor_tenths,
            armor_ticks,
        } = blow.effect
        else {
            return;
        };
        let struck = self
            .kind
            .get(blow.target)
            .is_some_and(|&kind| kind != UnitKind::Ward && !dotaoss_core::kind_def(kind).structure);
        let foes = blow.source.and_then(|by| self.team.get(by)) != self.team.get(blow.target);
        let Some(held) = (self.modifiers.get(blow.target)).filter(|_| struck && foes) else {
            return;
        };
        let stacks = held
            .active()
            .find_map(|held| match held.kind {
                Mk::Stacks { effect, stacks, .. } if effect == Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF => {
                    Some(stacks)
                }
                _ => None,
            })
            .unwrap_or(0);
        // One immune to debuffs wears it, dormant.
        let cuts = stacks < MAX_SHRED_STACKS && !crate::game::has_debuff_immunity(held);
        let shred = Mk::stacks_mod(
            Ef::SNAPFIRE_LIL_SHREDDER_DEBUFF,
            CoreDispel::Basic,
            stacks.saturating_add(1).min(MAX_SHRED_STACKS),
            MAX_SHRED_STACKS,
            StatDelta {
                armor_tenths,
                ..StatDelta::ZERO
            },
        );
        let ticks = resisted_with_amp(Some(stat), shred.kind, armor_ticks, attacker_amp);
        self.modifiers.put_raw(
            blow.target,
            Modifier::from_delta(
                shred,
                blow.source,
                Some(Inflictor::Ability(Ab::LIL_SHREDDER)),
                Some(ticks),
            ),
        );
        if cuts {
            let cut = Fixed::from_ratio(-i32::from(armor_tenths), 10);
            let on_it = self.modifiers.get(blow.target);
            apply_hit_armor_cut(stat, self.stats, on_it, blow.target, cut);
        }
    }
}

impl World {
    /// Innate — Boomstick: returns bonus outgoing damage (0..35% of `base_damage`) scaled
    /// inversely by distance between `attacker` and `target` (`distance_threshold_min`..`max`).
    /// Applies to attacks, those of illusions too, and abilities; respects Break and excludes
    /// buildings.
    pub fn boomstick_bonus_damage(
        &self,
        attacker: Entity,
        target: Entity,
        base_damage: i32,
    ) -> i32 {
        if base_damage <= 0
            || !self.passive_active(attacker, Ab::BOOMSTICK)
            || self.structure(target)
            || (!self.has_ability_or_innate(attacker, Ab::BOOMSTICK)
                && self.hero_innate(attacker) != Some(Ab::BOOMSTICK))
        {
            return 0;
        }
        let (Some(apos), Some(tpos)) = (self.pos(attacker), self.pos(target)) else {
            return 0;
        };
        let dist_raw = isqrt64((tpos - apos).length_squared());
        let min_d = i64::from(
            rules::units(self.lv_int(attacker, &BOOMSTICK_V.distance_threshold_min, 0)).raw,
        );
        let max_d = i64::from(
            rules::units(self.lv_int(attacker, &BOOMSTICK_V.distance_threshold_max, 0)).raw,
        )
        .max(min_d + 1);
        let amp_min_bp = i64::from(self.lv_int(attacker, &BOOMSTICK_V.damage_amp_min, 0)) * 100;
        let amp_max_bp = i64::from(self.lv_int(attacker, &BOOMSTICK_V.damage_amp_max, 0)) * 100;
        let amp_bp = if dist_raw <= min_d {
            amp_max_bp
        } else if dist_raw >= max_d {
            amp_min_bp
        } else {
            amp_min_bp + (amp_max_bp - amp_min_bp) * (max_d - dist_raw) / (max_d - min_d)
        };
        (i64::from(base_damage) * amp_bp / 10_000).max(0) as i32
    }
    pub fn is_cookie_hopping(&self, unit: Entity) -> bool {
        self.snapfire.hops.iter().any(|hop| hop.jumper == unit)
    }
}
