//! World-level deterministic state for Dawnbreaker's Starbreaker combos, Celestial Hammer
//! flights, and Solar Guardian channels/flights. Contributes zero bytes to `World`'s state hash
//! when empty.

use bota_proto::{Angle, Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Starbreaker combos across a match (bounded DoS cap).
pub const MAX_STARBREAKERS: usize = 16;

/// Maximum concurrent Celestial Hammer flights across a match (bounded DoS cap).
pub const MAX_CELESTIAL_HAMMERS: usize = 16;

/// Maximum concurrent Solar Guardian flights across a match (bounded DoS cap).
pub const MAX_SOLAR_GUARDIANS: usize = 16;

/// Active Starbreaker 3-stage melee combo (2 swipes + 1 overhead smash).
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(StarbreakerCombo {
    caster,
    level,
    facing,
    dir,
    speed_per_tick,
    shard,
    elapsed_ticks,
    total_ticks,
    hits_done
});

/// Lifecycle phase of an in-flight Celestial Hammer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CelestialHammerFlight {
    pub owner: Entity,
    pub team: Team,
    pub level: u8,
    pub phase: HammerPhase,
    pub pos: Vec2,
    pub target: Vec2,
    pub midpoint: Vec2,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub pause_left: u16,
    pub burn_dps: i32,
    pub burn_interval: u16,
    pub burn_ticks: u32,
    pub flare_radius: i32,
    pub move_slow_pct: i16,
    pub targets_allies: bool,
    pub hit_out: Vec<Entity>,
    pub hit_back: Vec<Entity>,
    pub trail_accum: Fixed,
}

state_hash!(CelestialHammerFlight {
    owner,
    team,
    level,
    phase,
    pos,
    target,
    midpoint,
    speed_per_tick,
    radius,
    damage,
    damage_amp_bp,
    pause_left,
    burn_dps,
    burn_interval,
    burn_ticks,
    flare_radius,
    move_slow_pct,
    targets_allies,
    hit_out,
    hit_back,
    trail_accum
});

/// Active Solar Guardian channel / airtime flight.
#[derive(Clone, Debug, PartialEq, Eq)]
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
    pub damage_amp_bp: i32,
    pub pulse_interval: u16,
    pub next_pulse_in: u16,
    pub airborne: bool,
    pub airtime_left: u16,
    pub scepter: bool,
    pub scepter_move_speed: Fixed,
    pub scepter_aura_ticks: u32,
}

state_hash!(SolarGuardianFlight {
    owner,
    team,
    level,
    center,
    radius,
    pulse_damage,
    pulse_heal,
    land_damage,
    land_stun_ticks,
    damage_amp_bp,
    pulse_interval,
    next_pulse_in,
    airborne,
    airtime_left,
    scepter,
    scepter_move_speed,
    scepter_aura_ticks
});

/// World-level deterministic state for Dawnbreaker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DawnbreakerState {
    pub starbreakers: Vec<StarbreakerCombo>,
    pub hammers: Vec<CelestialHammerFlight>,
    pub guardians: Vec<SolarGuardianFlight>,
    /// Tick until which Solar Guardian forces daytime (`0` when inactive).
    pub solar_day_until: u32,
}

impl DawnbreakerState {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.starbreakers.is_empty()
            && self.hammers.is_empty()
            && self.guardians.is_empty()
            && self.solar_day_until == 0
    }
}

impl StateHash for DawnbreakerState {
    fn state_hash(&self, hasher: &mut Fnv) {
        if !self.is_empty() {
            hasher.u8(0xf4);
            self.starbreakers.state_hash(hasher);
            self.hammers.state_hash(hasher);
            self.guardians.state_hash(hasher);
            self.solar_day_until.state_hash(hasher);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for HammerPhase {
    fn low() -> Self {
        Self::Outbound
    }

    fn high() -> Self {
        Self::Converging
    }
}

#[cfg(test)]
impl crate::engine::Specimen for DawnbreakerState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            starbreakers: vec![StarbreakerCombo {
                caster: Entity::low(),
                level: 3,
                facing: Angle::default(),
                dir: Vec2::from_ints(1, 0),
                speed_per_tick: Fixed::from_int(7),
                shard: true,
                elapsed_ticks: 10,
                total_ticks: 33,
                hits_done: 1,
            }],
            hammers: vec![CelestialHammerFlight {
                owner: Entity::low(),
                team: Team::Radiant,
                level: 3,
                phase: HammerPhase::Converging,
                pos: Vec2::ZERO,
                target: Vec2::from_ints(500, 0),
                midpoint: Vec2::from_ints(250, 0),
                speed_per_tick: Fixed::from_int(53),
                radius: 200,
                damage: 140,
                damage_amp_bp: 10_000,
                pause_left: 60,
                burn_dps: 50,
                burn_interval: 15,
                burn_ticks: 120,
                flare_radius: 200,
                move_slow_pct: 36,
                targets_allies: true,
                hit_out: vec![Entity::high()],
                hit_back: Vec::new(),
                trail_accum: Fixed::ZERO,
            }],
            guardians: vec![SolarGuardianFlight {
                owner: Entity::low(),
                team: Team::Radiant,
                level: 2,
                center: Vec2::ZERO,
                radius: 500,
                pulse_damage: 70,
                pulse_heal: 95,
                land_damage: 190,
                land_stun_ticks: 48,
                damage_amp_bp: 10_000,
                pulse_interval: 15,
                next_pulse_in: 1,
                airborne: true,
                airtime_left: 24,
                scepter: true,
                scepter_move_speed: Fixed::from_int(6),
                scepter_aura_ticks: 60,
            }],
            solar_day_until: 180,
        }
    }
}
