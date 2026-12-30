//! Largo (`npc_dota_hero_largo`) abilities: Catchy Lick, Frogstomp, Croak of Genius,
//! Encore (innate + Shard), and Amphibian Rhapsody (+ Bullbelly Blitz, Hotfeet Hustle,
//! Island Elixir rhythm songs).

use dotaoss_proto::{AbilityId, EffectId, Period, Target, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, Modifier, World};
use dotaoss_core::heroes::largo::data::{
    LARGO_AMPHIBIAN_RHAPSODY_V, LARGO_ENCORE_V, LARGO_SONG_DOUBLE_TIME_V, LARGO_SONG_FIGHT_SONG_V,
    LARGO_SONG_GOOD_VIBRATIONS_V,
};

pub const MAX_LARGO_FROGSTOMPS: usize = 32;
pub const MAX_LARGO_RHAPSODIES: usize = 16;
pub const MAX_LARGO_RUNE_PULLS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FrogstompZone {
    pub caster: Entity,
    pub center: Vec2,
    pub level: u8,
    pub active: bool,
    pub radius: i32,
    pub stomps_left: u8,
    pub period: Period,
    pub next_stomp_ticks: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RhapsodyStance {
    pub caster: Entity,
    pub level: u8,
    pub beat_timer: u16,
    pub beat_interval: u16,
    pub grace_ticks: u16,
    pub strummed_this_beat: u8,
    pub first_song_this_beat: Option<AbilityId>,
    /// Whether he has strummed a song in it: from then on it disarms him (measured on build 7029).
    pub strummed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LickRunePull {
    pub caster: Entity,
    pub rune: Entity,
    pub start: Vec2,
    pub end: Vec2,
    pub start_tick: u32,
    pub duration: u32,
}

/// Runtime state for Largo abilities. Contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x5C)]
pub struct LargoState {
    pub frogstomps: Vec<FrogstompZone>,
    pub rhapsodies: Vec<RhapsodyStance>,
    pub rune_pulls: Vec<LickRunePull>,
    pub groovin_casters: Vec<Entity>,
}

impl World {
    pub fn is_largo_periodic_unamplified(effect: EffectId) -> bool {
        effect == EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF
    }
    pub fn groovin_stacks(&self, entity: Entity) -> u16 {
        self.stacks_of(entity, EffectId::LARGO_GROOVIN)
    }
    pub fn is_largo_song(id: AbilityId) -> bool {
        crate::game::LARGO_SONGS.contains(&id)
    }
    pub fn is_in_amphibian_rhapsody(&self, entity: Entity) -> bool {
        self.largo.rhapsodies.iter().any(|r| r.caster == entity)
    }
    /// Encore innate buff duration amplification in percent (e.g. `15 + level`).
    pub fn encore_buff_amp_pct(&self, source: Entity) -> i32 {
        if !self.alive(source)
            || self.wears_illusion(source)
            || !self.passive_active(source, AbilityId::ENCORE)
            || !self.has_ability_or_innate(source, AbilityId::ENCORE)
        {
            return 0;
        }
        self.lv_int(source, &LARGO_ENCORE_V.buff_amplification, 0)
    }
    /// Mana a cast of `id` costs less than its rank's: Largo's Groovin' song discount, and Spell
    /// Steal's talent discount on a stolen spell.
    pub fn largo_song_mana_reduction(&self, entity: Entity, id: AbilityId, level: u8) -> i32 {
        let stolen = self.stolen_mana_reduction(entity, id, level);
        if !Self::is_largo_song(id) {
            return stolen;
        }
        let stacks = i32::from(self.groovin_stacks(entity));
        if stacks == 0 {
            return stolen;
        }
        let idx = usize::from(level.clamp(1, 3) - 1);
        let reduction = match id {
            AbilityId::LARGO_SONG_FIGHT_SONG => {
                &LARGO_SONG_FIGHT_SONG_V.song_cost_reduction_per_stack
            }
            AbilityId::LARGO_SONG_DOUBLE_TIME => {
                &LARGO_SONG_DOUBLE_TIME_V.song_cost_reduction_per_stack
            }
            _ => &LARGO_SONG_GOOD_VIBRATIONS_V.song_cost_reduction_per_stack,
        };
        let per_milli = self.lv(entity, reduction, idx).0;
        (i64::from(per_milli) * i64::from(stacks) / 1000) as i32 + stolen
    }
    pub fn rune_lick_refunds_mana(
        &self,
        caster: Entity,
        ability: AbilityId,
        target: Target,
    ) -> bool {
        ability == AbilityId::CATCHY_LICK
            && self
                .rune_target(caster, AbilityId::CATCHY_LICK, target)
                .is_some()
    }
    pub fn croak_reverb_health_bonus(&self, victim: Entity, modifier: &Modifier) -> i32 {
        if modifier.kind.effect_id() != EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF {
            return 0;
        }
        let pct = self.modifiers.cached_radius(modifier).unwrap_or(0);
        let hp = self
            .stats
            .get(victim)
            .map_or(0, |stats| stats.max_hp.to_int());
        hp.saturating_mul(pct) / 100
    }
    /// Whether Largo may strum two songs on a beat, so that none has the others wait.
    pub fn strums_double_songs(&self, caster: Entity) -> bool {
        self.lv_int(caster, &LARGO_AMPHIBIAN_RHAPSODY_V.double_song, 0) > 0
    }
}
