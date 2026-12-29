//! Timbersaw (`npc_dota_hero_shredder`) abilities: Whirling Death, Timber Chain,
//! Reactive Armor (passive + Scepter barrier bomb), Flamethrower (Shard),
//! Chakram / Return Chakram, and Exposure Therapy (innate).

use dotaoss_core::{rules, ticks_of_ms};
use dotaoss_proto::{AbilityId, EffectId, Fixed, ForcedPhase, ForcedView, Inflictor, Period, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};
use dotaoss_core::heroes::shredder::BARRIER_GROWTH_INTERVAL_MS;

/// Ticks between one growth of Reactive Armor's barrier and the next.
pub const BARRIER_GROWTH_TICKS: u32 = ticks_of_ms(BARRIER_GROWTH_INTERVAL_MS);

/// Bounded DoS caps on concurrent Timbersaw runtime objects.
pub const MAX_TIMBER_CHAINS: usize = 16;
pub const MAX_REACTIVE_BOMBS: usize = 16;
pub const MAX_FLAMETHROWERS: usize = 16;
pub const MAX_CHAKRAMS: usize = 16;

/// Active Timber Chain flight (extending or pulling Timbersaw to a latched tree).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimberChainFlight {
    pub caster: Entity,
    pub tip: Vec2,
    pub end: Vec2,
    pub speed: i32,
    pub chain_radius: i32,
    pub damage_radius: i32,
    pub damage: i32,
    /// `0` = extending, `1` = latched to rooted tree, `2` = latched to planted tree.
    pub latched_kind: u8,
    pub latched_idx: u32,
    pub latched_at: Vec2,
    pub hit: Vec<Entity>,
}

/// Active Reactive Armor Scepter barrier-and-explosion bomb.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ReactiveArmorBomb {
    pub caster: Entity,
    pub tick_accum: u16,
    pub max_shield: i32,
    pub shield_per_sec: i32,
    pub shield_per_sec_per_enemy: i32,
    pub radius: i32,
    pub explosion_radius: i32,
    pub base_explosion: i32,
}

/// Active Flamethrower directional cone following the caster's facing.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FlamethrowerCone {
    pub caster: Entity,
    pub ticks_left: u32,
    pub tick_accum: u16,
    pub dps: i32,
    pub width: i32,
    pub length: i32,
    pub slow_pct: i32,
    pub building_dmg_pct: i32,
    pub building_damage_remainders: Vec<(Entity, i32)>,
    pub linger_ticks: u32,
}

/// Active Chakram saw blade (outbound, spinning in place, or returning).
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ChakramSaw {
    pub caster: Entity,
    pub pos: Vec2,
    pub target: Vec2,
    /// `0` = outbound, `1` = spinning, `2` = returning.
    pub phase: u8,
    pub speed: i32,
    pub radius: i32,
    pub pass_damage: i32,
    pub dps: i32,
    pub slow_per_step: i32,
    pub slow_hp_step: i32,
    pub period: Period,
    pub tick_accum: u16,
    pub break_distance: i32,
    pub mana_per_sec: i32,
    pub pass_slow_ticks: u32,
    pub hit: Vec<Entity>,
}

/// Match-scoped Timbersaw runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x63)]
pub struct ShredderState {
    pub chains: Vec<TimberChainFlight>,
    pub bombs: Vec<ReactiveArmorBomb>,
    pub flamethrowers: Vec<FlamethrowerCone>,
    pub chakrams: Vec<ChakramSaw>,
}

pub fn step_per_tick(speed: i32) -> Fixed {
    let raw = (i64::from(speed) * i64::from(Fixed::ONE.raw) / i64::from(rules::TICKS_PER_SECOND))
        .max(1) as i32;
    Fixed { raw }
}

impl World {
    pub fn is_timber_chaining(&self, caster: Entity) -> bool {
        self.has_effect(caster, EffectId::TIMBER_CHAIN)
    }

    /// Projected horizontal forced motion while Timbersaw is pulled by Timber Chain.
    pub fn timber_chain_forced_view(&self, unit: Entity) -> Option<ForcedView> {
        self.is_timber_chaining(unit).then_some(ForcedView {
            phase: ForcedPhase::Pushed,
            height: Fixed::ZERO,
            inflictor: Some(Inflictor::Ability(AbilityId::TIMBER_CHAIN)),
        })
    }
    /// Casts Return Chakram (`shredder_return_chakram`): recalls the caster's active saw blade.
    pub fn can_recall_chakram(&self, caster: Entity) -> bool {
        self.shredder
            .chakrams
            .iter()
            .any(|saw| saw.caster == caster && saw.phase < 2)
    }
}
