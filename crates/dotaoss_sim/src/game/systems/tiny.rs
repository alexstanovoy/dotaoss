//! Tiny (`npc_dota_hero_tiny`) abilities: Avalanche, Toss, Tree Grab / Tree Throw,
//! Tree Volley (Aghanim's Scepter), Grow, and Insurmountable (innate).

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Period, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_AVALANCHES: usize = 32;
pub const MAX_TOSSES: usize = 16;
pub const MAX_TREE_THROWS: usize = 32;
pub const MAX_TREE_CHANNELS: usize = 16;

/// Active Avalanche zone delivering multi-wave Magical damage and micro-stuns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AvalancheWave {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub wave_damage: i32,
    pub stun_ticks: u16,
    pub period: Period,
    pub waves_left: u8,
    pub next_tick: u32,
}

/// Active Toss airborne trajectory carrying a grabbed unit to a target unit or point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TossFlight {
    pub caster: Entity,
    pub grabbed: Entity,
    pub target_unit: Option<Entity>,
    pub from: Vec2,
    pub dest: Vec2,
    pub started_tick: u32,
    pub duration_ticks: u16,
    pub level: u8,
}

/// Active Tree Throw or Tree Volley projectile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TreeThrowProj {
    pub caster: Entity,
    pub target_unit: Option<Entity>,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed: i32,
    pub splash_radius: i32,
    pub bonus_damage: i32,
    pub ability: Ab,
    pub apply_shard_slow: bool,
    pub ticks_left: u16,
}

/// Active Tree Volley channel state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TreeChannelEntry {
    pub caster: Entity,
    pub target_pos: Vec2,
    pub next_throw_tick: u32,
    /// The tick its channel runs out.
    pub ends_at: u32,
}

/// Match-scoped Tiny runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x8e)]
pub struct TinyState {
    pub avalanches: Vec<AvalancheWave>,
    pub tosses: Vec<TossFlight>,
    pub tree_throws: Vec<TreeThrowProj>,
    pub channels: Vec<TreeChannelEntry>,
    pub tree_grab_held: Vec<Entity>,
}

/// Whether `book` has Tiny's Insurmountable innate learned (slow resist applies to AS slows).
pub fn has_insurmountable_book(book: Option<&crate::game::AbilityBook>) -> bool {
    book.is_some_and(|b| {
        b.slots
            .iter()
            .any(|s| s.id == Ab::TINY_INSURMOUNTABLE && s.level > 0)
    })
}

impl World {
    /// Whether `unit` is currently airborne from Tiny's Toss.
    pub fn is_tossed(&self, unit: Entity) -> bool {
        self.has_effect(unit, Ef::TINY_TOSS)
    }

    /// Tiny's learned Grow rank (`0..=3`), used to project `UnitView.look`.
    pub fn tiny_grow_level(&self, unit: Entity) -> u8 {
        self.carried_level(unit, Ab::TINY_GROW)
    }
}
