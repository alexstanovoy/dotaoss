//! World-level deterministic state for Sniper's Shrapnel zones, charges, and
//! Assassinate kill tracking. Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{AbilityId, Fixed, Inflictor, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, Push, PushPhase};

/// Constructs a Sniper forced-movement `Push` (ground slide or airborne arc).
#[allow(clippy::too_many_arguments)]
pub fn sniper_push(
    source: Entity,
    ability: AbilityId,
    team: Team,
    pos: Vec2,
    aim: Vec2,
    dist: i32,
    tick: u32,
    arc: Option<(u32, i32)>,
) -> Push {
    let (speed, phase) = match arc {
        Some((duration, height)) => (
            Fixed::ZERO,
            PushPhase::Arc {
                from: pos,
                started: tick,
                duration,
                height,
                tree_radius: 0,
                landing: None,
            },
        ),
        None => (
            Fixed::from_int(dist.saturating_mul(10).max(1)),
            PushPhase::Ground,
        ),
    };
    Push {
        source,
        inflictor: Inflictor::Ability(ability),
        team,
        aim,
        speed,
        clear: pos,
        effect: None,
        phase,
        kind: crate::game::PushKind::Carry,
    }
}

/// Maximum concurrent active Shrapnel zones (bounded for safety).
pub const MAX_SHRAPNEL_ZONES: usize = 32;

/// An active or incoming Shrapnel zone on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShrapnelZone {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub dps: i32,
    pub slow_pct: i32,
    pub damage_amp_bp: i32,
    pub active_at: u32,
    pub expires_at: u32,
    pub next_tick_at: u32,
}

impl ShrapnelZone {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        owner: Entity,
        team: Team,
        center: Vec2,
        radius: i32,
        dps: i32,
        slow_pct: i32,
        damage_amp_bp: i32,
        active_at: u32,
        duration: u32,
    ) -> Self {
        Self {
            owner,
            team,
            center,
            radius,
            dps,
            slow_pct,
            damage_amp_bp,
            active_at,
            expires_at: active_at.saturating_add(duration),
            next_tick_at: active_at,
        }
    }
}

/// Retired Shrapnel charges: Shrapnel's charges live in the shared ability charge pool. Nothing
/// records these any more; teardown and cheats still clear the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShrapnelCharges {
    pub owner: Entity,
    pub charges: u8,
    pub restore_left: u32,
}

/// Match-scoped Sniper runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Sniper preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash)]
pub struct SniperState {
    #[state_hash(ext = 0xc9)]
    pub shrapnel_charges: Vec<ShrapnelCharges>,
    /// `(victim, last_tick)` guarding non-stacking Shrapnel DoT across overlapping zones.
    #[state_hash(ext = 0xca)]
    pub shrapnel_last_hit: Vec<(Entity, u32)>,
    /// `(target, sniper)` impacts that landed this tick, for Assassinate hero-kill refresh.
    #[state_hash(ext = 0xcb)]
    pub assassinate_pending: Vec<(Entity, Entity)>,
}

impl SniperState {
    pub fn is_idle(&self) -> bool {
        let Self {
            shrapnel_charges,
            shrapnel_last_hit,
            assassinate_pending,
        } = self;
        shrapnel_charges.is_empty()
            && shrapnel_last_hit.is_empty()
            && assassinate_pending.is_empty()
    }

    /// Records a Shrapnel DoT hit if `victim` has not been hit within `interval` ticks.
    pub fn claim_shrapnel_hit(&mut self, victim: Entity, now: u32, interval: u32) -> bool {
        if self
            .shrapnel_last_hit
            .iter()
            .any(|&(e, t)| e == victim && now.saturating_sub(t) < interval)
        {
            return false;
        }
        self.shrapnel_last_hit.push((victim, now));
        true
    }
}
