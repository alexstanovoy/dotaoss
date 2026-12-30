//! Ember Spirit's abilities: Immolation (innate), Searing Chains, Sleight of Fist,
//! Flame Guard, Fire Remnant, and Activate Fire Remnant.

use dotaoss_proto::{Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};

/// Global bounded cap on active Fire Remnants.
pub const MAX_FIRE_REMNANTS: usize = 32;
/// Per-hero bounded cap on concurrent Fire Remnants.
pub const MAX_FIRE_REMNANTS_PER_HERO: usize = 10;

/// An active Fire Remnant rushing to or standing at `target_pos`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FireRemnant {
    pub id: Entity,
    pub owner: Entity,
    pub pos: Vec2,
    pub target_pos: Vec2,
    pub speed_per_tick: Fixed,
    pub arrived: bool,
}

/// Active Sleight of Fist slash sequence for one caster.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SleightOfFistState {
    pub caster: Entity,
    pub start_pos: Vec2,
    pub level: u8,
    pub targets: Vec<Entity>,
    pub next_index: usize,
    pub next_slash_tick: u32,
}

/// Active Activate Fire Remnant dash visiting remnants in order.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FireRemnantDash {
    pub caster: Entity,
    pub level: u8,
    pub waypoints: Vec<(Entity, Vec2)>,
    pub next_idx: usize,
    pub speed_per_tick: Fixed,
    pub leg_speed_per_tick: Fixed,
    pub leg_started: bool,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FlameGuardAura {
    pub caster: Entity,
    /// The tick it was cast on, which it looks for whom to burn from.
    pub since: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FlameBurn {
    pub caster: Entity,
    pub victim: Entity,
    /// The tick the aura took hold of the victim, which its burn beats from.
    pub since: u32,
    pub until: u32,
}

/// Match-scoped Ember Spirit runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x2e)]
pub struct EmberSpiritState {
    pub remnants: Vec<FireRemnant>,
    pub sleights: Vec<SleightOfFistState>,
    pub dashes: Vec<FireRemnantDash>,
    pub dash_landed_at: Vec<(Entity, u32)>,
    pub guards: Vec<FlameGuardAura>,
    pub burns: Vec<FlameBurn>,
}

impl World {
    /// W — Sleight of Fist: slashes every enemy in AoE once every `attack_interval` while
    /// invulnerable, then returns to the starting position.
    pub fn is_sleight_of_fisting(&self, caster: Entity) -> bool {
        self.ember_spirit
            .sleights
            .iter()
            .any(|s| s.caster == caster)
    }
    /// Whether Ember is dashing through his Fire Remnants (or just landed on this tick):
    /// the dash owns his movement and swings, and a pending walk resumes on the following frame.
    pub fn is_fire_remnant_dashing(&self, caster: Entity) -> bool {
        self.ember_spirit.dashes.iter().any(|d| d.caster == caster)
            || self
                .ember_spirit
                .dash_landed_at
                .iter()
                .any(|&(c, tick)| c == caster && tick == self.tick)
    }
}
