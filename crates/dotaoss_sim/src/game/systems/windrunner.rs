//! Windranger (`npc_dota_hero_windrunner`) abilities: Shackleshot, Powershot, Windrun,
//! Gale Force (Shard), Focus Fire (+ Cancel), and Tailwind (innate).

use dotaoss_proto::{EffectId as Ef, Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_SHACKLE_ORIGINS: usize = 64;
pub const MAX_POWERSHOT_ARROWS: usize = 32;
pub const MAX_GALE_ZONES: usize = 16;
pub const MAX_FOCUS_FIRES: usize = 16;
pub const MAX_TAILWIND_STACKS: usize = 10;
/// The parts of a tick [`FocusFireState::next_attack_at`] counts in.
pub const TICK_PARTS: u64 = Fixed::ONE.raw as u64;
/// `cos(23°) * 1000` for Shackleshot's 23-degree half-angle latch cone.
pub const SHACKLE_COS_MILLI: i64 = 920;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ShackleOrigin {
    pub missile: Entity,
    pub caster: Entity,
    pub origin: Vec2,
    pub level: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PowershotChannel {
    pub caster: Entity,
    pub target_pos: Vec2,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub max_ticks: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PowershotArrow {
    pub body: Option<Entity>,
    pub caster: Entity,
    pub team: Team,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub traveled: i32,
    pub max_range: i32,
    pub speed: i32,
    pub width: i32,
    pub tree_width: i32,
    pub vision_radius: i32,
    pub vision_ticks: u16,
    pub base_damage: i32,
    pub damage_reduction_pct: i32,
    pub slow_bp: i32,
    pub slow_ticks: u32,
    pub execute_pct: i32,
    pub hits: u16,
    pub struck: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GaleZone {
    pub caster: Entity,
    pub team: Team,
    pub center: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub radius: i32,
    pub push_per_tick: i32,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FocusFireState {
    pub caster: Entity,
    pub target: Entity,
    pub level: u8,
    /// When she shoots next, in [`TICK_PARTS`]: her attacks fall between ticks, and what one is
    /// late by the next is not.
    pub next_attack_at: u64,
    /// Paused strictly by an explicit player Stop or Hold order, and cleared by any subsequent
    /// non-Stop/Hold player order or a fresh Focus Fire cast.
    pub paused: bool,
}

/// Match-scoped Windranger runtime state; contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
pub struct WindrunnerState {
    #[state_hash(ext = 0x82)]
    pub shackles: Vec<ShackleOrigin>,
    #[state_hash(ext = 0x83)]
    pub powershot_channels: Vec<PowershotChannel>,
    #[state_hash(ext = 0x86)]
    pub focus_fires: Vec<FocusFireState>,
}

pub fn in_shackle_cone(
    origin: Vec2,
    point: Vec2,
    dir_x_milli: i32,
    dir_y_milli: i32,
    max_sq: i64,
) -> Option<i64> {
    let dx = i64::from(point.x.raw) - i64::from(origin.x.raw);
    let dy = i64::from(point.y.raw) - i64::from(origin.y.raw);
    let dist_sq = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
    if dist_sq == 0 || dist_sq > max_sq {
        return None;
    }
    let dot = dx
        .saturating_mul(i64::from(dir_x_milli))
        .saturating_add(dy.saturating_mul(i64::from(dir_y_milli)));
    if dot <= 0 {
        return None;
    }
    let dist = ((dist_sq as u64).isqrt() as i64).max(1);
    // `dot / 1000 >= dist * SHACKLE_COS_MILLI / 1000` => `dot >= dist * SHACKLE_COS_MILLI`
    if dot >= dist.saturating_mul(SHACKLE_COS_MILLI) {
        Some(dist_sq)
    } else {
        None
    }
}

impl World {
    pub fn set_focus_fire_paused(&mut self, caster: Entity, paused: bool) {
        for ff in &mut self.windrunner.focus_fires {
            if ff.caster == caster {
                ff.paused = paused;
            }
        }
    }

    pub fn focus_fire_replaces_swing(&self, caster: Entity, target: Entity) -> bool {
        self.windrunner
            .focus_fires
            .iter()
            .any(|f| f.caster == caster && f.target == target)
            && self.has_effect(caster, Ef::FOCUSFIRE)
            && self.can_focus_fire_at(caster, target)
    }

    pub fn windrunner_ignores_cast_range_bonus(id: dotaoss_proto::AbilityId) -> bool {
        id == dotaoss_proto::AbilityId::FOCUSFIRE
    }
}
