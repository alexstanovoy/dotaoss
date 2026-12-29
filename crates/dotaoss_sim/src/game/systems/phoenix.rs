//! Phoenix (`npc_dota_hero_phoenix`) — Dota 7.42:
//! - Q — Icarus Dive (`phoenix_icarus_dive`) + Stop (`phoenix_icarus_dive_stop`)
//! - W — Fire Spirits (`phoenix_fire_spirits`) + Launch (`phoenix_launch_fire_spirit`)
//! - E — Sun Ray (`phoenix_sun_ray`) + Stop (`phoenix_sun_ray_stop`) + Toggle Move (`phoenix_sun_ray_toggle_move`)
//! - R — Supernova (`phoenix_supernova`, Scepter ally pull + extra hits, Shard Sun Ray during Supernova)
//! - Innate — Dying Light (`phoenix_dying_light`, breakable missing-HP aura)

use dotaoss_proto::{AbilityId as Ab, Angle, EffectId as Ef, Fixed, Vec2};

use crate::engine::{Entity, Fnv, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_DIVE_HITS: usize = 256;
pub const PERCENT_MILLI: i64 = 100_000;
pub const MAX_PHOENIX_DIVES: usize = 16;
pub const MAX_PHOENIX_SPIRIT_BUFFS: usize = 16;
pub const MAX_PHOENIX_SPIRIT_PROJS: usize = 64;
pub const MAX_PHOENIX_RAYS: usize = 16;
pub const MAX_PHOENIX_NOVAS: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq, Specimen)]
pub struct IcarusDiveState {
    pub caster: Entity,
    pub lvl: usize,
    pub origin: Vec2,
    pub axis: Vec2,
    pub perp: Vec2,
    pub elapsed: u16,
    pub total: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
    pub hit: Vec<Entity>,
}

impl StateHash for IcarusDiveState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.origin.state_hash(fnv);
        self.axis.state_hash(fnv);
        self.perp.state_hash(fnv);
        self.elapsed.state_hash(fnv);
        self.total.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
        self.hit.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct FireSpiritBuff {
    pub caster: Entity,
    pub lvl: usize,
    pub charges: u8,
    pub ticks_left: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
}

impl StateHash for FireSpiritBuff {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.charges.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct FireSpiritProjectile {
    pub caster: Entity,
    pub body: Option<Entity>,
    pub lvl: usize,
    pub pos: Vec2,
    pub target: Vec2,
    pub speed_per_tick: Fixed,
}

impl StateHash for FireSpiritProjectile {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        if let Some(body) = self.body {
            0x32u8.state_hash(fnv);
            body.state_hash(fnv);
        }
        (self.lvl as u8).state_hash(fnv);
        self.pos.state_hash(fnv);
        self.target.state_hash(fnv);
        self.speed_per_tick.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct SunRayState {
    pub caster: Entity,
    pub lvl: usize,
    pub facing: Angle,
    pub moving: bool,
    pub moved: bool,
    pub elapsed: u16,
    pub total: u16,
    pub tick_acc: u16,
    pub swapped: bool,
    pub cd_end_tick: u32,
}

impl StateHash for SunRayState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.facing.state_hash(fnv);
        self.moving.state_hash(fnv);
        self.moved.state_hash(fnv);
        self.elapsed.state_hash(fnv);
        self.total.state_hash(fnv);
        self.tick_acc.state_hash(fnv);
        self.swapped.state_hash(fnv);
        self.cd_end_tick.state_hash(fnv);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
pub struct SupernovaState {
    pub caster: Entity,
    pub ally: Option<Entity>,
    pub sun: Entity,
    pub lvl: usize,
    pub ticks_left: u16,
    pub pulse_acc: u16,
    pub pos: Vec2,
    pub dying_light: Option<DyingLightSnapshot>,
    pub killer: Option<Entity>,
    pub mana_restored: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct DyingLightSnapshot {
    pub missing_hp: Fixed,
    pub regen_per_tick: Fixed,
    pub since: u32,
}

impl StateHash for SupernovaState {
    fn state_hash(&self, fnv: &mut Fnv) {
        self.caster.state_hash(fnv);
        self.ally.state_hash(fnv);
        self.sun.state_hash(fnv);
        (self.lvl as u8).state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.pulse_acc.state_hash(fnv);
        self.pos.state_hash(fnv);
        self.dying_light.state_hash(fnv);
        self.killer.state_hash(fnv);
    }
}

/// Match-scoped Phoenix runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x31)]
pub struct PhoenixState {
    pub dives: Vec<IcarusDiveState>,
    pub spirits: Vec<FireSpiritBuff>,
    pub projectiles: Vec<FireSpiritProjectile>,
    pub rays: Vec<SunRayState>,
    pub novas: Vec<SupernovaState>,
    pub supernova_day_until: u32,
}

/// Computes percentages in thousandths of one percent without rounding HP to whole units.
pub fn scale_hp(hp: Fixed, pct_milli: i32, ticks: u32, period: u32) -> Fixed {
    Fixed {
        raw: (i64::from(hp.raw) * i64::from(pct_milli) * i64::from(ticks)
            / (PERCENT_MILLI * i64::from(period))) as i32,
    }
}

/// Whether `modifiers` holds an active Phoenix Sun Ray, which sets move speed to `0` in 7.42a.
pub fn sun_ray_locks_move_speed(modifiers: Option<&crate::game::Modifiers>) -> bool {
    modifiers.is_some_and(|m| m.active().any(|h| h.kind.effect_id() == Ef::SUN_RAY))
}

impl World {
    pub fn is_phoenix_diving(&self, u: Entity) -> bool {
        self.phoenix.dives.iter().any(|d| d.caster == u)
    }
    pub fn is_phoenix_sun_raying(&self, u: Entity) -> bool {
        self.phoenix.rays.iter().any(|r| r.caster == u)
    }
    pub fn supernova_ally_target(&self, caster: Entity, target: Entity) -> bool {
        self.has_scepter(caster)
            && self.alive(target)
            && self.is_non_illusion_hero(target)
            && self.team.get(caster) == self.team.get(target)
            && self.can_see_of(caster, target)
            && !self.is_out_of_world(target)
            && !self.in_duel(target)
            && !self.is_swallowed(target)
            && !self.is_infesting(target)
            && !self.is_cart_passenger(target)
            && !self
                .stats
                .get(target)
                .is_some_and(|stats| stats.invulnerable)
            && (target == caster || !self.blocks_ally_targeting(target))
    }
    pub fn is_supernova_passenger(&self, unit: Entity) -> bool {
        self.phoenix
            .novas
            .iter()
            .any(|nova| nova.caster == unit || nova.ally == Some(unit))
    }
    /// The body seen in the place of a unit hidden inside it: the egg of a Supernova, for the
    /// Phoenix and the ally it holds.
    pub fn stands_in_for(&self, unit: Entity) -> Option<Entity> {
        self.phoenix
            .novas
            .iter()
            .find(|nova| nova.caster == unit || nova.ally == Some(unit))
            .map(|nova| nova.sun)
    }
    pub fn supernova_allows_cast(&self, unit: Entity, ability: Ab) -> bool {
        self.can_cast_sun_ray_in_supernova(unit)
            && matches!(
                ability,
                Ab::SUN_RAY | Ab::SUN_RAY_STOP | Ab::SUN_RAY_TOGGLE_MOVE
            )
    }
    pub fn phoenix_ignores_cast_angle(&self, entity: Entity, id: Ab) -> bool {
        id == Ab::SUPERNOVA && self.has_effect(entity, Ef::SUN_RAY)
    }
}
