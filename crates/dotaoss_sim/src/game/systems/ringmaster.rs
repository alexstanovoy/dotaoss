//! Ringmaster (`npc_dota_hero_ringmaster`) abilities: Tame the Beasts (+ Crack),
//! Escape Act, Impalement Arts, Dark Carnival Barker (Souvenirs), Spotlight (Shard),
//! and Wheel of Wonder.

use dotaoss_core::ModifierKind;
use dotaoss_proto::{AbilityId, EffectId, Fixed, Inflictor, Target, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};
use dotaoss_core::heroes::ringmaster::data::RINGMASTER_TAME_THE_BEASTS_V;

pub const MAX_RINGMASTER_CHANNELS: usize = 16;
pub const MAX_ESCAPE_BOXES: usize = 16;
pub const MAX_IMPALEMENT_DAGGERS: usize = 64;
pub const MAX_SPOTLIGHTS: usize = 16;
pub const MAX_WHEELS: usize = 16;
pub const MAX_WHEEL_CONTACTS: usize = 64;
pub const MAX_SPOTLIGHT_CONTACTS: usize = 64;
pub const MAX_RINGMASTER_CHARGES: usize = 32;

pub const SOUVENIR_POOL: [AbilityId; 4] = [
    AbilityId::FUNHOUSE_MIRROR,
    AbilityId::STRONGMAN_TONIC,
    AbilityId::WHOOPEE_CUSHION,
    AbilityId::SUMMON_UNICYCLE,
];

/// Cosine-sine table (in thousandths) for 8 radial Scepter Escape Act daggers.
pub const RADIAL_8_MILLI: [(i32, i32); 8] = [
    (1000, 0),
    (707, 707),
    (0, 1000),
    (-707, 707),
    (-1000, 0),
    (-707, -707),
    (0, -1000),
    (707, -707),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WhipChannel {
    pub caster: Entity,
    pub center: Vec2,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub max_ticks: u16,
    pub cracked: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EscapeBox {
    pub caster: Entity,
    pub target: Entity,
    pub origin: Vec2,
    pub leash_radius: i32,
    pub level: u8,
    pub scepter: bool,
    pub flying: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ImpalementDagger {
    pub caster: Entity,
    pub pos: Vec2,
    pub dir_x_milli: i16,
    pub dir_y_milli: i16,
    pub speed_per_tick: Fixed,
    pub width: i32,
    pub remaining_dist: Fixed,
    pub level: u8,
    pub remaining_hits: u8,
    pub hit: Vec<Entity>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SpotlightZone {
    pub caster: Entity,
    pub origin: Vec2,
    pub center: Vec2,
    pub side: dotaoss_proto::Team,
    pub ticks_left: u16,
    pub age: u16,
    pub contacts: Vec<(Entity, u32)>,
}

#[derive(Clone, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct WheelBeacon {
    pub token: i32,
    pub caster: Entity,
    pub pos: Vec2,
    pub target: Vec2,
    pub speed_per_tick: Fixed,
    pub rolling: bool,
    pub level: u8,
    pub radius: i32,
    pub trap_ticks_left: u16,
    pub detonate_ticks_left: Option<u16>,
    pub aura_timer: u16,
    pub face_progress: Vec<(Entity, u16)>,
    pub mesmerized: Vec<Entity>,
    pub aura_targets: Vec<Entity>,
    pub knocked: Vec<Entity>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct SouvenirTracker {
    pub unit: Entity,
    pub charges: u8,
    pub current: Option<AbilityId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct StrongmanDose {
    pub source: Entity,
    pub target: Entity,
    pub strength: i16,
    pub decay_ticks: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MirrorSplit {
    pub caster: Entity,
    pub land_tick: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct UnicycleRide {
    pub unit: Entity,
    pub grace_ticks_left: u16,
    pub damage_threshold: i32,
    pub base_speed: i32,
    pub mounted_tick: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct PendingWhipCrack {
    pub caster: Entity,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub fear_ticks: u32,
    pub land_tick: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ImpalementSlow {
    pub target: Entity,
    pub until: u32,
}

/// Runtime state for Ringmaster abilities. Contributes zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x5B)]
pub struct RingmasterState {
    pub channels: Vec<WhipChannel>,
    pub pending_cracks: Vec<PendingWhipCrack>,
    pub boxes: Vec<EscapeBox>,
    pub daggers: Vec<ImpalementDagger>,
    pub impalement_slows: Vec<ImpalementSlow>,
    pub spotlights: Vec<SpotlightZone>,
    pub wheels: Vec<WheelBeacon>,
    pub souvenirs: Vec<SouvenirTracker>,
    pub unicycles: Vec<UnicycleRide>,
    pub mirror_splits: Vec<MirrorSplit>,
    pub tonics: Vec<StrongmanDose>,
}

/// The data's `max_multiplier`, which [`whip_damage`]'s table encodes.
pub const WHIP_MAX_MULTIPLIER: i64 =
    RINGMASTER_TAME_THE_BEASTS_V.max_multiplier.first().int() as i64;

/// Tame the Beasts damage after `ratio` (per mille) of the channel: the
/// minimum grown by `max_multiplier^t`.
// 4^t = 2^(2t). Interpolate an integer table at eighths of the channel.
pub fn whip_damage(minimum: i32, ratio: i64) -> i32 {
    const SCALE: [i64; 9] = [1000, 1189, 1414, 1682, 2000, 2378, 2828, 3364, 4000];
    const _: () = assert!(SCALE[8] == WHIP_MAX_MULTIPLIER * SCALE[0]);
    let at = ratio.clamp(0, 1000) * 8;
    let index = (at / 1000).min(7) as usize;
    let factor =
        SCALE[index] + (SCALE[index + 1] - SCALE[index]) * (at - index as i64 * 1000) / 1000;
    (i64::from(minimum) * factor / 1000) as i32
}

pub fn mirror_phase(held: &crate::game::Modifier) -> bool {
    held.kind == ModifierKind::MantaPhase
        && held.inflictor == Some(Inflictor::Ability(AbilityId::FUNHOUSE_MIRROR))
}

pub fn strongman_held(held: &crate::game::Modifier, source: Entity) -> bool {
    held.kind.effect_id() == EffectId::RINGMASTER_STRONGMAN_TONIC && held.source == Some(source)
}

impl World {
    pub fn is_channeling_tame_the_beasts(&self, entity: Entity) -> bool {
        self.ringmaster
            .channels
            .iter()
            .any(|c| c.caster == entity && !c.cracked)
    }
    pub fn is_ringmaster_souvenir(id: AbilityId) -> bool {
        SOUVENIR_POOL.contains(&id)
    }
    pub fn is_escape_boxed(&self, unit: Entity) -> bool {
        self.has_effect(unit, EffectId::RINGMASTER_ESCAPE_ACT)
    }
    pub fn selects_escape_box(&self, target: Target) -> bool {
        matches!(target, Target::Unit(id) if self.of_wire(id).is_some_and(|unit| self.is_escape_boxed(unit)))
    }
    pub fn mesmerized_destination(&self, unit: Entity) -> Option<Vec2> {
        if self.blocks_instant_effect(unit, false) {
            return None;
        }
        let mods = self.modifiers.get(unit)?;
        let token = mods.active().find_map(|held| {
            (matches!(
                held.kind.effect_id(),
                EffectId::RINGMASTER_WHEEL_MESMERIZE | EffectId::RINGMASTER_WHEEL_MESMERIZE_PULL
            ) && !self.disabled(held))
            .then_some(self.modifiers.cached_radius(held))
            .flatten()
        })?;
        let wheel_pos = self
            .ringmaster
            .wheels
            .iter()
            .find(|wheel| wheel.token == token)?
            .pos;
        let stop =
            dotaoss_core::rules::units(dotaoss_core::heroes::ringmaster::WHEEL_STOP_DISTANCE);
        let at = self.pos(unit)?;
        if at.within(wheel_pos, stop) {
            return Some(if at == wheel_pos {
                at
            } else {
                dotaoss_core::point_along(at, wheel_pos, Fixed::ONE)
            });
        }
        // `walk_goal` stops `HERO_BOUND` (24u) short of the goal, so offset the target
        // closer to the wheel by the unit's bound radius to come to rest at `stop`.
        let arrive = self.hull.get(unit).map_or(Fixed::ZERO, |hull| hull.bound);
        let goal_offset = (stop - arrive).max(Fixed::ZERO);
        Some(dotaoss_core::point_along(wheel_pos, at, goal_offset))
    }
    pub fn current_souvenir(&self, unit: Entity) -> Option<AbilityId> {
        self.ringmaster
            .souvenirs
            .iter()
            .find(|held| held.unit == unit)?
            .current
    }
    pub fn is_souvenir_slot(id: AbilityId) -> bool {
        id == AbilityId::EMPTY_SOUVENIR || Self::is_ringmaster_souvenir(id)
    }
    /// The ability the hero script lists in the place of a souvenir slot, whichever souvenir it holds.
    pub fn souvenir_script_ability(id: AbilityId) -> AbilityId {
        if Self::is_souvenir_slot(id) {
            AbilityId::EMPTY_SOUVENIR
        } else {
            id
        }
    }
}
