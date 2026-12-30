//! World-level deterministic state for Arc Warden's Flux burns, Magnetic Fields, Spark Wraiths,
//! Tempest Doubles and Runic Infusion stacks. Contributes zero bytes to `World`'s state hash
//! when empty.

use dotaoss_proto::{AbilityId, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState};

/// Global cap on Flux burns running at once.
pub const MAX_FLUXES: usize = 32;

/// Global cap on Magnetic Fields standing at once.
pub const MAX_MAGNETIC_FIELDS: usize = 32;

/// Global cap on Spark Wraiths waiting or lingering at once.
pub const MAX_SPARK_WRAITHS: usize = 64;

/// Global cap on live Tempest Doubles; one per seat at most.
pub const MAX_TEMPEST_DOUBLES: usize = 16;

/// Global cap on saved Tempest Double ability cooldown entries.
pub const MAX_DOUBLE_COOLDOWNS: usize =
    MAX_TEMPEST_DOUBLES * dotaoss_proto::limits::MAX_ABILITY_SLOTS;

/// Global cap on bodies holding Runic Infusion stacks.
pub const MAX_INFUSED_BODIES: usize = 32;

/// Most Runic Infusion stacks one body can hold.
pub const MAX_INFUSION_STACKS: u16 = 255;

/// One Flux burn, re-judged on every beat for whether its target stands alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FluxBurn {
    pub id: u32,
    pub caster: Entity,
    pub target: Entity,
    pub next_beat: u32,
    pub ends_at: u32,
    pub beat_ticks: u16,
    pub beats: u16,
    /// Whether the last beat found the target alone: what the worn modifier shows.
    pub alone: bool,
    pub damage_per_second: i32,
    pub slow_pct: i16,
    pub silences: bool,
}

/// One standing Magnetic Field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MagneticField {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub ends_at: u32,
    pub attack_speed: i16,
}

/// One Spark Wraith: it waits, launches at the first enemy it sees, then only keeps its vision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SparkWraith {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub active_at: u32,
    pub ends_at: u32,
    pub damage: i32,
    pub slow_ticks: u32,
    pub slow_pct: i16,
    pub speed: i32,
    pub vision_ticks: u32,
    pub launched: bool,
}

/// A live Tempest Double and the rank, counted from zero, of the Tempest Double that made it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TempestDouble {
    pub main: Entity,
    pub body: Entity,
    pub rank: u8,
}

/// Power Runes one body has taken for Runic Infusion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Infusion {
    pub body: Entity,
    pub stacks: u16,
}

/// Saved Tempest Double ability cooldown expiry tick for one main hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DoubleCooldown {
    pub main: Entity,
    pub ability: AbilityId,
    pub ready_at: u32,
}

/// Match-scoped Arc Warden runtime state. Emits zero bytes to `StateHash` when idle.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen, IdleState)]
#[state_hash(ext = 0xd8)]
pub struct ArcWardenState {
    pub fluxes: Vec<FluxBurn>,
    pub fields: Vec<MagneticField>,
    pub wraiths: Vec<SparkWraith>,
    pub doubles: Vec<TempestDouble>,
    pub infusions: Vec<Infusion>,
    pub double_cooldowns: Vec<DoubleCooldown>,
}
