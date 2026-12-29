//! Naga Siren (`npc_dota_hero_naga_siren`) abilities: Mirror Image, Ensnare, Rip Tide,
//! Reel In, Eelskin (innate), Song of the Siren, and Song of the Siren Cancel.

use dotaoss_core::rules;
use dotaoss_proto::{AbilityId, EffectId};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

/// Hard per-owner cap on Mirror Image illusions.
pub const MAX_MIRROR_IMAGE_ILLUSIONS_PER_OWNER: usize = 6;

/// Song of the Siren aura linger duration (0.4s = 12 ticks, matching Dota 7.42).
pub const SONG_LINGER_TICKS: u32 = 12;
/// Song of the Siren heals a tenth of a second at a time, each beat a tenth of its percent a second
/// (Dota's server, `wsb_per1`: 500 of an ally's 500000 a beat at 1%, beats at 1, 4, 7, ... ticks
/// after the cast).
pub const SONG_HEAL_BEAT_TICKS: u32 = 3;
pub const SONG_PERCENT_DENOMINATOR: i32 =
    100 * (rules::TICKS_PER_SECOND / SONG_HEAL_BEAT_TICKS) as i32;

/// Whether the beat of Song of the Siren's healing falls `elapsed` ticks into the song.
pub fn song_heals_at(elapsed: u32) -> bool {
    elapsed % SONG_HEAL_BEAT_TICKS == 1
}

/// Pending Mirror Image split resolving after `invuln_duration`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MirrorImageSplit {
    pub caster: Entity,
    pub level: u8,
    pub land_tick: u32,
}

/// Active Mirror Image illusion ownership entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MirrorImageIllusion {
    pub owner: Entity,
    pub illusion: Entity,
}

/// Match-scoped runtime state for Naga Siren; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x46)]
pub struct NagaSirenState {
    pub splits: Vec<MirrorImageSplit>,
    pub illusions: Vec<MirrorImageIllusion>,
    pub rip_tide_hits: Vec<(Entity, u8)>,
    pub nets: Vec<(Entity, Entity)>,
}

impl World {
    pub fn ensnare_excludes_target(&self, target: Entity) -> bool {
        self.stats.get(target).is_none_or(|stats| {
            stats.out_of_world
                || dotaoss_core::ability_blocked_by_invulnerability(
                    AbilityId::ENSNARE,
                    stats.invulnerable,
                    stats.song_sleep_only,
                )
        })
    }

    pub fn ensnare_targets_sleeping(&self, ability: AbilityId, target: Entity) -> bool {
        ability == AbilityId::ENSNARE && !self.ensnare_excludes_target(target)
    }
    pub fn ensnare_reel_in_slot(&self, caster: Entity, slot: usize) -> Option<usize> {
        let book = self.abilities.get(caster)?;
        if book.slots.get(slot)?.id != AbilityId::ENSNARE {
            return None;
        }
        book.slots
            .iter()
            .position(|slot| slot.id == AbilityId::REEL_IN_AD)
    }
    pub fn song_cancel_slot(&self, caster: Entity) -> Option<(usize, &crate::game::AbilityState)> {
        if !self.has_effect(caster, EffectId::SONG_OF_THE_SIREN_AURA) {
            return None;
        }
        self.abilities
            .get(caster)?
            .slots
            .iter()
            .enumerate()
            .find(|(_, slot)| slot.id == AbilityId::SONG_OF_THE_SIREN_CANCEL)
    }
}
