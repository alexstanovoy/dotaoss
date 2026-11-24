//! World-level deterministic state for Razor's active Plasma Field rings, delayed L25 rings,
//! active Static Links, and Storm Surge internal cooldowns. Contributes zero bytes to `World`'s
//! state hash when empty.

use bota_proto::{Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Maximum concurrent Plasma Field rings (active or delayed) across a match (bounded DoS cap).
pub const MAX_PLASMA_RINGS: usize = 64;

/// An active expanding and contracting Plasma Field ring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlasmaFieldRing {
    pub owner: Entity,
    pub team: Team,
    pub last_pos: Vec2,
    pub level: u8,
    pub max_radius: i32,
    pub elapsed_ticks: u16,
    pub damage_scale_pct: u8,
    pub slow_ticks: u16,
    pub damage_amp_bp: i32,
    pub hit_outward: Vec<Entity>,
    pub hit_inward: Vec<Entity>,
}

state_hash!(PlasmaFieldRing {
    owner,
    team,
    last_pos,
    level,
    max_radius,
    elapsed_ticks,
    damage_scale_pct,
    slow_ticks,
    damage_amp_bp,
    hit_outward,
    hit_inward
});

/// A delayed second Plasma Field ring queued by Razor's L25 talent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DelayedPlasmaField {
    pub owner: Entity,
    pub team: Team,
    pub last_pos: Vec2,
    pub level: u8,
    pub max_radius: i32,
    pub damage_scale_pct: u8,
    pub slow_ticks: u16,
    pub damage_amp_bp: i32,
    pub wait_ticks: u16,
}

state_hash!(DelayedPlasmaField {
    owner,
    team,
    last_pos,
    level,
    max_radius,
    damage_scale_pct,
    slow_ticks,
    damage_amp_bp,
    wait_ticks
});

/// An active Static Link leash draining attack damage (and L25 attack speed) every second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StaticLink {
    pub owner: Entity,
    pub target: Entity,
    pub drain_rate: i32,
    pub as_rate: i32,
    pub break_range: i32,
    pub drain_duration_ticks: u32,
    pub elapsed_ticks: u32,
    pub stolen_damage: i32,
    pub stolen_as: i32,
}

state_hash!(StaticLink {
    owner,
    target,
    drain_rate,
    as_rate,
    break_range,
    drain_duration_ticks,
    elapsed_ticks,
    stolen_damage,
    stolen_as
});

/// Storm Surge internal cooldown tracker per Razor instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StormSurgeCooldown {
    pub owner: Entity,
    pub ready_tick: u32,
}

state_hash!(StormSurgeCooldown { owner, ready_tick });

/// Match-scoped Razor runtime state. Emits zero bytes to `StateHash` when empty so matches
/// without Razor preserve identical digests.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RazorState {
    pub rings: Vec<PlasmaFieldRing>,
    pub delayed_rings: Vec<DelayedPlasmaField>,
    pub links: Vec<StaticLink>,
    pub storm_surge_cds: Vec<StormSurgeCooldown>,
}

impl DelayedPlasmaField {
    pub fn primary(
        owner: Entity,
        team: Team,
        last_pos: Vec2,
        level: u8,
        max_radius: i32,
        slow_ticks: u32,
        damage_amp_bp: i32,
    ) -> Self {
        Self {
            owner,
            team,
            last_pos,
            level,
            max_radius,
            damage_scale_pct: 100,
            slow_ticks: slow_ticks.min(u32::from(u16::MAX)) as u16,
            damage_amp_bp,
            wait_ticks: 0,
        }
    }

    pub fn second_ring(self, cut_pct: i32, wait_ticks: u32) -> Self {
        Self {
            damage_scale_pct: (100 - cut_pct.clamp(0, 100)) as u8,
            wait_ticks: wait_ticks.min(u32::from(u16::MAX)) as u16,
            ..self
        }
    }
}

impl StaticLink {
    pub fn new(
        owner: Entity,
        target: Entity,
        drain_rate: i32,
        as_rate: i32,
        break_range: i32,
        drain_duration_ticks: u32,
    ) -> Self {
        Self {
            owner,
            target,
            drain_rate,
            as_rate,
            break_range,
            drain_duration_ticks,
            elapsed_ticks: 0,
            stolen_damage: 0,
            stolen_as: 0,
        }
    }

    pub fn step_drain(&mut self) -> bool {
        self.elapsed_ticks = self.elapsed_ticks.saturating_add(1);
        if self
            .elapsed_ticks
            .is_multiple_of(bota_core::rules::TICKS_PER_SECOND)
        {
            self.stolen_damage = self.stolen_damage.saturating_add(self.drain_rate);
            self.stolen_as = self.stolen_as.saturating_add(self.as_rate);
            true
        } else {
            false
        }
    }
}

impl PlasmaFieldRing {
    pub fn from_delayed(d: DelayedPlasmaField) -> Self {
        Self {
            owner: d.owner,
            team: d.team,
            last_pos: d.last_pos,
            level: d.level,
            max_radius: d.max_radius,
            elapsed_ticks: 0,
            damage_scale_pct: d.damage_scale_pct,
            slow_ticks: d.slow_ticks,
            damage_amp_bp: d.damage_amp_bp,
            hit_outward: Vec::new(),
            hit_inward: Vec::new(),
        }
    }

    /// Marks `foe` as hit on the current pass if in range and not yet struck on this pass.
    pub fn try_mark_hit(
        &mut self,
        outward: bool,
        dist: i32,
        hull: i32,
        cur: i32,
        ring_width: i32,
        foe: Entity,
    ) -> bool {
        let edge_dist = (dist - hull).max(0);
        let seen = if outward {
            if edge_dist > cur + ring_width {
                return false;
            }
            &mut self.hit_outward
        } else {
            if edge_dist > self.max_radius + ring_width || dist + hull < cur {
                return false;
            }
            &mut self.hit_inward
        };
        if seen.contains(&foe) {
            return false;
        }
        seen.push(foe);
        true
    }
}

impl RazorState {
    pub fn active_link_target(&self, owner: Entity) -> Option<Entity> {
        self.links
            .iter()
            .find(|l| l.owner == owner)
            .map(|l| l.target)
    }

    pub fn storm_surge_ready(&self, owner: Entity, now: u32) -> bool {
        !self
            .storm_surge_cds
            .iter()
            .any(|c| c.owner == owner && now < c.ready_tick)
    }

    pub fn set_storm_surge_ready(&mut self, owner: Entity, ready_tick: u32) {
        if let Some(c) = self.storm_surge_cds.iter_mut().find(|c| c.owner == owner) {
            c.ready_tick = ready_tick;
        } else {
            self.storm_surge_cds
                .push(StormSurgeCooldown { owner, ready_tick });
        }
    }

    pub fn take_links_of(&mut self, owner: Entity) -> Vec<StaticLink> {
        let mut out = Vec::new();
        self.links.retain(|l| {
            if l.owner == owner {
                out.push(*l);
                false
            } else {
                true
            }
        });
        out
    }
}

impl StateHash for RazorState {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.rings.is_empty() {
            fnv.u8(0xe4);
            self.rings.state_hash(fnv);
        }
        if !self.delayed_rings.is_empty() {
            fnv.u8(0xe5);
            self.delayed_rings.state_hash(fnv);
        }
        if !self.links.is_empty() {
            fnv.u8(0xe6);
            self.links.state_hash(fnv);
        }
        if !self.storm_surge_cds.is_empty() {
            fnv.u8(0xe7);
            self.storm_surge_cds.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for RazorState {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self {
            rings: vec![PlasmaFieldRing {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                last_pos: Vec2::ZERO,
                level: 3,
                max_radius: 700,
                elapsed_ticks: 15,
                damage_scale_pct: 100,
                slow_ticks: 45,
                damage_amp_bp: 10_000,
                hit_outward: vec![crate::engine::Specimen::low()],
                hit_inward: Vec::new(),
            }],
            delayed_rings: vec![DelayedPlasmaField {
                owner: crate::engine::Specimen::high(),
                team: Team::Radiant,
                last_pos: Vec2::ZERO,
                level: 3,
                max_radius: 700,
                damage_scale_pct: 70,
                slow_ticks: 45,
                damage_amp_bp: 10_000,
                wait_ticks: 24,
            }],
            links: vec![StaticLink {
                owner: crate::engine::Specimen::high(),
                target: crate::engine::Specimen::low(),
                drain_rate: 24,
                as_rate: 24,
                break_range: 800,
                drain_duration_ticks: 540,
                elapsed_ticks: 60,
                stolen_damage: 48,
                stolen_as: 48,
            }],
            storm_surge_cds: vec![StormSurgeCooldown {
                owner: crate::engine::Specimen::high(),
                ready_tick: 75,
            }],
        }
    }
}
