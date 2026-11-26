//! World-level deterministic state for Tusk's Ice Shards projectiles, Snowball flights, and
//! Tag Team active auras. Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Bounded cap on concurrent Ice Shards projectiles in flight.
pub const MAX_ICE_SHARDS: usize = 16;

/// Bounded cap on concurrent Snowballs active.
pub const MAX_SNOWBALLS: usize = 10;

/// Bounded cap on passengers inside a single Snowball.
pub const MAX_SNOWBALL_PASSENGERS: usize = 8;

/// Bounded cap on active Tag Team auras.
pub const MAX_TAG_TEAMS: usize = 10;

/// In-flight Ice Shards projectile that forms a semicircular ice wall at `target_pos`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IceShardsFlight {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub wall_duration: u32,
    pub shard_count: u8,
    pub shard_distance: i32,
    pub shard_angle_step: i32,
    pub dps_damage: i32,
    pub dps_slow_pct: i16,
    pub hit: Vec<Entity>,
}

state_hash!(IceShardsFlight {
    owner,
    team,
    pos,
    target_pos,
    dir,
    speed_per_tick,
    width,
    damage,
    damage_amp_bp,
    wall_duration,
    shard_count,
    shard_distance,
    shard_angle_step,
    dps_damage,
    dps_slow_pct,
    hit
});

/// Active Snowball (windup or rolling) carrying Tusk and allied hero passengers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnowballFlight {
    pub owner: Entity,
    pub team: Team,
    pub target: Entity,
    pub last_target_pos: Vec2,
    pub pos: Vec2,
    pub windup_left: u16,
    pub roll_left: u16,
    pub launched: bool,
    pub base_speed: i32,
    pub speed_bonus: i32,
    pub base_damage: i32,
    pub damage_bonus: i32,
    pub damage_amp_bp: i32,
    pub base_stun_ticks: u32,
    pub stun_bonus_ticks: u32,
    pub radius: i32,
    pub grow_rate_per_sec: i32,
    pub grab_radius: i32,
    pub rolled_ticks: u16,
    pub passengers: Vec<Entity>,
    pub hit: Vec<Entity>,
}

state_hash!(SnowballFlight {
    owner,
    team,
    target,
    last_target_pos,
    pos,
    windup_left,
    roll_left,
    launched,
    base_speed,
    speed_bonus,
    base_damage,
    damage_bonus,
    damage_amp_bp,
    base_stun_ticks,
    stun_bonus_ticks,
    radius,
    grow_rate_per_sec,
    grab_radius,
    rolled_ticks,
    passengers,
    hit
});

/// Active Tag Team aura on a caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagTeamAura {
    pub owner: Entity,
    pub team: Team,
    pub remaining_ticks: u32,
    pub radius: i32,
    pub bonus_damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
}

state_hash!(TagTeamAura {
    owner,
    team,
    remaining_ticks,
    radius,
    bonus_damage,
    slow_pct,
    slow_ticks
});

/// Match-scoped Tusk runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TuskState {
    pub ice_shards: Vec<IceShardsFlight>,
    pub snowballs: Vec<SnowballFlight>,
    pub tag_teams: Vec<TagTeamAura>,
}

impl StateHash for TuskState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.ice_shards.is_empty() && self.snowballs.is_empty() && self.tag_teams.is_empty() {
            return;
        }
        fnv.u8(0xf2);
        self.ice_shards.state_hash(fnv);
        self.snowballs.state_hash(fnv);
        self.tag_teams.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for TuskState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            ice_shards: vec![IceShardsFlight {
                owner: Entity::low(),
                team: Team::Radiant,
                pos: Vec2::ZERO,
                target_pos: Vec2::from_ints(600, 0),
                dir: Vec2 {
                    x: Fixed::ONE,
                    y: Fixed::ZERO,
                },
                speed_per_tick: Fixed::from_int(40),
                width: 200,
                damage: 300,
                damage_amp_bp: 10_000,
                wall_duration: 210,
                shard_count: 7,
                shard_distance: 200,
                shard_angle_step: 40,
                dps_damage: 110,
                dps_slow_pct: 50,
                hit: vec![Entity::high()],
            }],
            snowballs: vec![SnowballFlight {
                owner: Entity::low(),
                team: Team::Radiant,
                target: Entity::high(),
                last_target_pos: Vec2::from_ints(400, 0),
                pos: Vec2::ZERO,
                windup_left: 90,
                roll_left: 90,
                launched: false,
                base_speed: 650,
                speed_bonus: 50,
                base_damage: 260,
                damage_bonus: 115,
                damage_amp_bp: 10_000,
                base_stun_ticks: 36,
                stun_bonus_ticks: 6,
                radius: 200,
                grow_rate_per_sec: 40,
                grab_radius: 325,
                rolled_ticks: 0,
                passengers: vec![Entity::low()],
                hit: vec![Entity::high()],
            }],
            tag_teams: vec![TagTeamAura {
                owner: Entity::low(),
                team: Team::Radiant,
                remaining_ticks: 180,
                radius: 350,
                bonus_damage: 100,
                slow_pct: 75,
                slow_ticks: 15,
            }],
        }
    }
}
