//! Keeper of the Light (`npc_dota_hero_keeper_of_the_light`) abilities:
//! Illuminate / Release, Blinding Light, Chakra Magic, Solar Bind,
//! Will-O-Wisp (Scepter), Spirit Form, and Bright Speed (innate).

use dotaoss_core::{ModFlags, ModifierKind, isqrt64};
use dotaoss_proto::{AbilityId, EffectId, Fixed, Team, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_KOTL_RECORDS: usize = 32;
pub const MAX_KOTL_WISPS: usize = 16;
pub const BLINDING_LIGHT_LANDING_TREE_RADIUS: i32 = 150;

pub const WISP_HYPNOSIS: dotaoss_core::DeltaModifier =
    ModifierKind::state(EffectId::WILL_O_WISP, ModFlags::NONE);

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct IlluminateCharge {
    pub caster: Entity,
    pub side: Team,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub max_ticks: u16,
    pub is_ghost: bool,
    pub heal_pct: u16,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct IlluminateWave {
    pub caster: Entity,
    pub side: Team,
    pub origin: Vec2,
    pub dir_x_milli: i32,
    pub dir_y_milli: i32,
    pub traveled: i32,
    pub max_distance: i32,
    pub speed_per_tick: i32,
    pub radius: i32,
    pub damage: i32,
    pub heal: i32,
    pub vision_radius: i32,
    pub vision_ticks: u32,
    pub struck: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BlindingKnockback {
    pub caster: Entity,
    pub victim: Entity,
    pub remaining: Vec2,
    pub ticks_left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SolarBindTrack {
    pub victim: Entity,
    pub caster: Entity,
    pub last_pos: Vec2,
    pub moved: Fixed,
    pub slow_per_100: i16,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WillOWispBeacon {
    pub caster: Entity,
    pub beacon: Entity,
    pub pos: Vec2,
    pub side: Team,
    pub pulses_left: u8,
    pub on: bool,
    pub phase_ticks: u16,
    pub on_ticks: u16,
    pub off_ticks: u16,
    pub radius: i32,
    pub damage: i32,
    pub pull_step: i32,
    pub targets: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct BrightSpeedTrack {
    pub unit: Entity,
    pub last_pos: Vec2,
    pub moved_accum: Fixed,
}

/// Match-scoped Keeper of the Light runtime state. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x58)]
pub struct KotlState {
    pub charges: Vec<IlluminateCharge>,
    pub waves: Vec<IlluminateWave>,
    pub knockbacks: Vec<BlindingKnockback>,
    pub solar_binds: Vec<SolarBindTrack>,
    pub wisps: Vec<WillOWispBeacon>,
    pub bright_tracks: Vec<BrightSpeedTrack>,
}

#[inline]
pub fn distance(a: Vec2, b: Vec2) -> Fixed {
    Fixed {
        raw: isqrt64(a.distance_squared(b)).min(i64::from(i32::MAX)) as i32,
    }
}

impl World {
    /// Whether `unit` currently has an active Illuminate channel or Spirit Form ghost charging.
    pub fn has_active_illuminate_charge(&self, unit: Entity) -> bool {
        self.kotl.charges.iter().any(|c| c.caster == unit)
    }
    /// Whether `unit` currently has active Spirit Form buff.
    pub fn has_spirit_form(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::SPIRIT_FORM)
    }
    pub fn solar_bind_refusal(&self, caster: Entity) -> Option<dotaoss_proto::RejectReason> {
        use dotaoss_proto::RejectReason;
        if !self.has_spirit_form(caster) {
            return Some(RejectReason::Disabled);
        }
        if self.remaining_charges(caster, AbilityId::SOLAR_BIND) == Some(0) {
            return Some(RejectReason::OnCooldown);
        }
        None
    }
}
