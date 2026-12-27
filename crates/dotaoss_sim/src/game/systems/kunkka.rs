//! Kunkka's abilities: Torrent, Tidebringer, X Marks the Spot / Return,
//! Admiral's Rum (innate), Tidal Wave (Aghanim's Shard), and Ghostship.

use dotaoss_core::clamp_to_map;
use dotaoss_proto::{AbilityId, Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};
use crate::game::{Entity, IdleState, TidebringerStrike, World};
use dotaoss_core::heroes::kunkka::data::KUNKKA_TIDEBRINGER_V;

pub const MAX_TORRENTS: usize = 64;
pub const MAX_X_MARKS: usize = 32;
pub const MAX_TIDAL_WAVES: usize = 16;
pub const MAX_GHOSTSHIPS: usize = 32;
pub const MAX_CANNONBALLS: usize = 128;
pub const MAX_RUM_POOLS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingTorrent {
    pub owner: Entity,
    pub team: Team,
    pub center: Vec2,
    pub radius: i32,
    pub delay_left: u32,
    pub total_damage: i32,
    pub stun_ticks: u32,
    pub slow_ticks: u32,
    pub slow_pct: i16,
    pub tick_interval: u16,
    pub erupted: bool,
    pub active_ticks_left: u32,
    pub next_beat_in: u16,
    pub total_beats: u16,
    pub beats_done: u16,
    pub victims: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct XMarkRecord {
    pub caster: Entity,
    pub target: Entity,
    pub mark_pos: Vec2,
    pub is_ally: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActiveTidalWave {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub knockback_dist: i32,
    pub knockback_ticks: u32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ActiveGhostship {
    pub owner: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub crash_pos: Vec2,
    pub dir: Vec2,
    pub delay_left: u32,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub damage: i32,
    pub stun_ticks: u32,
    pub rum_duration: u32,
    pub rum_absorb_pct: i16,
    pub rum_ms_bp: i32,
    pub rum_granted: Vec<Entity>,
    pub fire_cannons: bool,
    pub cannon_volleys_left: u8,
    pub cannon_next_in: u16,
    pub cannon_interval: u16,
    pub cannon_damage: i32,
    pub cannon_speed_per_tick: Fixed,
    pub cannon_distance: Fixed,
    pub cannon_radius: i32,
    pub cannon_count: u8,
    pub forward_cannon_count: u8,
    pub base_cannon_rotation: i32,
    pub rotation_per_cannon: i32,
    pub initial_cannon_offset: i32,
    pub distance_between_cannons: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GhostshipCannonball {
    pub owner: Entity,
    /// The tick its volley was fired: one volley hits a unit once, with whichever ball gets there.
    pub fired_at: u32,
    pub team: Team,
    pub pos: Vec2,
    pub dir: Vec2,
    pub distance_left: Fixed,
    pub speed_per_tick: Fixed,
    pub radius: i32,
    pub damage: i32,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RumPool {
    pub target: Entity,
    pub source: Entity,
    pub absorb_pct: i16,
    pub stored_damage: Fixed,
    pub delay_active: bool,
    pub delay_ticks_left: u32,
    pub next_beat_in: u16,
    pub total_beats: u16,
    pub beats_done: u16,
    pub delay_total_damage: Fixed,
}

/// Match-scoped Kunkka runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x92)]
pub struct KunkkaState {
    pub torrents: Vec<PendingTorrent>,
    pub x_marks: Vec<XMarkRecord>,
    pub tidal_waves: Vec<ActiveTidalWave>,
    pub ghostships: Vec<ActiveGhostship>,
    pub cannonballs: Vec<GhostshipCannonball>,
    pub rum_pools: Vec<RumPool>,
}

pub fn step_along(pos: Vec2, dir: Vec2, dist: Fixed) -> Vec2 {
    let one = i64::from(Fixed::ONE.raw);
    clamp_to_map(Vec2 {
        x: Fixed {
            raw: pos.x.raw + (i64::from(dir.x.raw) * i64::from(dist.raw) / one) as i32,
        },
        y: Fixed {
            raw: pos.y.raw + (i64::from(dir.y.raw) * i64::from(dist.raw) / one) as i32,
        },
    })
}

impl World {
    pub fn has_active_x_mark(&self, caster: Entity) -> bool {
        self.kunkka.x_marks.iter().any(|m| m.caster == caster)
    }
    pub fn prepare_tidebringer(
        &self,
        by: Entity,
        on: Entity,
        manual: bool,
    ) -> Option<TidebringerStrike> {
        let ab = AbilityId::TIDEBRINGER;
        let slot =
            self.abilities.get(by)?.slots.iter().find(|s| {
                s.id == ab && s.level > 0 && s.cooldown == 0 && (manual || s.auto_cast)
            })?;
        if !self.alive(by)
            || self.wears_illusion(by)
            || !self.passive_active(by, AbilityId::TIDEBRINGER)
            || !self.proc_target(by, on)
        {
            return None;
        }
        let level = usize::from(slot.level - 1).min(3);
        Some(TidebringerStrike {
            bonus_damage: self.lv_int(by, &KUNKKA_TIDEBRINGER_V.damage_bonus, level),
            armor_pierce_pct: self
                .lv_int(by, &KUNKKA_TIDEBRINGER_V.pierces_armor, level)
                .clamp(0, 100),
        })
    }
}
