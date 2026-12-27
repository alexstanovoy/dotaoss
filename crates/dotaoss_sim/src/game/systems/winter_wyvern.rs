//! Winter Wyvern (`npc_dota_hero_winter_wyvern`) — Arctic Burn (including Scepter toggle),
//! Splinter Blast, Cold Embrace (including Shard damage buff), Eldwurm's Edda (innate),
//! and Winter's Curse.

use dotaoss_proto::EffectId;

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

/// The leave a hero has to consume an Eldwurm's Edda for one of its abilities now. Only [`World::edda_permit`] gives one.
#[must_use = "a permit changes nothing until it is used"]
#[derive(Debug)]
pub struct EddaPermit {
    pub hero: Entity,
    /// The place of the ability in its book.
    pub slot: usize,
    /// The slot of its bag that holds the Edda.
    pub item_slot: usize,
}

impl EddaPermit {
    pub const fn hero(&self) -> Entity {
        self.hero
    }
}

pub const MAX_EDDA_GRANTED: usize = 16;
pub const MAX_WINTERS_CURSES: usize = 32;
pub const MAX_CURSE_ENTRANTS: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CurseDuration {
    pub target: Entity,
    pub entrants: Vec<Entity>,
    pub duration_ms: i32,
}

/// Match-scoped Winter Wyvern runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x67)]
pub struct WinterWyvernState {
    /// `(caster, victim)` pairs already burned during the current non-Scepter Arctic Burn flight.
    pub arctic_burn_hits: Vec<(Entity, Entity)>,
    /// Heroes that have already received their starting Eldwurm's Edda.
    pub edda_granted: Vec<Entity>,
    pub curse_durations: Vec<CurseDuration>,
}

impl World {
    pub fn is_arctic_burn_active(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::ARCTIC_BURN_FLIGHT)
    }
    /// If `fallen` dies while under `WINTERS_CURSE_AURA`, credits the kill to Winter Wyvern.
    pub fn winters_curse_override(&self, fallen: Entity) -> Option<Entity> {
        self.modifiers.get(fallen)?.active().find_map(|h| {
            (h.kind.effect_id() == EffectId::WINTERS_CURSE_AURA)
                .then_some(h.source)
                .flatten()
                .filter(|&c| self.entities.contains(c))
        })
    }
}
