//! Hoodwink (`npc_dota_hero_hoodwink`) abilities: Acorn Shot, Bushwhack, Scurry,
//! Decoy (Aghanim's Scepter), Hunter's Boomerang (Aghanim's Shard), Sharpshooter / Release,
//! and Mistwoods Wayfarer (innate).

use dotaoss_core::{clamp_to_map, rules};
use dotaoss_proto::{EffectId as Ef, Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, Modifier, World};
use dotaoss_core::heroes::hoodwink::data::HOODWINK_SHARPSHOOTER_V;

pub const MAX_ACORNS: usize = 32;
pub const MAX_NETS: usize = 32;
pub const MAX_TRAPS: usize = 32;
pub const MAX_DECOYS: usize = 16;
pub const MAX_BOOMERANGS: usize = 16;
pub const MAX_SHARPSHOOTERS: usize = 16;
pub const MAX_BOLTS: usize = 16;
pub const MAX_RECOILS: usize = 16;
pub const ACORN_TREE_DURATION_TICKS: u32 = 20 * rules::TICKS_PER_SECOND;

/// Active Acorn Shot projectile or pending bounce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AcornProj {
    pub caster: Entity,
    pub target_unit: Option<Entity>,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed: i32,
    pub bounces_left: u8,
    pub level: u8,
    pub delay_ticks: u8,
    pub plant_tree: bool,
    pub last_hit: Option<Entity>,
    pub ticks_left: u16,
}

/// Active Bushwhack net projectile in flight: Hoodwink's own, or a Decoy's at its attacker, which
/// brings a tree of its own and holds for its own time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BushwhackNet {
    pub caster: Entity,
    pub pos: Vec2,
    pub dest: Vec2,
    pub speed: i32,
    pub radius: i32,
    pub level: u8,
    pub ticks_left: u16,
    #[state_hash(ext = 0x01)]
    pub decoy_stun_ticks: Option<u16>,
}

/// Active Bushwhack trap binding a victim to a standing tree spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BushwhackTrap {
    pub victim: Entity,
    pub tree_pos: Vec2,
    /// Whose Bushwhack has yet to begin dragging the victim to the tree, which it does the tick
    /// after it is caught.
    #[state_hash(ext = 0x01)]
    pub dragged_by: Option<Entity>,
}

/// Active Decoy illusion waiting to throw a Bushwhack at its attacker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DecoyEntry {
    pub owner: Entity,
    pub illusion: Entity,
    pub detonate_radius: i32,
    pub stun_ticks: u16,
}

/// Active Hunter's Boomerang curved projectile.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BoomerangProj {
    pub caster: Entity,
    pub start: Vec2,
    pub apex: Vec2,
    pub control: Vec2,
    pub returning: bool,
    pub elapsed: u16,
    pub leg_ticks: u16,
    pub radius: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub spell_amp: i16,
    pub mark_ticks: u16,
    pub hit: Vec<Entity>,
}

/// Active Sharpshooter windup state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SharpshooterCharge {
    pub caster: Entity,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub started_tick: u32,
    pub max_charge_ticks: u16,
    pub misfire_ticks: u16,
    pub level: u8,
    #[state_hash(ext = 0x01)]
    pub decoy_owner: Option<Entity>,
}

/// Active Sharpshooter high-speed bolt.
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SharpshooterBolt {
    pub caster: Entity,
    pub team: Team,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed: i32,
    pub width: i32,
    pub vision: i32,
    pub remaining_dist: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub debuff_ticks: u16,
    pub hit_creeps: Vec<Entity>,
    #[state_hash(ext = 0x01)]
    pub decoy_owner: Option<Entity>,
}

/// Active Sharpshooter backward recoil movement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SharpshooterRecoil {
    pub caster: Entity,
    pub from: Vec2,
    pub dest: Vec2,
    pub elapsed: u16,
    pub total_ticks: u16,
}

/// Match-scoped Hoodwink runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x8f)]
pub struct HoodwinkState {
    pub acorns: Vec<AcornProj>,
    pub nets: Vec<BushwhackNet>,
    pub traps: Vec<BushwhackTrap>,
    pub decoys: Vec<DecoyEntry>,
    pub boomerangs: Vec<BoomerangProj>,
    pub sharpshooters: Vec<SharpshooterCharge>,
    pub bolts: Vec<SharpshooterBolt>,
    pub recoils: Vec<SharpshooterRecoil>,
}

#[inline]
/// Whether a periodic modifier carries its whole damage in its `amount`, for its beats to pay
/// exactly: Bushwhack's trap.
pub fn pays_whole_total(modifier: &Modifier) -> bool {
    modifier.kind.effect_id() == Ef::HOODWINK_BUSHWHACK_TRAP
}

pub fn quad_bezier(p0: Vec2, p1: Vec2, p2: Vec2, num: i64, den: i64) -> Vec2 {
    let u = den - num;
    let d2 = (den * den).max(1);
    let x = (u * u * i64::from(p0.x.raw)
        + 2 * u * num * i64::from(p1.x.raw)
        + num * num * i64::from(p2.x.raw))
        / d2;
    let y = (u * u * i64::from(p0.y.raw)
        + 2 * u * num * i64::from(p1.y.raw)
        + num * num * i64::from(p2.y.raw))
        / d2;
    Vec2 {
        x: Fixed { raw: x as i32 },
        y: Fixed { raw: y as i32 },
    }
}

impl World {
    /// Whether `unit` is currently winding up Hoodwink's Sharpshooter (unable to walk while
    /// charging, without carrying `StatusFlags::ROOTED`).
    pub fn is_hoodwink_sharpshooting(&self, unit: Entity) -> bool {
        self.hoodwink.sharpshooters.iter().any(|s| s.caster == unit)
    }
    pub fn sharpshooter_charge_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32)> {
        self.hoodwink
            .sharpshooters
            .iter()
            .filter_map(|charge| {
                let owner = charge.decoy_owner.unwrap_or(charge.caster);
                let lvl = usize::from(charge.level);
                let values = &HOODWINK_SHARPSHOOTER_V;
                if self.lv_int(owner, &values.vision_along_indicator, lvl) <= 0 {
                    return None;
                }
                let team = *self.team.get(charge.caster)?;
                let from = self.pos(charge.caster)?;
                let radius = self.lv_aoe(owner, &values.arrow_vision, lvl)
                    + self.lv_int(owner, &values.vision_radius_buffer, lvl);
                Some((1..=5).map(move |step| {
                    let offset =
                        |direction| Fixed::from_ratio(i32::from(direction) * 600 * step, 1000);
                    let at = from
                        + Vec2 {
                            x: offset(charge.dir_x_milli),
                            y: offset(charge.dir_y_milli),
                        };
                    (team, clamp_to_map(at), radius)
                }))
            })
            .flatten()
    }
}
