//! World-level deterministic state for Chen's delayed Holy Persuasion recalls, his Anointed
//! Zealot, and Scepter Hand of God channels. Contributes zero bytes to `World`'s state hash
//! when empty.

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// Hard match-wide cap on recalls, Anointed Zealots and channels held at once.
pub const MAX_CHEN_PENDING: usize = 64;

/// Chen's converts waiting to be brought to him.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ChenRecall {
    pub caster: Entity,
    pub at_tick: u32,
    pub converts: Vec<Entity>,
}

/// What an Anointed Zealot is raised again as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = Neutral, high = Starter)]
pub enum ZealotTemplate {
    /// A neutral creep, by its `NeutralId`.
    #[state_hash(tag = 0)]
    Neutral(u16),
    /// A lane creep, by its place among the lane creeps a Zealot can be, with the wave
    /// upgrades it carried.
    #[state_hash(tag = 1)]
    Lane { def: u8, upgrades: u32 },
    /// Chen's starting Anointed Zealot (`npc_dota_chen_zealot`).
    #[state_hash(tag = 2)]
    Starter,
}

/// Chen's one Anointed Zealot: the convert while it lives, its template once it has fallen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AnointedZealot {
    pub chen: Entity,
    pub unit: Option<Entity>,
    pub template: ZealotTemplate,
    /// The flat damage the anointing holds in the convert's base damage.
    pub base_damage: i32,
}

/// A Scepter Hand of God being channeled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HandOfGodChannel {
    pub caster: Entity,
    pub started_at: u32,
}

/// Match-scoped Chen runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
#[state_hash(ext = 0x96)]
pub struct ChenState {
    pub recalls: Vec<ChenRecall>,
    pub zealots: Vec<AnointedZealot>,
    pub channels: Vec<HandOfGodChannel>,
}

impl ChenState {
    pub fn is_idle(&self) -> bool {
        let Self {
            recalls,
            zealots,
            channels,
        } = self;
        recalls.is_empty() && zealots.is_empty() && channels.is_empty()
    }
}
