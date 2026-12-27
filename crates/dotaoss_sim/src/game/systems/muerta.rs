//! Muerta (`npc_dota_hero_muerta`) abilities: Dead Shot, The Calling, Gunslinger,
//! Spectral Slug (Shard), Pierce the Veil, and Supernatural (innate).

use dotaoss_core::ModFlags;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_CALLING_ZONES: usize = 16;
pub const MAX_RICOCHETS: usize = 16;
pub const MAX_RICOCHET_HITS: usize = 32;
pub const MAX_REVENANT_COOLDOWNS: usize = 32;
pub const REVENANT_HIT_COOLDOWN_TICKS: u16 = 45; // 1.5s per revenant per target

/// Active Dead Shot ricochet wave travelling after primary impact.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadShotRicochet {
    pub owner: Entity,
    pub team: Team,
    pub primary: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub total_distance: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    pub damage: i32,
    pub fear_ticks: u32,
    pub pierces_heroes: bool,
    pub hit: Vec<Entity>,
}

/// Per-(revenant_idx, target) remaining hit immunity ticks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RevenantHitCd {
    pub rev: u8,
    pub unit: Entity,
    pub ticks: u16,
}

/// Active The Calling zone with orbiting silencing revenants.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CallingZone {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub orbit_radius: i32,
    pub hit_radius: i32,
    pub num_revenants: u8,
    pub damage: i32,
    pub slow_pct: i16,
    pub silence_ticks: u32,
    pub remaining_ticks: u32,
    /// Current orbit angle in brads (0..65536).
    pub angle_brads: u16,
    /// Current angular speed in brads per 1000 ticks.
    pub omega_milli_brads: i32,
    /// Max angular speed in brads per 1000 ticks.
    pub omega_max_milli_brads: i32,
    /// Angular acceleration in brads per 1000 ticks per tick.
    pub accel_milli_brads: i32,
    /// Per-(revenant_idx, target) remaining hit immunity ticks.
    pub hit_cd: Vec<RevenantHitCd>,
}

/// Recorded cast level for an in-flight Dead Shot projectile (preserved across Lotus Orb reflection).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeadShotCastLevel {
    pub missile: Entity,
    pub level: u8,
    pub direction: Option<Vec2>,
}

/// Active Pierce the Veil caster whose physical lifesteal is converted to spell lifesteal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct VeilLifesteal {
    pub caster: Entity,
    pub pct: i32,
    /// When she is done changing form, which stuns her until then.
    pub formed_at: u32,
}

/// Match-scoped Muerta runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
#[state_hash(ext = 0x80)]
pub struct MuertaState {
    pub ricochets: Vec<DeadShotRicochet>,
    pub calling_zones: Vec<CallingZone>,
    pub dead_shot_levels: Vec<DeadShotCastLevel>,
    pub in_gunslinger: bool,
    pub veil_casters: Vec<VeilLifesteal>,
}

/// What Pierce the Veil makes of its bearer once she has changed form.
pub const VEIL_STATES: ModFlags = ModFlags::ETHEREAL.and(ModFlags::PHASED);

impl World {
    pub fn blocked_from_attacking_structures(&self, attacker: Entity) -> bool {
        self.has_effect(attacker, Ef::PIERCE_THE_VEIL)
    }
    pub fn attack_form_allows_target(&self, attacker: Entity, on: Entity) -> bool {
        (!self.attack_immune(on) || self.can_attack_ethereal(attacker))
            && !(self.structure(on) && self.blocked_from_attacking_structures(attacker))
    }
    /// Whether `attacker` can target and hit Ethereal units (active or learned Pierce the Veil).
    pub fn can_attack_ethereal(&self, attacker: Entity) -> bool {
        self.has_effect(attacker, Ef::PIERCE_THE_VEIL)
            || (self.carried_level(attacker, Ab::PIERCE_THE_VEIL) > 0
                && self.passive_active(attacker, Ab::PIERCE_THE_VEIL)
                && !self.wears_illusion(attacker))
    }
    /// Whether `attacker`'s attack against `target` deals Magical damage instead of Physical.
    /// Structures always take Physical damage.
    pub fn attack_deals_magical(&self, attacker: Entity, target: Entity) -> bool {
        if self.structure(target) {
            return false;
        }
        self.has_effect(attacker, Ef::PIERCE_THE_VEIL)
            || self.has_effect(attacker, Ef::BEX_COSMIC_HORROR_BEHAVIOR)
            || ((self.attack_immune(target) || self.attack_immune(attacker))
                && self.can_attack_ethereal(attacker))
    }
}
