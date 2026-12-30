//! Clockwerk (`npc_dota_hero_rattletrap`):
//! - Q — Battery Assault (`rattletrap_battery_assault`)
//! - W — Power Cogs (`rattletrap_power_cogs`)
//! - E — Rocket Flare (`rattletrap_rocket_flare`)
//! - D (Scepter) — Overclocking (`rattletrap_overclocking`)
//! - F (Shard) — Jetpack (`rattletrap_jetpack`) + Toggle (`rattletrap_jetpack_toggle`)
//! - R — Hookshot (`rattletrap_hookshot`)
//! - Innate — Armor Power (`rattletrap_armor_power`)

use dotaoss_core::heroes::rattletrap::POWER_COG_UNIT;
use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, Fixed, Team, UnitKind, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{Def, IdleState, World};

pub const COG_COUNT: usize = 8;
pub const MAX_COGS_PER_OWNER: usize = 16;
pub const MAX_ROCKET_FLARES: usize = 128;
pub const OVERCLOCKED_ROCKET_OFFSETS: [u16; 2] = [16_384, 49_152];

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BatteryAssaultState {
    pub unit: Entity,
    pub level: u8,
    pub next_pulse_in: u16,
}
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CogRing {
    pub owner: Entity,
    pub center: Vec2,
    pub radius: i32,
    pub trigger_dist: i32,
    pub damage: i32,
    pub mana_burn: i32,
    pub mana_burn_dmg_pct: i32,
    pub push_len: i32,
    pub push_ticks: u32,
    pub cogs: Vec<Cog>,
    pub level: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Cog {
    pub unit: Entity,
    pub armed: bool,
    pub destination: Option<Vec2>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct RocketImpact {
    pub radius: i32,
    pub damage: i32,
    pub slow_pct: i16,
    pub slow_ticks: u32,
    pub vision_ticks: u32,
    pub flight_vision_radius: i32,
    pub flight_vision_ticks: u32,
    pub flight_vision_interval: u32,
    pub true_sight: bool,
    pub vision_at: u32,
}
#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct HookshotState {
    pub caster: Entity,
    pub team: Team,
    pub speed_per_tick: Fixed,
    pub stun_radius: i32,
    pub stun_ticks: u32,
    pub damage: i32,
    pub latched: Entity,
    pub hit: Vec<Entity>,
    pub pull_until: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct CogShock {
    pub owner: Entity,
    pub victim: Entity,
    pub damage: i32,
    pub mana_burn: i32,
    pub mana_burn_dmg_pct: i32,
}
/// Runtime state for Clockwerk; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x7d)]
pub struct RattletrapState {
    pub battery: Vec<BatteryAssaultState>,
    pub cog_rings: Vec<CogRing>,
    pub cog_shocks: Vec<CogShock>,
    pub hooks: Vec<HookshotState>,
    pub jetpacks: Vec<Jetpack>,
}

/// A Jetpack in use, in the air or switched off, until it runs out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen, StateHash)]
pub struct Jetpack {
    pub unit: Entity,
    pub until: u32,
    pub flying: bool,
}

impl World {
    pub fn is_power_cog(&self, entity: Entity) -> bool {
        self.def
            .get(entity)
            .is_some_and(|Def(d, _)| core::ptr::eq(*d, &POWER_COG_UNIT))
    }
    pub fn jetpack_flying(&self, unit: Entity) -> bool {
        self.has_effect(unit, Ef::JETPACK)
    }
    /// Whether `unit` has a Jetpack to switch on or off.
    pub fn has_jetpack_left(&self, unit: Entity) -> bool {
        self.rattletrap.jetpacks.iter().any(|it| it.unit == unit)
    }
    /// Whether `unit` may eat a Chainmail it holds: Armor Power, and a real Chainmail to eat, its
    /// own or the one a mirrored Meepo clone draws from its main. A copy is no Chainmail.
    pub fn can_consume_chainmail(&self, unit: Entity) -> bool {
        let mirrored =
            self.inventory_role.get(unit) == Some(&crate::game::InventoryRole::CloneMirroredCDs);
        let real = self.physical_inventory(unit)
            || (mirrored
                && self
                    .main_hero_of(unit)
                    .is_some_and(|main| self.physical_inventory(main)));
        self.alive(unit)
            && self.has_ability_or_innate(unit, Ab::ARMOR_POWER)
            && !self.wears_illusion(unit)
            && real
    }
    pub fn owns_power_cog(&self, owner: Entity, unit: Entity) -> bool {
        self.is_power_cog(unit)
            && self
                .timed_summons
                .iter()
                .any(|summon| summon.entity == unit && summon.owner == owner)
    }
    pub fn hookshot_latchable(&self, caster: Entity, target: Entity) -> bool {
        target != caster
            && self.alive(target)
            && self
                .stats
                .get(target)
                .is_some_and(|stats| !stats.out_of_world && !stats.invulnerable)
            && self.kind.get(target).is_some_and(|&kind| {
                !dotaoss_core::kind_def(kind).structure
                    && !matches!(kind, UnitKind::Ward | UnitKind::Courier)
            })
    }
}
