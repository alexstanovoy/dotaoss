//! Nature's Prophet (`npc_dota_hero_furion`):
//! - Q — Sprout (`furion_sprout`)
//! - W — Teleportation (`furion_teleportation`)
//! - E — Nature's Call (`furion_force_of_nature`)
//! - D (Shard passive) — Curse of the Oldgrowth (`furion_curse_of_the_forest`)
//! - Innate — Spirit of the Forest (`furion_spirit_of_the_forest`)
//! - R — Wrath of Nature (`furion_wrath_of_nature`)

use dotaoss_proto::{Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};

/// Radius of Sprout's 8-tree ring in world units.
pub const SPROUT_RING_RADIUS: i32 = 150;
/// Bounded cap on concurrent Wrath of Nature bounce chains across a match.
pub const MAX_WRATH_CHAINS: usize = 16;

/// 8-point unit circle offsets scaled to `SPROUT_RING_RADIUS = 150` (`150 * cos/sin(k * 45 deg)`).
pub const SPROUT_RING_OFFSETS: [(i32, i32); 8] = [
    (SPROUT_RING_RADIUS, 0),
    (106, 106),
    (0, SPROUT_RING_RADIUS),
    (-106, 106),
    (-SPROUT_RING_RADIUS, 0),
    (-106, -106),
    (0, -SPROUT_RING_RADIUS),
    (106, -106),
];

/// Active global Wrath of Nature bounce chain.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WrathOfNatureChain {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub current_damage: i32,
    pub pct_add: i32,
    pub bounces_done: u8,
    pub max_targets: u8,
    pub jump_delay: u16,
    pub next_bounce_tick: u32,
    pub scepter_min_ticks: u32,
    pub scepter_max_ticks: u32,
    pub hit: Vec<Entity>,
}

/// Match-scoped Nature's Prophet runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x72)]
pub struct FurionState {
    pub wrath_chains: Vec<WrathOfNatureChain>,
}

pub struct TreantSpawnSpec {
    pub dur: u32,
    pub hp_delta: i32,
    pub dmg_delta: i32,
    pub armor_delta: i32,
    pub ms_delta: i32,
}

impl World {
    /// What an attack deals more to this very target, before a critical strike.
    pub fn bonus_attack_damage_against(&self, attacker: Entity, target: Entity) -> i32 {
        self.treant_bonus_hero_damage(attacker, target)
            + self.tag_team_bonus_damage(attacker, target)
    }
}
