//! World-level deterministic state for Kez: Echo Slash echoes, Grappling Claw pulls, Kazurai
//! Katana bleeds, Raptor Dance strikes and Raven's Veil marks still on their way. Contributes
//! zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Echo Slash lines echoing at once across a match.
pub const MAX_ECHOES: usize = 16;

/// Grappling Claw pulls at once across a match.
pub const MAX_GRAPPLES: usize = 16;

/// Units impaled at once across a match.
pub const MAX_IMPALES: usize = 64;

/// Bleeding units across a match: one bleed for each Kez and target.
pub const MAX_BLEEDS: usize = 64;

/// Raptor Dances at once across a match.
pub const MAX_DANCES: usize = 8;

/// Parried attackers waiting for Kez's harder Shard crit at once across a match.
pub const MAX_RIPOSTES: usize = 16;

/// Falcon Rush lunges under way at once across a match.
pub const MAX_RUSHES: usize = 16;

/// Parries held at once across a match.
pub const MAX_PARRIES: usize = 16;

/// Raven's Veil marks on their way at once across a match.
pub const MAX_VEIL_MARKS: usize = 32;

/// An Echo Slash line that attacks again after each interval.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EchoSlash {
    pub owner: Entity,
    pub start: Vec2,
    pub end: Vec2,
    pub radius: i32,
    /// The share of Kez's attack damage each echo attack deals, in percent.
    pub attack_pct: i32,
    pub strikes_left: u8,
    pub next_in: u32,
    pub interval: u32,
}

/// A Grappling Claw pull under way. The forced motion it started owns the flight and the
/// landing; this record only names the pull for the readers that look Kez's pulls up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Grapple {
    pub owner: Entity,
    pub target: Entity,
}

/// The bleed one Kez's Katana attacks left on one unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Bleed {
    pub owner: Entity,
    pub target: Entity,
    /// Damage the bleed holds; it pays a share of it every second.
    pub pool: Fixed,
    pub ticks_left: u32,
    pub next_in: u32,
}

/// A Kazurai Katana stuck in a unit, which neither walks nor turns meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Impale {
    pub owner: Entity,
    pub target: Entity,
    /// The ability's level as it went in, counted from zero.
    pub level: u8,
    pub ticks_left: u32,
    /// Whether it has come out: its rupture and its attack are dealt and wait to be felt.
    pub out: bool,
}

/// A Raptor Dance attacking around Kez.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RaptorDance {
    pub owner: Entity,
    pub strikes_left: u8,
    pub next_in: u32,
    pub interval: u32,
    pub radius: i32,
    /// Fixed damage of each slash's attack before its max-health share.
    pub damage: i32,
    /// Max-health damage per slash, in thousandths of a percent.
    pub max_health_milli_pct: i32,
}

/// A Raven's Veil mark reaching an enemy hero when its blast does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct VeilMark {
    pub owner: Entity,
    pub target: Entity,
    pub land_in: u32,
    pub mark_ticks: u32,
}

/// An attacker Kez parried with Aghanim's Shard: his next critical strike on it is harder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Riposte {
    pub owner: Entity,
    pub target: Entity,
    pub bonus_crit: i32,
}

/// A Falcon Rush lunge under way: it holds on to `break_range` once started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Rush {
    pub owner: Entity,
    pub target: Entity,
}

/// The direction a parrying Kez faces, locked when the parry began.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Parry {
    pub owner: Entity,
    pub dir: Vec2,
}

/// Match-scoped Kez runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x83)]
pub struct KezState {
    pub echoes: Vec<EchoSlash>,
    pub grapples: Vec<Grapple>,
    pub bleeds: Vec<Bleed>,
    pub impales: Vec<Impale>,
    pub dances: Vec<RaptorDance>,
    pub veil_marks: Vec<VeilMark>,
    pub ripostes: Vec<Riposte>,
    pub parries: Vec<Parry>,
    pub rushes: Vec<Rush>,
}

impl KezState {
    /// Whether a Kez tick would leave this state as it is.
    pub fn is_idle(&self) -> bool {
        let Self {
            echoes,
            grapples: _,
            bleeds,
            impales,
            dances,
            veil_marks,
            ripostes: _,
            parries: _,
            rushes,
        } = self;
        echoes.is_empty()
            && bleeds.is_empty()
            && impales.is_empty()
            && dances.is_empty()
            && veil_marks.is_empty()
            && rushes.is_empty()
    }
}
