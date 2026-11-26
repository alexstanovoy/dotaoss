//! World-level deterministic state for Earth Spirit's Stone Remnants, kicked stones/units,
//! Rolling Boulder rolls, Geomagnetic Grip pulls, and Enchant Remnant petrifications.
//! Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Fixed, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoneRemnant {
    pub id: u32,
    pub owner: Entity,
    pub pos: Vec2,
    pub remaining_ticks: u32,
    pub magnetized: bool,
    pub explosion_left: u32,
}

state_hash!(StoneRemnant {
    id,
    owner,
    pos,
    remaining_ticks,
    magnetized,
    explosion_left
});

/// A kicked Stone Remnant or kicked unit traveling along a Boulder Smash trajectory.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(KickedStone {
    owner,
    stone_id,
    unit,
    pos,
    dir_x,
    dir_y,
    distance_left,
    speed_per_tick,
    radius,
    damage,
    damage_amp_bp,
    slow_pct,
    slow_ticks,
    remnant,
    hit
});

/// An active Rolling Boulder windup or invulnerable roll.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(RollingBoulderState {
    caster,
    dir_x,
    dir_y,
    delay_left,
    distance_left,
    speed_per_tick,
    rock_speed_per_tick,
    rock_dist_mult,
    radius,
    damage,
    damage_amp_bp,
    stun_ticks,
    rock_bonus_stun_ticks,
    boosted,
    hit
});

/// An active Geomagnetic Grip pull of a Stone Remnant or allied/petrified unit.
#[derive(Clone, Debug, PartialEq, Eq)]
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

state_hash!(GeomagneticPull {
    owner,
    stone_id,
    unit,
    pos,
    target_pos,
    distance_left,
    speed_per_tick,
    radius,
    damage,
    damage_amp_bp,
    silence_ticks,
    remnant,
    hit
});

/// An active Enchant Remnant petrification that shatters for AoE Magical damage on expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PetrifyState {
    pub caster: Entity,
    pub target: Entity,
    pub engaged: bool,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub aoe: i32,
}

state_hash!(PetrifyState {
    caster,
    target,
    engaged,
    damage,
    damage_amp_bp,
    aoe
});

/// Damage cadence for a single source and victim or self aura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MagnetizeClock {
    pub source: Entity,
    pub unit: Entity,
    pub level: u8,
    pub dps: i32,
    pub next_beat: u32,
    pub aura: bool,
}

state_hash!(MagnetizeClock {
    source,
    unit,
    level,
    dps,
    next_beat,
    aura
});

/// Match-scoped Earth Spirit runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EarthSpiritState {
    pub next_stone_id: u32,
    pub stones: Vec<StoneRemnant>,
    pub kicks: Vec<KickedStone>,
    pub rolls: Vec<RollingBoulderState>,
    pub pulls: Vec<GeomagneticPull>,
    pub petrifies: Vec<PetrifyState>,
    pub magnetize: Vec<MagnetizeClock>,
}

impl StateHash for EarthSpiritState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if self.next_stone_id == 0
            && self.stones.is_empty()
            && self.kicks.is_empty()
            && self.rolls.is_empty()
            && self.pulls.is_empty()
            && self.petrifies.is_empty()
            && self.magnetize.is_empty()
        {
            return;
        }
        fnv.u8(0x6F);
        self.next_stone_id.state_hash(fnv);
        self.stones.state_hash(fnv);
        self.kicks.state_hash(fnv);
        self.rolls.state_hash(fnv);
        self.pulls.state_hash(fnv);
        self.petrifies.state_hash(fnv);
        self.magnetize.state_hash(fnv);
    }
}

#[cfg(test)]
impl crate::engine::Specimen for EarthSpiritState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            next_stone_id: 1,
            stones: vec![StoneRemnant {
                id: 1,
                owner: Entity::low(),
                pos: Vec2::ZERO,
                remaining_ticks: 1800,
                magnetized: false,
                explosion_left: 0,
            }],
            kicks: vec![KickedStone {
                owner: Entity::low(),
                stone_id: Some(1),
                unit: None,
                pos: Vec2::ZERO,
                dir_x: 1000,
                dir_y: 0,
                distance_left: Fixed::from_int(2000),
                speed_per_tick: Fixed::from_int(30),
                radius: 180,
                damage: 110,
                damage_amp_bp: 10_000,
                slow_pct: 40,
                slow_ticks: 60,
                remnant: true,
                hit: vec![Entity::high()],
            }],
            rolls: vec![sample_roll()],
            pulls: vec![GeomagneticPull {
                owner: Entity::low(),
                stone_id: Some(1),
                unit: None,
                pos: Vec2::ZERO,
                target_pos: Vec2::ZERO,
                distance_left: Fixed::from_int(1000),
                speed_per_tick: Fixed::from_int(30),
                radius: 180,
                damage: 75,
                damage_amp_bp: 10_000,
                silence_ticks: 75,
                remnant: true,
                hit: vec![Entity::high()],
            }],
            petrifies: vec![PetrifyState {
                caster: Entity::low(),
                target: Entity::high(),
                engaged: true,
                damage: 450,
                damage_amp_bp: 10_000,
                aoe: 450,
            }],
            magnetize: vec![MagnetizeClock {
                source: Entity::low(),
                unit: Entity::high(),
                level: 1,
                dps: 80,
                next_beat: 30,
                aura: false,
            }],
        }
    }
}

#[cfg(test)]
fn sample_roll() -> RollingBoulderState {
    use crate::engine::Specimen;
    RollingBoulderState {
        caster: Entity::low(),
        dir_x: 1000,
        dir_y: 0,
        delay_left: 18,
        distance_left: Fixed::from_int(800),
        speed_per_tick: Fixed::from_int(33),
        rock_speed_per_tick: Fixed::from_int(53),
        rock_dist_mult: 2,
        radius: 160,
        damage: 80,
        damage_amp_bp: 10_000,
        stun_ticks: 15,
        rock_bonus_stun_ticks: 15,
        boosted: false,
        hit: vec![Entity::high()],
    }
}
