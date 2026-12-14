//! World-level deterministic state for Snapfire's Firesnap Cookie hops, Lil' Shredder attack
//! counters, Gobble Up / Spit Out passengers, and Mortimer Kisses barrage globs. Contributes
//! zero bytes to `World`'s state hash when empty.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Bounded cap on concurrent Firesnap Cookie hops.
pub const MAX_COOKIE_HOPS: usize = 16;

/// Bounded cap on concurrent Lil' Shredder buff trackers.
pub const MAX_SHREDDERS: usize = 10;

/// Bounded cap on concurrent Gobble Up bellies.
pub const MAX_GOBBLES: usize = 10;

/// Bounded cap on concurrent Mortimer Kisses / Spit Out globs in flight.
pub const MAX_MAGMA_GLOBS: usize = 64;

/// Bounded cap on concurrent Mortimer Kisses channels.
pub const MAX_KISSES_CHANNELS: usize = 10;

/// Active Firesnap Cookie hop for an allied hero or creep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CookieHop {
    pub caster: Entity,
    pub jumper: Entity,
    pub team: Team,
    pub start_pos: Vec2,
    pub end_pos: Vec2,
    pub total_ticks: u16,
    pub elapsed_ticks: u16,
    pub impact_radius: i32,
    pub impact_damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub shard_glob: bool,
}

/// Active Lil' Shredder rapid-fire attack counter on a unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct LilShredderState {
    pub owner: Entity,
    pub attacks_left: u8,
    pub base_damage: i32,
    pub damage_pct: i32,
    pub armor_tenths: i16,
    pub armor_ticks: u32,
    pub extra_targets: u8,
}

/// Active Gobble Up belly holding a swallowed allied hero or creep.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GobbleBelly {
    pub owner: Entity,
    pub passenger: Entity,
    pub remaining_ticks: u32,
}

/// In-flight magma glob from Mortimer Kisses or Spit Out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MagmaGlob {
    pub owner: Entity,
    pub team: Team,
    pub target_pos: Vec2,
    pub ticks_left: u16,
    pub impact_radius: i32,
    pub impact_damage: i32,
    pub damage_amp_bp: i32,
    pub stun_ticks: u32,
    pub burn_dps: i32,
    pub burn_interval: u16,
    pub burn_ground_ticks: u32,
    pub burn_linger_ticks: u32,
    pub move_slow_pct: i16,
    pub passenger: Option<Entity>,
    pub from_spit: bool,
}

/// Active Mortimer Kisses channeled barrage state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MortimerChannel {
    pub caster: Entity,
    pub team: Team,
    pub target_pos: Vec2,
    pub level: u8,
    pub globs_left: u8,
    pub interval_ticks: u16,
    pub next_glob_in: u16,
    pub min_range: Fixed,
    pub max_range: Fixed,
    pub damage_amp_bp: i32,
}

/// Match-scoped Snapfire runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0xf3)]
pub struct SnapfireState {
    pub hops: Vec<CookieHop>,
    pub shredders: Vec<LilShredderState>,
    pub gobbles: Vec<GobbleBelly>,
    pub globs: Vec<MagmaGlob>,
    pub channels: Vec<MortimerChannel>,
}

impl SnapfireState {
    pub fn is_idle(&self) -> bool {
        let Self {
            hops,
            shredders,
            gobbles,
            globs,
            channels,
        } = self;
        hops.is_empty()
            && shredders.is_empty()
            && gobbles.is_empty()
            && globs.is_empty()
            && channels.is_empty()
    }
}
