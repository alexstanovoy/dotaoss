//! Tinker (`npc_dota_hero_tinker`) abilities (Dota 7.42): Laser, March of the Machines,
//! Deploy Turrets, Warp Flare (Shard), Keen Conveyance (linked to Rearm), Rearm, and Eureka!
//! (Innate item CDR).

use dotaoss_core::heroes::tinker::TURRET_FIRST_MISSILE_WAIT;
use dotaoss_core::{Scroll, rules};
use dotaoss_proto::{AbilityId as Ab, Fixed, Target, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::tinker::data::{
    TINKER_EUREKA_V, TINKER_KEEN_TELEPORT_V, TINKER_MARCH_OF_THE_MACHINES_V,
};

/// Hard per-owner cap on active March of the Machines spawner zones.
pub const MAX_MARCH_ZONES_PER_OWNER: usize = 6;
pub const MARCH_RATE: usize = TINKER_MARCH_OF_THE_MACHINES_V
    .machines_per_sec
    .first()
    .int() as usize;
pub const MARCH_DISTANCE: Fixed =
    rules::units(TINKER_MARCH_OF_THE_MACHINES_V.distance.first().int());
pub const MARCH_STEP: Fixed = Fixed::from_ratio(
    TINKER_MARCH_OF_THE_MACHINES_V.speed.first().int(),
    rules::TICKS_PER_SECOND as i32,
);
pub const MARCH_FLIGHT_TICKS: usize =
    (MARCH_DISTANCE.raw as usize).div_ceil(MARCH_STEP.raw as usize);
/// Bound the bots concurrently in flight, including waves that overlap after Rearm.
pub const MAX_MARCH_BOTS_PER_OWNER: usize = MAX_MARCH_ZONES_PER_OWNER
    * (MARCH_RATE * MARCH_FLIGHT_TICKS).div_ceil(rules::TICKS_PER_SECOND as usize);
/// Hard per-owner cap on pending Deploy Turrets drops.
pub const MAX_TURRET_DROPS_PER_OWNER: usize = 4;
/// Hard per-owner cap on active deployed Turrets.
pub const MAX_TURRETS_PER_OWNER: usize = 12;
/// Hard per-owner cap on active Turret missiles in flight.
pub const MAX_TURRET_MISSILES_PER_OWNER: usize = 32;
/// Scepter Shrink Ray debuff duration (15s = 450 ticks).
pub const SHRINK_RAY_DURATION_TICKS: u32 = 15 * rules::TICKS_PER_SECOND;
/// Max stacks for Scepter Shrink Ray.
pub const SHRINK_RAY_MAX_STACKS: u16 = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MarchZone {
    pub owner: Entity,
    pub origin: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub ticks_left: u16,
    pub spawn_accum: u16,
    pub level: u8,
    pub scepter: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MarchBot {
    pub owner: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub dist_left: Fixed,
    pub damage: i32,
    /// What the bot touches, and mends with Scepter. As the splash, Build 6997 lets no AoE bonus
    /// widen it: of March's radii only the area its bots set out over is
    /// `affected_by_aoe_increase`.
    pub collision_r: i32,
    pub splash_r: i32,
    pub heal_per_sec: i32,
    pub heal_ticks: u16,
}
#[derive(Clone, Copy)]
pub struct TurretDrop {
    pub owner: Entity,
    pub pos: Vec2,
    pub level: u8,
    pub scepter: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DeployedTurret {
    pub unit: Entity,
    pub owner: Entity,
    pub level: u8,
    pub scepter: bool,
    /// The ticks to its next missile, while it has a target.
    pub wait: u16,
    pub activates_at: u32,
    /// The hero it keeps firing at while that hero stays in its range and in sight.
    pub held: Option<Entity>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TurretMissile {
    pub owner: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: i32,
    pub dist_left: i32,
    pub damage: i32,
    pub splash_pct: i32,
    pub splash_r: i32,
    pub width: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WarpFlare {
    pub origin: Vec2,
    pub range: i32,
    pub level: u8,
    pub damage: i32,
    pub duration: u32,
    pub reflected: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct KeenTeleportChannel {
    pub caster: Entity,
    pub target_unit: Entity,
    pub offset: Option<Vec2>,
}
/// Match-scoped deterministic runtime state for Tinker; emits 0 bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, IdleState, StateHash)]
pub struct TinkerState {
    #[state_hash(ext = 0x51)]
    pub march_zones: Vec<MarchZone>,
    #[state_hash(ext = 0x52)]
    pub march_bots: Vec<MarchBot>,
    #[state_hash(ext = 0x54)]
    pub turrets: Vec<DeployedTurret>,
    #[state_hash(ext = 0x55)]
    pub turret_missiles: Vec<TurretMissile>,
    #[state_hash(ext = 0x56)]
    pub keen_teleports: Vec<KeenTeleportChannel>,
}

// Warp Flare's tracking speed is not declared in its ability values (Dota 7.42a: 1900 u/s).
pub const WARP_FLARE_PROJECTILE_SPEED: i32 = 1900;

pub fn keen_scroll() -> Scroll {
    Scroll {
        min_distance: TINKER_KEEN_TELEPORT_V.minimun_distance.first().int(),
        max_distance: TINKER_KEEN_TELEPORT_V.maximum_distance.first().int(),
        sight_radius: TINKER_KEEN_TELEPORT_V.vision_radius.first().int(),
    }
}

/// The ticks a turret that fires every `interval` waits for its first missile.
pub fn first_missile_wait(interval: u32) -> u16 {
    let (part, whole) = TURRET_FIRST_MISSILE_WAIT;
    (interval * part / whole).clamp(1, u32::from(u16::MAX)) as u16
}

impl World {
    /// Innate — Eureka!: returns item cooldown reduction percentage (0..=60%) scaling with
    /// Intelligence (respects Break and illusions; AD-ready).
    pub fn eureka_item_cdr_pct(&self, entity: Entity) -> i32 {
        if self.carried_level(entity, Ab::EUREKA) == 0
            || !self.passive_active(entity, Ab::EUREKA)
            || self.wears_illusion(entity)
        {
            return 0;
        }
        let int = self
            .stats
            .get(entity)
            .map_or(0, |s| s.attributes.intelligence.to_int().max(0));
        let per = TINKER_EUREKA_V.int_per_one_cdr.first().int().max(1);
        let cap = TINKER_EUREKA_V.max_cdr.first().int().clamp(0, 99);
        (int / per).min(cap)
    }
    pub fn keen_cast_has_destination(&self, caster: Entity, level: u8, target: Target) -> bool {
        let Some((side, _, aim)) =
            self.keen_anchor_and_aim(caster, usize::from(level.saturating_sub(1)), target)
        else {
            return false;
        };
        self.open_landing_known(side, caster, aim).is_some()
    }
    pub fn keen_channel_ticks(&self, caster: Entity, base: u32) -> u32 {
        self.teleport_of(caster)
            .filter(|teleport| teleport.live)
            .map_or(base, |teleport| {
                teleport.lands.saturating_sub(teleport.started)
            })
    }
}
