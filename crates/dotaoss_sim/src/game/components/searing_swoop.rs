//! The Black Dragon's Searing Swoop: its loop of flight and the trail of fire it drops.

use dotaoss_proto::{AbilityId, Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Most Searing Swoops flying or burning at once (bounded DoS cap): a dragon swoops every
/// fifteen seconds and its trail burns nine at most.
pub const MAX_SEARING_SWOOPS: usize = 32;

/// Most fires one Searing Swoop drops (bounded DoS cap). Its loop, 800 by 400 units, is some
/// 1940 units round, nine fires at a 225-unit spacing; an area bonus widens it a little.
pub const MAX_SWOOP_FIRES: usize = 16;

/// One Searing Swoop: the dragon on its loop, then the trail it left, until the last fire is out.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SearingSwoop {
    /// Who flies it. The handle may outlive the body.
    pub caster: Entity,
    pub team: Team,
    /// The spell it is, and the level it was cast at.
    pub ability: AbilityId,
    pub level: u8,
    /// Where it rose, and comes back to.
    pub origin: Vec2,
    /// From the origin to the far end of the loop, along the aim.
    pub axis: Vec2,
    /// From the loop's middle line to its side: half its width.
    pub across: Vec2,
    /// Ticks the whole loop takes, and ticks flown of it.
    pub flight: u32,
    pub flown_ticks: u32,
    /// Whether the dragon is still on its loop.
    pub flying: bool,
    /// Where the loop had the dragon a tick ago, and how far along it it has flown.
    pub last: Vec2,
    pub flown: Fixed,
    /// How far round each fire reaches, any area bonus of the caster's taken as it rose.
    pub fire_radius: Fixed,
    /// The tick the trail burns on next.
    pub next_burn: u32,
    pub fires: Vec<SwoopFire>,
}

/// One fire of a Searing Swoop's trail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SwoopFire {
    pub at: Vec2,
    /// The tick it goes out on.
    pub until: u32,
    /// Creation-time zone identity for stable `GroundZoneView::id` (projection-only).
    #[state_hash(skip = "projection-only zone identity")]
    pub zone_id: u32,
}
