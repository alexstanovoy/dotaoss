//! Faceless Void (`npc_dota_hero_faceless_void`):
//! - Q — Time Walk (`faceless_void_time_walk`) + Scepter Reverse Time Walk (`faceless_void_time_walk_reverse`)
//! - W — Time Dilation (`faceless_void_time_dilation`) + Shard self buff
//! - E — Time Lock (`faceless_void_time_lock`)
//! - Innate — Distortion Field (`faceless_void_distortion_field`)
//! - R — Chronosphere (`faceless_void_chronosphere`)

use dotaoss_core::Laying;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, World};

/// PRD slot index for Time Lock (disjoint from Spirit Breaker's 241).
pub const TIME_LOCK_PRD_PLACE: usize = 242;
/// Bounded cap on concurrent Time Walk dashes.
pub const MAX_TIME_WALK_DASHES: usize = 16;
/// Bounded cap on Reverse Time Walk return anchors.
pub const MAX_REVERSE_ANCHORS: usize = 16;
/// Bounded cap on tracked Time Walk damage history entries across a match.
pub const MAX_DAMAGE_HISTORY: usize = 256;
/// Maximum ticks of damage history retained (2.5s L10L talent + 5 ticks margin).
pub const MAX_BACKTRACK_WINDOW_TICKS: u32 = 80;
/// Scepter Reverse Time Walk cast window (1.5s = 45 ticks per 7.42 live replays).
pub const REVERSE_WINDOW_TICKS: u32 = 45;
/// Bounded cap on pending delayed Time Lock follow-up attacks.
pub const MAX_DELAYED_TIME_LOCKS: usize = 32;
/// Maximum chained Time Lock proc depth to prevent unbounded recursion.
pub const MAX_TIME_LOCK_CHAIN_DEPTH: u8 = 4;
/// Bounded cap on active Chronosphere domes.
pub const MAX_CHRONOSPHERES: usize = 8;

/// One damage instance recorded for Time Walk backtracking.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimeWalkDamage {
    pub unit: Entity,
    pub tick: u32,
    pub amount: Fixed,
}

/// An in-flight Time Walk or Reverse Time Walk invulnerable dash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimeWalkDash {
    pub unit: Entity,
    pub origin: Vec2,
    pub dest: Vec2,
    pub speed_per_tick: Fixed,
    pub scepter_aoe: i32,
}

/// Stored origin for casting Scepter Reverse Time Walk within the return window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ReverseTimeWalkAnchor {
    pub unit: Entity,
    pub origin: Vec2,
    pub expires_tick: u32,
}

/// Fractional recovery of a victim's shared ability and charge clocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimeDilationClock {
    pub unit: Entity,
    pub accum_bp: u16,
    pub clock_tick: u32,
    pub clock_allowed: bool,
}

/// Pending delayed instant attack triggered by a Time Lock bash.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DelayedTimeLock {
    pub attacker: Entity,
    pub target: Entity,
    pub trigger_tick: u32,
    /// The place of Time Lock's rank in its values.
    pub level: u8,
    pub depth: u8,
}

/// Match-scoped Faceless Void runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x71)]
pub struct FacelessVoidState {
    pub damage_history: Vec<TimeWalkDamage>,
    pub dashes: Vec<TimeWalkDash>,
    pub reverse_anchors: Vec<ReverseTimeWalkAnchor>,
    pub dilations: Vec<TimeDilationClock>,
    pub delayed_locks: Vec<DelayedTimeLock>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimeDilationParams {
    pub ms_slow_per: i32,
    pub as_slow_per: i32,
    pub cd_slow_pct: u8,
    pub stacks: u16,
    pub dps_per: i32,
}

impl TimeDilationParams {
    /// What the dilation of one enemy with `stacks` abilities on cooldown (and one) slows.
    pub fn delta(self, stacks: i32) -> dotaoss_core::PeriodicStats {
        let kept = [self.ms_slow_per, self.as_slow_per];
        let laying = Laying::unbonused(0)
            .with_stacks(stacks.clamp(0, i32::from(u16::MAX)) as u16)
            .with_kept(&kept);
        dotaoss_core::PeriodicStats::of(World::effect_stat(Ef::TIME_DILATION_SLOW, &laying).delta)
    }
}

impl World {
    pub fn time_dilation_paused(&self, unit: Entity) -> bool {
        (self.has_effect(unit, Ef::TIME_DILATION_SLOW)
            || self.has_effect(unit, Ef::TIME_DILATION_SELFBUFF))
            && self.owned_effects.records.ground_zones.iter().any(|zone| {
                // Modifier clocks run before the ground zone spends this tick.
                zone.ability == Ab::CHRONOSPHERE
                    && zone.remaining_ticks > 1
                    && self.within_chronosphere(unit, zone)
            })
    }
}
