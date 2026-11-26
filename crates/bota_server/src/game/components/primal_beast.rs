//! World-level deterministic state for Primal Beast's Onslaught charges, Trample distance
//! trackers, Uproar Scepter projectile waves, Rock Throw boulders, and Pulverize grabs.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(OnslaughtState {
    caster,
    team,
    level,
    phase,
    dir,
    elapsed_ticks,
    max_windup_ticks,
    max_charge_ticks,
    speed_per_tick,
    distance_left,
    knockback_radius,
    knockback_dist,
    knockback_ticks,
    damage,
    damage_amp_bp,
    stun_ticks,
    hit
});

/// Active Trample distance accumulator for one unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrampleState {
    pub caster: Entity,
    pub level: u8,
    pub last_pos: Vec2,
    pub distance_accum: Fixed,
    pub remaining_ticks: u16,
}

state_hash!(TrampleState {
    caster,
    level,
    last_pos,
    distance_accum,
    remaining_ticks
});

/// Pending Uproar Scepter radial breaking-projectile wave schedule.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(UproarScepterWave {
    owner,
    team,
    stacks,
    waves_left,
    next_wave_in,
    delay_ticks,
    projectiles_per_stack,
    distance,
    width,
    speed,
    damage,
    damage_amp_bp,
    break_ticks
});

/// In-flight Rock Throw boulder or secondary fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(RockThrowFlight {
    owner,
    team,
    origin,
    target,
    ticks_left,
    radius,
    damage,
    damage_amp_bp,
    stun_ticks,
    is_primary,
    fragment_dist,
    fragment_radius,
    bounce_ticks
});

/// Active Pulverize channel slamming `victim` repeatedly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PulverizeChannel {
    pub caster: Entity,
    pub victim: Entity,
    pub level: u8,
    pub interval_ticks: u16,
    pub next_slam_in: u16,
    pub slam_count: u8,
}

state_hash!(PulverizeChannel {
    caster,
    victim,
    level,
    interval_ticks,
    next_slam_in,
    slam_count
});

/// World-level deterministic state for Primal Beast.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrimalBeastState {
    pub onslaughts: Vec<OnslaughtState>,
    pub tramples: Vec<TrampleState>,
    pub uproar_waves: Vec<UproarScepterWave>,
    pub rocks: Vec<RockThrowFlight>,
    pub pulverizes: Vec<PulverizeChannel>,
}

impl PrimalBeastState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.onslaughts.is_empty()
            && self.tramples.is_empty()
            && self.uproar_waves.is_empty()
            && self.rocks.is_empty()
            && self.pulverizes.is_empty()
    }
}

impl StateHash for PrimalBeastState {
    fn state_hash(&self, hasher: &mut Fnv) {
        if !self.is_empty() {
            hasher.u8(0xf5);
            self.onslaughts.state_hash(hasher);
            self.tramples.state_hash(hasher);
            self.uproar_waves.state_hash(hasher);
            self.rocks.state_hash(hasher);
            self.pulverizes.state_hash(hasher);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for OnslaughtPhase {
    fn low() -> Self {
        Self::Windup
    }

    fn high() -> Self {
        Self::Rush
    }
}

#[cfg(test)]
impl crate::engine::Specimen for PrimalBeastState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            onslaughts: vec![OnslaughtState {
                caster: Entity::low(),
                team: Team::Radiant,
                level: 3,
                phase: OnslaughtPhase::Rush,
                dir: Vec2::from_ints(1, 0),
                elapsed_ticks: 51,
                max_windup_ticks: 66,
                max_charge_ticks: 51,
                speed_per_tick: Fixed::from_int(40),
                distance_left: Fixed::from_int(1000),
                knockback_radius: 190,
                knockback_dist: 200,
                knockback_ticks: 6,
                damage: 360,
                damage_amp_bp: 10_000,
                stun_ticks: 48,
                hit: vec![Entity::high()],
            }],
            tramples: vec![TrampleState {
                caster: Entity::low(),
                level: 3,
                last_pos: Vec2::ZERO,
                distance_accum: Fixed::from_int(50),
                remaining_ticks: 165,
            }],
            uproar_waves: vec![UproarScepterWave {
                owner: Entity::low(),
                team: Team::Radiant,
                stacks: 5,
                waves_left: 3,
                next_wave_in: 1,
                delay_ticks: 37,
                projectiles_per_stack: 2,
                distance: 1400,
                width: 75,
                speed: 500,
                damage: 85,
                damage_amp_bp: 10_000,
                break_ticks: 75,
            }],
            rocks: vec![RockThrowFlight {
                owner: Entity::low(),
                team: Team::Radiant,
                origin: Vec2::ZERO,
                target: Vec2::from_ints(700, 0),
                ticks_left: 20,
                radius: 225,
                damage: 350,
                damage_amp_bp: 10_000,
                stun_ticks: 42,
                is_primary: true,
                fragment_dist: 525,
                fragment_radius: 185,
                bounce_ticks: 15,
            }],
            pulverizes: vec![PulverizeChannel {
                caster: Entity::low(),
                victim: Entity::high(),
                level: 2,
                interval_ticks: 22,
                next_slam_in: 10,
                slam_count: 1,
            }],
        }
    }
}
