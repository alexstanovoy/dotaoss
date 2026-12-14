//! World-level deterministic state for Primal Beast's Onslaught charges, Trample distance
//! trackers, Uproar Scepter projectile waves, Rock Throw boulders, and Pulverize grabs.
//! Contributes zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::Entity;

/// Maximum concurrent Onslaught charges across a match (bounded DoS cap).
pub const MAX_ONSLAUGHTS: usize = 16;

/// Maximum concurrent Trample trackers across a match (bounded DoS cap).
pub const MAX_TRAMPLES: usize = 16;

/// Maximum concurrent Uproar Scepter wave schedulers (bounded DoS cap).
pub const MAX_UPROAR_WAVES: usize = 16;

/// Maximum concurrent Rock Throw boulders/fragments in flight (bounded DoS cap).
pub const MAX_ROCK_THROWS: usize = 32;

/// Maximum concurrent Pulverize channels (bounded DoS cap).
pub const MAX_PULVERIZES: usize = 16;

/// Phase of Primal Beast's Onslaught ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub enum OnslaughtPhase {
    Windup,
    Rush,
}

impl StateHash for OnslaughtPhase {
    fn state_hash(&self, hasher: &mut Fnv) {
        let tag: u8 = match self {
            Self::Windup => 0,
            Self::Rush => 1,
        };
        tag.state_hash(hasher);
    }
}

/// Active Onslaught windup or linear rush.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OnslaughtState {
    pub caster: Entity,
    pub team: Team,
    pub level: u8,
    pub phase: OnslaughtPhase,
    pub dir: Vec2,
    pub elapsed_ticks: u16,
    pub max_windup_ticks: u16,
    pub max_charge_ticks: u16,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub knockback_radius: i32,
    pub knockback_dist: i32,
    pub knockback_ticks: u32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub hit: Vec<Entity>,
}

/// Active Trample distance accumulator for one unit.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TrampleState {
    pub caster: Entity,
    pub level: u8,
    pub last_pos: Vec2,
    pub distance_accum: Fixed,
    pub remaining_ticks: u16,
}

/// Pending Uproar Scepter radial breaking-projectile wave schedule.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct UproarScepterWave {
    pub owner: Entity,
    pub team: Team,
    pub stacks: u8,
    pub waves_left: u8,
    pub next_wave_in: u16,
    pub delay_ticks: u16,
    pub projectiles_per_stack: u8,
    pub distance: i32,
    pub width: i32,
    pub speed: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub break_ticks: u32,
}

/// In-flight Rock Throw boulder or secondary fragment.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RockThrowFlight {
    pub owner: Entity,
    pub team: Team,
    pub origin: Vec2,
    pub target: Vec2,
    pub ticks_left: u16,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub is_primary: bool,
    pub fragment_dist: i32,
    pub fragment_radius: i32,
    pub bounce_ticks: u16,
}

/// Active Pulverize channel slamming `victim` repeatedly.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PulverizeChannel {
    pub caster: Entity,
    pub victim: Entity,
    pub level: u8,
    pub interval_ticks: u16,
    pub next_slam_in: u16,
    pub slam_count: u8,
}

/// World-level deterministic state for Primal Beast.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xf5)]
pub struct PrimalBeastState {
    pub onslaughts: Vec<OnslaughtState>,
    pub tramples: Vec<TrampleState>,
    pub uproar_waves: Vec<UproarScepterWave>,
    pub rocks: Vec<RockThrowFlight>,
    pub pulverizes: Vec<PulverizeChannel>,
}

impl PrimalBeastState {
    pub fn is_empty(&self) -> bool {
        self.is_idle()
    }

    #[must_use]
    pub fn is_idle(&self) -> bool {
        let Self {
            onslaughts,
            tramples,
            uproar_waves,
            rocks,
            pulverizes,
        } = self;
        onslaughts.is_empty()
            && tramples.is_empty()
            && uproar_waves.is_empty()
            && rocks.is_empty()
            && pulverizes.is_empty()
    }
}
