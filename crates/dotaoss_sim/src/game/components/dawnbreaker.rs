//! World-level deterministic state for Dawnbreaker's Starbreaker combos, Celestial Hammer
//! flights, and Solar Guardian channels/flights. Contributes zero bytes to `World`'s state hash
//! when empty.

use dotaoss_proto::{Angle, Fixed, Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::{Entity, IdleState};

/// Maximum concurrent Starbreaker combos across a match (bounded DoS cap).
pub const MAX_STARBREAKERS: usize = 16;

/// Maximum concurrent Celestial Hammer flights across a match (bounded DoS cap).
pub const MAX_CELESTIAL_HAMMERS: usize = 16;

/// Maximum concurrent Solar Guardian flights across a match (bounded DoS cap).
pub const MAX_SOLAR_GUARDIANS: usize = 16;

/// Active Starbreaker 3-stage melee combo (2 swipes + 1 overhead smash).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StarbreakerCombo {
    pub caster: Entity,
    pub level: u8,
    pub facing: Angle,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub shard: bool,
    pub elapsed_ticks: u16,
    pub total_ticks: u16,
    pub hits_done: u8,
}

/// Lifecycle phase of an in-flight Celestial Hammer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub enum HammerPhase {
    Outbound,
    Paused,
    Returning,
    Converging,
}

impl StateHash for HammerPhase {
    fn state_hash(&self, hasher: &mut Fnv) {
        let tag: u8 = match self {
            Self::Outbound => 0,
            Self::Paused => 1,
            Self::Returning => 2,
            Self::Converging => 3,
        };
        tag.state_hash(hasher);
    }
}

/// Active Celestial Hammer projectile / pause / return / Converge pull.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CelestialHammerFlight {
    pub owner: Entity,
    /// The tick it left the hand on; it moves from the next one.
    pub thrown_at: u32,
    pub team: Team,
    pub level: u8,
    pub phase: HammerPhase,
    pub pos: Vec2,
    pub target: Vec2,
    pub midpoint: Vec2,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub pause_left: u16,
    pub burn_dps: i32,
    pub burn_interval: u16,
    pub burn_ticks: u32,
    pub flare_radius: i32,
    pub move_slow_pct: i16,
    pub targets_allies: bool,
    pub hit_out: Vec<Entity>,
    pub hit_back: Vec<Entity>,
    /// How far the hammer has flown, and Dawnbreaker been pulled, since each last left a flare.
    pub hammer_trail: Fixed,
    pub pull_trail: Fixed,
}

/// Active Solar Guardian channel / airtime flight.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SolarGuardianFlight {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub center: Vec2,
    pub radius: i32,
    pub pulse_damage: i32,
    pub pulse_heal: i32,
    pub land_damage: i32,
    pub land_stun_ticks: u32,
    pub pulse_interval: u16,
    pub next_pulse_in: u16,
    pub airborne: bool,
    pub airtime_left: u16,
    pub airtime_total: u16,
    pub scepter_aura_ticks: u32,
}

/// Ensures a single Starbreaker swing counts at most once toward Luminosity even when it strikes
/// multiple enemies on the same tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StarbreakerSwingLock {
    pub caster: Entity,
    pub tick: u32,
    pub counted: bool,
}

/// The daytime one Dawnbreaker's Solar Guardian forces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SolarDay {
    /// The Dawnbreaker whose Solar Guardian landed.
    pub owner: Entity,
    /// The tick the forced day lasts until.
    pub until: u32,
}

/// World-level deterministic state for Dawnbreaker.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0xf4)]
pub struct DawnbreakerState {
    pub starbreakers: Vec<StarbreakerCombo>,
    pub hammers: Vec<CelestialHammerFlight>,
    pub guardians: Vec<SolarGuardianFlight>,
    /// Forced daytimes, at most one a Dawnbreaker, each lifted only with its
    /// owner's own teardown.
    pub solar_days: Vec<SolarDay>,
    pub swing_locks: Vec<StarbreakerSwingLock>,
}

impl DawnbreakerState {
    /// Whether a Solar Guardian forces daytime at `tick`.
    #[must_use]
    pub fn forces_day(&self, tick: u32) -> bool {
        self.solar_days.iter().any(|day| day.until > tick)
    }
}
