//! Weaver (`npc_dota_hero_weaver`): The Swarm, Shukuchi, Geminate Attack,
//! Time Lapse (+ Scepter Ally Time Lapse), and Threads of Fate innate.

use std::collections::VecDeque;

use dotaoss_core::rules;
use dotaoss_proto::{Fixed, Period, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::IdleState;

/// Bounded 5-second Time Lapse history length (`5s * 30 ticks/s = 150` ticks).
pub const TIME_LAPSE_HISTORY_TICKS: usize = 5 * rules::TICKS_PER_SECOND as usize;
/// Bounded DoS cap on active Swarm beetles across a match.
pub const MAX_SWARM_BEETLES: usize = 48;
/// Bounded DoS cap on active Shukuchi casts across a match.
pub const MAX_SHUKUCHI_CASTS: usize = 16;
pub const MAX_SHUKUCHI_HITS: usize = 128;
/// Bounded DoS cap on queued Geminate Attack delayed strikes.
pub const MAX_GEMINATE_QUEUE: usize = 64;
/// Bounded DoS cap on active Threads of Fate links.
pub const MAX_WEAVER_THREADS: usize = 32;

/// One tick of a hero's position, HP, and mana for Time Lapse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimeLapseSample {
    pub pos: Vec2,
    pub hp: Fixed,
    pub mana: Fixed,
}

/// Per-hero 5-second bounded ring buffer for Time Lapse.
#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
pub struct HeroTimeHistory {
    pub hero: Entity,
    pub samples: VecDeque<TimeLapseSample>,
}

impl StateHash for HeroTimeHistory {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.hero.state_hash(fnv);
        (self.samples.len() as u32).state_hash(fnv);
        for s in &self.samples {
            s.state_hash(fnv);
        }
    }
}

/// Active Swarm beetle (either flying toward a point or latched onto an enemy).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SwarmBeetle {
    pub caster: Entity,
    pub body: Option<Entity>,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub host: Option<Entity>,
    pub summon: Option<Entity>,
    pub ticks_left: u16,
    pub latched_at: u32,
    pub attack_period: Period,
    pub bites: u16,
    pub damage: i32,
    pub armor_tenths: i16,
    pub destroy_attacks: u16,
    pub duration_ticks: u16,
}

/// Active Shukuchi cast tracking fade delay and per-cast hit deduplication.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShukuchiCast {
    pub caster: Entity,
    pub level: u8,
    pub fade_left: u8,
    pub hit: Vec<Entity>,
}

/// Queued delayed Geminate Attack strike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GeminateStrike {
    pub caster: Entity,
    pub target: Entity,
    pub fire_tick: u32,
    pub bonus_damage: i32,
    pub bonus_potency_bp: u16,
}

/// Active Threads of Fate innate silk link between a caster and an enemy hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FateThread {
    pub caster: Entity,
    pub target: Entity,
    /// Remaining setup ticks (`> 0` while establishing, `0` once established).
    pub setup_left: u16,
    /// Ticks to the end of a death linger.
    pub ticks_left: u16,
    /// Percent of base attack damage it gives its caster, as it was when it established.
    pub damage_pct: i32,
    /// True after target died while thread was established (lingers for `death_linger_duration`).
    pub lingering: bool,
}

/// Match-scoped Weaver runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x6b)]
pub struct WeaverState {
    pub history: Vec<HeroTimeHistory>,
    pub beetles: Vec<SwarmBeetle>,
    pub shukuchi: Vec<ShukuchiCast>,
    pub geminate_queue: Vec<GeminateStrike>,
    pub threads: Vec<FateThread>,
}

impl crate::game::World {
    pub fn on_item_used_weaver(&mut self, entity: Entity) {
        self.on_ability_cast_weaver(entity, dotaoss_proto::AbilityId::EMPTY);
    }
}
