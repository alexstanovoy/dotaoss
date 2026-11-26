//! World-level deterministic state for Sniper's Shrapnel zones, charges, and
//! Assassinate kill tracking. Contributes zero bytes to `World`'s state hash when empty.

use bota_proto::{AbilityId, Fixed, Inflictor, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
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
        stuns: true,
    }
}

/// Maximum concurrent active Shrapnel zones (bounded for safety).
pub const MAX_SHRAPNEL_ZONES: usize = 32;

/// An active or incoming Shrapnel zone on the ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

state_hash!(ShrapnelZone {
    owner,
    team,
    center,
    radius,
    dps,
    slow_pct,
    damage_amp_bp,
    active_at,
    expires_at,
    next_tick_at
});

/// Per-Sniper Shrapnel charge pool and restore timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShrapnelCharges {
    pub owner: Entity,
    pub charges: u8,
    pub restore_left: u32,
}

state_hash!(ShrapnelCharges {
    owner,
    charges,
    restore_left
});

/// Match-scoped Sniper runtime state. Emits zero bytes to `StateHash` when empty so
/// matches without Sniper preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SniperState {
    pub shrapnel_zones: Vec<ShrapnelZone>,
    pub shrapnel_charges: Vec<ShrapnelCharges>,
    /// `(victim, last_tick)` guarding non-stacking Shrapnel DoT across overlapping zones.
    pub shrapnel_last_hit: Vec<(Entity, u32)>,
    /// `(target, sniper)` impacts that landed this tick, for Assassinate hero-kill refresh.
    pub assassinate_pending: Vec<(Entity, Entity)>,
}

impl ShrapnelCharges {
    /// Advances charge restoration by one tick and returns the cooldown to display on the slot.
    pub fn tick(&mut self, max_charges: u8, max_restore: u32) -> u32 {
        if self.charges < max_charges {
            self.restore_left = self.restore_left.min(max_restore).saturating_sub(1);
            if self.restore_left == 0 {
                self.charges += 1;
                if self.charges < max_charges {
                    self.restore_left = max_restore;
                }
            }
        }
        if self.charges == 0 {
            self.restore_left
        } else {
            0
        }
    }
}

impl SniperState {
    /// Consumes one Shrapnel charge for `owner`. Returns `None` if empty, else slot cooldown.
    pub fn spend_shrapnel_charge(
        &mut self,
        owner: Entity,
        max_charges: u8,
        restore_ticks: u32,
    ) -> Option<u32> {
        let entry = match self.shrapnel_charges.iter().position(|c| c.owner == owner) {
            Some(i) => &mut self.shrapnel_charges[i],
            None => {
                self.shrapnel_charges.push(ShrapnelCharges {
                    owner,
                    charges: max_charges,
                    restore_left: 0,
                });
                self.shrapnel_charges.last_mut().expect("pushed")
            }
        };
        if entry.charges == 0 {
            return None;
        }
        entry.charges -= 1;
        if entry.restore_left == 0 {
            entry.restore_left = restore_ticks;
        }
        Some(if entry.charges == 0 {
            entry.restore_left
        } else {
            0
        })
    }

    /// Appends a bounded Shrapnel zone, evicting the oldest if at `MAX_SHRAPNEL_ZONES`.
    pub fn push_zone(&mut self, zone: ShrapnelZone) {
        if self.shrapnel_zones.len() >= MAX_SHRAPNEL_ZONES {
            self.shrapnel_zones.remove(0);
        }
        self.shrapnel_zones.push(zone);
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

    #[cfg(test)]
    pub fn charges_of(&self, owner: Entity, default_charges: u8) -> u8 {
        self.shrapnel_charges
            .iter()
            .find(|c| c.owner == owner)
            .map_or(default_charges, |c| c.charges)
    }
}

impl StateHash for SniperState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.shrapnel_zones.is_empty() {
            fnv.u8(0xc8);
            self.shrapnel_zones.state_hash(fnv);
        }
        if !self.shrapnel_charges.is_empty() {
            fnv.u8(0xc9);
            self.shrapnel_charges.state_hash(fnv);
        }
        if !self.shrapnel_last_hit.is_empty() {
            fnv.u8(0xca);
            self.shrapnel_last_hit.state_hash(fnv);
        }
        if !self.assassinate_pending.is_empty() {
            fnv.u8(0xcb);
            self.assassinate_pending.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for SniperState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            shrapnel_zones: vec![ShrapnelZone {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                center: Vec2::from_ints(100, 200),
                radius: 400,
                dps: 30,
                slow_pct: 10,
                damage_amp_bp: 10_000,
                active_at: 36,
                expires_at: 336,
                next_tick_at: 36,
            }],
            shrapnel_charges: vec![ShrapnelCharges {
                owner: crate::engine::Specimen::high(),
                charges: 2,
                restore_left: 500,
            }],
            shrapnel_last_hit: vec![(crate::engine::Specimen::low(), 36)],
            assassinate_pending: vec![(
                crate::engine::Specimen::low(),
                crate::engine::Specimen::high(),
            )],
        }
    }
}
