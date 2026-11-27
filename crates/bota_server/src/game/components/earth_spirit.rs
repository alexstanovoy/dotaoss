//! World-level deterministic state for Earth Spirit's Stone Remnants, kicked stones/units,
//! Rolling Boulder rolls, Geomagnetic Grip pulls, and Enchant Remnant petrifications.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Hard per-owner cap on active Stone Remnants.
pub const MAX_STONE_REMNANTS_PER_OWNER: usize = 10;

/// Global cap on active Stone Remnants across a match.
pub const MAX_STONE_REMNANTS: usize = 40;

/// Maximum concurrent Boulder Smash kicks in flight.
pub const MAX_EARTH_SPIRIT_KICKS: usize = 16;

/// Maximum concurrent Rolling Boulder rolls.
pub const MAX_EARTH_SPIRIT_ROLLS: usize = 16;

/// Maximum concurrent Geomagnetic Grip pulls.
pub const MAX_EARTH_SPIRIT_PULLS: usize = 16;

/// Maximum concurrent Enchant Remnant petrifications.
pub const MAX_EARTH_SPIRIT_PETRIFIES: usize = 16;

/// An invulnerable Stone Remnant placed on the map by Stone Caller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StoneRemnant {
    pub id: u32,
    pub owner: Entity,
    pub pos: Vec2,
    pub remaining_ticks: u32,
    pub magnetized: bool,
    pub explosion_left: u32,
}

/// A kicked Stone Remnant or kicked unit traveling along a Boulder Smash trajectory.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct KickedStone {
    pub owner: Entity,
    pub stone_id: Option<u32>,
    pub unit: Option<Entity>,
    pub pos: Vec2,
    pub dir_x: i32,
    pub dir_y: i32,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub remnant: bool,
    pub hit: Vec<Entity>,
}

/// An active Rolling Boulder windup or invulnerable roll.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RollingBoulderState {
    pub caster: Entity,
    pub dir_x: i32,
    pub dir_y: i32,
    pub delay_left: u16,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub rock_speed_per_tick: Fixed,
    pub rock_dist_mult: i32,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub rock_bonus_stun_ticks: u32,
    pub boosted: bool,
    pub hit: Vec<Entity>,
}

/// An active Geomagnetic Grip pull of a Stone Remnant or allied/petrified unit.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GeomagneticPull {
    pub owner: Entity,
    pub stone_id: Option<u32>,
    pub unit: Option<Entity>,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub silence_ticks: u32,
    pub remnant: bool,
    pub hit: Vec<Entity>,
}

/// An active Enchant Remnant petrification that shatters for AoE Magical damage on expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PetrifyState {
    pub caster: Entity,
    pub target: Entity,
    pub engaged: bool,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub aoe: i32,
}

/// Damage cadence for a single source and victim or self aura.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MagnetizeClock {
    pub source: Entity,
    pub unit: Entity,
    pub level: u8,
    pub dps: i32,
    pub next_beat: u32,
    pub aura: bool,
}

/// Match-scoped Earth Spirit runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x6F)]
pub struct EarthSpiritState {
    pub next_stone_id: u32,
    pub stones: Vec<StoneRemnant>,
    pub kicks: Vec<KickedStone>,
    pub rolls: Vec<RollingBoulderState>,
    pub pulls: Vec<GeomagneticPull>,
    pub petrifies: Vec<PetrifyState>,
    pub magnetize: Vec<MagnetizeClock>,
}

impl EarthSpiritState {
    pub fn is_idle(&self) -> bool {
        // Stone identifiers are issued on cast.
        let Self {
            next_stone_id: _,
            stones,
            kicks,
            rolls,
            pulls,
            petrifies,
            magnetize,
        } = self;
        stones.is_empty()
            && kicks.is_empty()
            && rolls.is_empty()
            && pulls.is_empty()
            && petrifies.is_empty()
            && magnetize.is_empty()
    }
}
