//! World-level deterministic state for Drow Ranger's Gust waves, Multishot channels/arrows,
//! and Aghanim's Shard Glacier hills. Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{Angle, Fixed, Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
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
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// Active channeled Multishot volley firing waves of Frost-Arrow-enhanced arrows in a cone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// One linear arrow fired by a Multishot wave; stops at the first enemy hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// Per-wave hit deduplication record so overlapping arrows in one Multishot wave cannot hit
/// the same enemy twice.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MultishotWaveHits {
    pub owner: Entity,
    pub wave_id: u32,
    pub victims: Vec<Entity>,
}

/// Temporary Glacier ice hill created by Aghanim's Shard (`drow_ranger_glacier`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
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

/// World-level Drow Ranger runtime state. Hashes zero bytes when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
pub struct DrowRangerState {
    pub gusts: Vec<DrowGustWave>,
    pub multishots: Vec<MultishotChannel>,
    pub arrows: Vec<MultishotArrow>,
    pub wave_hits: Vec<MultishotWaveHits>,
    pub glaciers: Vec<DrowGlacier>,
    pub wave_seq: u32,
}

impl DrowRangerState {
    pub fn is_idle(&self) -> bool {
        // This sequence counter only changes when a cast creates a new wave.
        let Self {
            gusts,
            multishots,
            arrows,
            wave_hits,
            glaciers,
            wave_seq: _,
        } = self;
        gusts.is_empty()
            && multishots.is_empty()
            && arrows.is_empty()
            && wave_hits.is_empty()
            && glaciers.is_empty()
    }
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
