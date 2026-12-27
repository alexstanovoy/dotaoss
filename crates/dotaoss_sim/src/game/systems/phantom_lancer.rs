//! Phantom Lancer (`npc_dota_hero_phantom_lancer`), Dota 7.42a:
//! - Q — Spirit Lance (`phantom_lancer_spirit_lance`)
//! - W — Doppelganger (`phantom_lancer_doppelwalk`)
//! - E — Phantom Rush (`phantom_lancer_phantom_edge`)
//! - R — Juxtapose (`phantom_lancer_juxtapose`, Shard invisibility active)
//! - Innate — Illusory Armaments (`phantom_lancer_illusory_armaments`)

use dotaoss_core::rules as r;
use dotaoss_proto::{Fixed, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::IdleState;

/// Maximum duration of Phantom Rush speed/evasion boost (5.0s = 150 ticks, per 7.42 replays).
pub const PHANTOM_RUSH_BOOST_TICKS: u32 = 5 * r::TICKS_PER_SECOND;
/// Maximum fake Spirit Lances fired by illusions with the L20R talent.
pub const MAX_ILLUSION_LANCES: usize = 10;
/// Maximum concurrent Doppelganger banish entries across all casters.
pub const MAX_DOPPEL_BANISHES: usize = 32;
/// Maximum concurrent Phantom Rush trackers.
pub const MAX_RUSH_TRACKERS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
pub struct DoppelBanish {
    pub caster: Entity,
    pub center: Vec2,
    pub target_aoe: Fixed,
    pub remaining_ticks: u32,
    pub level: usize,
    pub gathered: Vec<Entity>,
}

impl StateHash for DoppelBanish {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        self.center.state_hash(fnv);
        self.target_aoe.state_hash(fnv);
        self.remaining_ticks.state_hash(fnv);
        (self.level as u32).state_hash(fnv);
        self.gathered.state_hash(fnv);
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
pub struct PhantomRushTracker {
    pub unit: Entity,
    pub owner: Entity,
    pub target: Entity,
    pub last_pos: Vec2,
    pub travel_accum_raw: i64,
    pub passed: Vec<Entity>,
    pub level: usize,
}

impl StateHash for PhantomRushTracker {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.unit.state_hash(fnv);
        self.owner.state_hash(fnv);
        self.target.state_hash(fnv);
        self.last_pos.state_hash(fnv);
        (self.travel_accum_raw as u64).state_hash(fnv);
        self.passed.state_hash(fnv);
        (self.level as u32).state_hash(fnv);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x43)]
pub struct PhantomLancerState {
    pub doppel_banishes: Vec<DoppelBanish>,
    pub rush_trackers: Vec<PhantomRushTracker>,
    pub rush_disabled: Vec<Entity>,
}
