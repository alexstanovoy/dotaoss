//! World-level deterministic state for Arc Warden's Flux burns, Magnetic Fields, Spark Wraiths,
//! Tempest Doubles and Runic Infusion stacks. Contributes zero bytes to `World`'s state hash
//! when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Global cap on Flux burns running at once.
pub const MAX_FLUXES: usize = 32;

/// Global cap on Magnetic Fields standing at once.
pub const MAX_MAGNETIC_FIELDS: usize = 32;

/// Global cap on Spark Wraiths waiting or lingering at once.
pub const MAX_SPARK_WRAITHS: usize = 64;

/// Global cap on live Tempest Doubles; one per seat at most.
pub const MAX_TEMPEST_DOUBLES: usize = 16;

/// Global cap on bodies holding Runic Infusion stacks.
pub const MAX_INFUSED_BODIES: usize = 32;

/// Most Runic Infusion stacks one body can hold.
pub const MAX_INFUSION_STACKS: u16 = 255;

/// One Flux burn, re-judged on every beat for whether its target stands alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FluxBurn {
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
    /// The original Double, when `caster` has taken over its burn.
    #[state_hash(ext = 0xD9)]
    pub handed_from: Option<Entity>,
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

/// A live Tempest Double and the clock of its penalty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TempestDouble {
    pub main: Entity,
    pub body: Entity,
    pub spawned_at: u32,
    pub expires_at: u32,
    pub max_penalty_pct: i16,
}

/// Power Runes one body has taken for Runic Infusion.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Infusion {
    pub body: Entity,
    pub stacks: u16,
}

/// Match-scoped Arc Warden runtime state. Emits zero bytes to `StateHash` when idle.
#[derive(Clone, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
#[state_hash(ext = 0xd8)]
pub struct ArcWardenState {
    pub fluxes: Vec<FluxBurn>,
    pub fields: Vec<MagneticField>,
    pub wraiths: Vec<SparkWraith>,
    pub doubles: Vec<TempestDouble>,
    pub infusions: Vec<Infusion>,
}

impl ArcWardenState {
    pub fn is_idle(&self) -> bool {
        let Self {
            fluxes,
            fields,
            wraiths,
            doubles,
            infusions,
        } = self;
        fluxes.is_empty()
            && fields.is_empty()
            && wraiths.is_empty()
            && doubles.is_empty()
            && infusions.is_empty()
    }
}
