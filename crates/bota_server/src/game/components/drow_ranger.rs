//! World-level deterministic state for Drow Ranger's Gust waves, Multishot channels/arrows,
//! and Aghanim's Shard Glacier hills. Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Angle, Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Gust linear waves (bounded DoS cap).
pub const MAX_DROW_GUSTS: usize = 16;

/// Maximum concurrent Multishot channels (bounded DoS cap).
pub const MAX_MULTISHOT_CHANNELS: usize = 16;

/// Maximum concurrent Multishot arrows in flight (bounded DoS cap).
pub const MAX_MULTISHOT_ARROWS: usize = 128;

/// Maximum concurrent Glacier ice hills (bounded DoS cap).
pub const MAX_DROW_GLACIERS: usize = 16;

/// Maximum active Glacier hills per owner.
pub const MAX_DROW_GLACIERS_PER_OWNER: usize = 2;

/// In-flight Gust (`drow_ranger_wave_of_silence`) linear wave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrowGustWave {
    pub owner: Entity,
    pub team: Team,
    pub origin: Vec2,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub silence_ticks: u32,
    pub kb_dist_max: i32,
    pub kb_ticks_min: u32,
    pub kb_ticks_max: u32,
    pub wave_length: i32,
    pub reveals_invis: bool,
    pub hit: Vec<Entity>,
}

state_hash!(DrowGustWave {
    owner,
    team,
    origin,
    pos,
    dir,
    distance_left,
    speed_per_tick,
    width,
    silence_ticks,
    kb_dist_max,
    kb_ticks_min,
    kb_ticks_max,
    wave_length,
    reveals_invis,
    hit
});

/// Active channeled Multishot volley firing waves of Frost-Arrow-enhanced arrows in a cone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MultishotChannel {
    pub caster: Entity,
    pub team: Team,
    pub aim_facing: Angle,
    pub level: u8,
    pub waves_left: u8,
    pub wave_interval: u16,
    pub next_wave_in: u16,
    pub arrows_per_wave: u8,
    pub arrow_angle_deg: u16,
    pub arrow_speed: i32,
    pub arrow_width: i32,
    pub arrow_range: i32,
    pub arrow_damage_pct: i32,
    pub frost_level: u8,
    pub scepter: bool,
    pub next_wave_seq: u32,
}

state_hash!(MultishotChannel {
    caster,
    team,
    aim_facing,
    level,
    waves_left,
    wave_interval,
    next_wave_in,
    arrows_per_wave,
    arrow_angle_deg,
    arrow_speed,
    arrow_width,
    arrow_range,
    arrow_damage_pct,
    frost_level,
    scepter,
    next_wave_seq
});

/// One linear arrow fired by a Multishot wave; stops at the first enemy hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MultishotArrow {
    pub owner: Entity,
    pub team: Team,
    pub wave_id: u32,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub damage_amp_bp: i32,
    pub frost_level: u8,
    pub scepter: bool,
}

state_hash!(MultishotArrow {
    owner,
    team,
    wave_id,
    pos,
    dir,
    distance_left,
    speed_per_tick,
    width,
    damage,
    damage_amp_bp,
    frost_level,
    scepter
});

/// Per-wave hit deduplication record so overlapping arrows in one Multishot wave cannot hit
/// the same enemy twice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultishotWaveHits {
    pub owner: Entity,
    pub wave_id: u32,
    pub victims: Vec<Entity>,
}

state_hash!(MultishotWaveHits {
    owner,
    wave_id,
    victims
});

/// Temporary Glacier ice hill created by Aghanim's Shard (`drow_ranger_glacier`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrowGlacier {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub wall_center: Vec2,
    pub wall_radius: Fixed,
    pub ramp_radius: Fixed,
    pub attack_range_bonus: i16,
    pub damage_bonus: i16,
    pub remaining_ticks: u32,
}

state_hash!(DrowGlacier {
    owner,
    team,
    center,
    wall_center,
    wall_radius,
    ramp_radius,
    attack_range_bonus,
    damage_bonus,
    remaining_ticks
});

/// World-level Drow Ranger runtime state. Hashes zero bytes when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DrowRangerState {
    pub gusts: Vec<DrowGustWave>,
    pub multishots: Vec<MultishotChannel>,
    pub arrows: Vec<MultishotArrow>,
    pub wave_hits: Vec<MultishotWaveHits>,
    pub glaciers: Vec<DrowGlacier>,
    pub wave_seq: u32,
}

impl StateHash for DrowRangerState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.gusts.is_empty()
            || !self.multishots.is_empty()
            || !self.arrows.is_empty()
            || !self.wave_hits.is_empty()
            || !self.glaciers.is_empty()
        {
            fnv.u8(0xD0);
            self.gusts.state_hash(fnv);
            self.multishots.state_hash(fnv);
            self.arrows.state_hash(fnv);
            self.wave_hits.state_hash(fnv);
            self.glaciers.state_hash(fnv);
            self.wave_seq.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for DrowRangerState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            gusts: Vec::new(),
            multishots: Vec::new(),
            arrows: Vec::new(),
            wave_hits: Vec::new(),
            glaciers: vec![DrowGlacier {
                owner: Entity::low(),
                team: Team::Radiant,
                center: Vec2::ZERO,
                wall_center: Vec2 {
                    x: Fixed::from_int(-155),
                    y: Fixed::ZERO,
                },
                wall_radius: Fixed::from_int(90),
                ramp_radius: Fixed::from_int(150),
                attack_range_bonus: 200,
                damage_bonus: 25,
                remaining_ticks: 240,
            }],
            wave_seq: 1,
        }
    }
}
