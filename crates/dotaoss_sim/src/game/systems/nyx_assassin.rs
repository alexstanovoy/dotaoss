//! Nyx Assassin (`npc_dota_hero_nyx_assassin`) abilities: Impale, Mind Flare,
//! Spiked Carapace, Burrow / Unburrow (Scepter), Vendetta, and Scarab Metabolism (innate).

use dotaoss_proto::{AbilityId as Ab, DamageKind as Dk, EffectId as Ef, Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World, push_bounded};
use dotaoss_core::heroes::nyx_assassin::data::NYX_ASSASSIN_VENDETTA_V;

pub const MAX_NYX_IMPALES: usize = 32;
pub const MAX_CARAPACE_TRACKS: usize = 16;
pub const MAX_SCARAB_TRACKS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct NyxImpale {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CarapaceTrack {
    pub wearer: Entity,
    pub reflected_sources: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ScarabHurt {
    pub unit: Entity,
    pub last_tick: u32,
}

/// A Spiked Carapace reflection, thrown back once the blows of the wave have settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CarapaceTrigger {
    pub wearer: Entity,
    pub attacker: Entity,
    pub amount: Fixed,
    pub kind: Dk,
}

/// Runtime state for Nyx Assassin's Impale waves, Spiked Carapace reflection memory,
/// and Scarab Metabolism out-of-combat damage timestamps.
/// Emits zero bytes to `StateHash` when empty so existing determinism pins stay unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x8b)]
pub struct NyxAssassinState {
    pub impales: Vec<NyxImpale>,
    pub carapace: Vec<CarapaceTrack>,
    pub scarab_hurt: Vec<ScarabHurt>,
}

impl NyxAssassinState {
    pub fn can_reflect(&self, wearer: Entity, attacker: Entity) -> bool {
        self.carapace
            .iter()
            .find(|track| track.wearer == wearer)
            .is_none_or(|track| {
                track.reflected_sources.len() < dotaoss_proto::game_limits::MAX_VIEW_UNITS
                    && !track.reflected_sources.contains(&attacker)
            })
    }

    pub fn record_reflection(&mut self, wearer: Entity, attacker: Entity) {
        if let Some(track) = self.carapace.iter_mut().find(|t| t.wearer == wearer) {
            track.reflected_sources.push(attacker);
            return;
        }
        push_bounded(
            &mut self.carapace,
            MAX_CARAPACE_TRACKS,
            CarapaceTrack {
                wearer,
                reflected_sources: vec![attacker],
            },
        );
    }
}

impl World {
    /// Whether `unit` is currently Burrowed (`modifier_nyx_assassin_burrow`).
    pub fn is_burrowed(&self, unit: Entity) -> bool {
        self.modifiers
            .get(unit)
            .is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::NYX_BURROW))
    }
    pub fn vendetta_attack_point(&self, attacker: Entity, point: u32) -> u32 {
        if !self.has_vendetta(attacker) {
            return point;
        }
        let level = usize::from(self.carried_level(attacker, Ab::VENDETTA).saturating_sub(1));
        let bonus = self.lv_int(
            attacker,
            &NYX_ASSASSIN_VENDETTA_V.attack_animation_bonus,
            level,
        );
        point * (100 - bonus.clamp(0, 100) as u32) / 100
    }
}
