//! Storm Spirit (`npc_dota_hero_storm_spirit`) abilities: Static Remnant, Electric Vortex,
//! Overload (plus Aghanim's Shard Electric Rave), Ball Lightning, and Galvanized (innate).

use dotaoss_proto::{Fixed, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::storm_spirit::data::STORM_SPIRIT_BALL_LIGHTNING_V;

pub const MAX_STATIC_REMNANTS_PER_OWNER: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StaticRemnant {
    pub owner: Entity,
    pub pos: Vec2,
    pub destination: Vec2,
    pub speed_per_tick: Fixed,
    pub arm_ticks_left: u16,
    pub ticks_left: u16,
    pub trigger_radius: i32,
    pub damage_radius: i32,
    pub damage: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BallLightningZip {
    pub caster: Entity,
    pub target: Vec2,
    pub level: u8,
    pub speed_per_tick: i32,
    pub aoe: i32,
    pub distance_traveled: i32,
    pub next_remnant_dist: i32,
    pub auto_remnant_interval: i32,
    pub mana_per_100_base: i32,
    pub mana_per_100_pct_milli: i32,
    pub damage_per_100: i32,
    pub mana_dist_accum: i32,
    pub hit_targets: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ElectricVortexPull {
    pub caster: Entity,
    pub target: Entity,
    pub anchor: Vec2,
    pub step_per_tick: i32,
    pub remaining_dist: i32,
    pub moved: bool,
    pub tether_range: i32,
}

/// An Overload attack on its way from one victim to the next.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct OverloadBounce {
    pub attacker: Entity,
    pub body: Entity,
    pub target: Entity,
    pub at: Vec2,
    pub speed_per_tick: Fixed,
    /// The attack damage it deals where it lands, before armor.
    pub damage: Fixed,
    pub level: u8,
    /// The bounces that follow this one.
    pub bounces_left: u8,
    /// Whom the attack has struck, the last of them last.
    pub struck: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GalvanizedRecord {
    pub unit: Entity,
    pub permanent: u16,
    pub temp: u16,
}

/// Active Storm Spirit runtime state. Empty by default (contributes zero bytes to `StateHash`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
pub struct StormSpiritState {
    #[state_hash(ext = 0x96)]
    pub remnants: Vec<StaticRemnant>,
    #[state_hash(ext = 0x97)]
    pub zips: Vec<BallLightningZip>,
    #[state_hash(ext = 0x98)]
    pub pulls: Vec<ElectricVortexPull>,
    #[state_hash(ext = 0x99)]
    pub galvanized: Vec<GalvanizedRecord>,
    #[state_hash(ext = 0x9a)]
    pub overload_bounces: Vec<OverloadBounce>,
}

impl World {
    pub fn is_ball_lightning_active(&self, unit: Entity) -> bool {
        self.storm_spirit.zips.iter().any(|z| z.caster == unit)
    }
    /// Initial mana cost of Ball Lightning: `ball_lightning_initial_mana_base +
    /// ball_lightning_initial_mana_percentage% * max_mana`.
    pub fn ball_lightning_initial_mana(&self, caster: Entity, level: usize) -> i32 {
        let data = &STORM_SPIRIT_BALL_LIGHTNING_V;
        let base = self.lv_int(caster, &data.ball_lightning_initial_mana_base, level);
        let pct_milli = self
            .lv(caster, &data.ball_lightning_initial_mana_percentage, level)
            .0;
        let max_mana = self.stats.get(caster).map_or(0, |s| s.max_mana.to_int());
        let pct_cost = (i64::from(max_mana) * i64::from(pct_milli) / 100_000) as i32;
        base + pct_cost
    }
}
