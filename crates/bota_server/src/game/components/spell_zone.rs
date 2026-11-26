//! Generic bounded ground zones, linear waves, and timed-summon tracking for hero spells.

use bota_core::ModifierKind;
use bota_proto::{AbilityId, DamageKind, Fixed, Team, Vec2};

use crate::engine::{Fnv, StateHash, state_hash};
use crate::game::Entity;

/// Hard capacity cap on active generic [`GroundZone`] instances across a match.
pub const MAX_GROUND_ZONES: usize = 128;

/// Hard capacity cap on active generic [`LinearWave`] instances across a match.
pub const MAX_LINEAR_WAVES: usize = 128;

/// Hard capacity cap on distinct targets recorded in a single [`LinearWave::hit`] list.
pub const MAX_LINEAR_WAVE_HITS: usize = 128;

/// Hard capacity cap on active tracked [`TimedSummon`] instances across a match.
pub const MAX_TIMED_SUMMONS: usize = 128;

/// A bounded circular ground zone that ticks periodically for enemy damage, ally healing,
/// modifier application, and optional ground vision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroundZone {
    pub owner: Entity,
    pub team: Team,
    pub ability: AbilityId,
    pub center: Vec2,
    pub radius: i32,
    pub remaining_ticks: u32,
    pub interval_ticks: u16,
    pub next_tick_in: u16,
    pub damage: i32,
    pub damage_kind: DamageKind,
    pub damage_amp_bp: i32,
    pub is_heal: bool,
    pub affect_enemies: bool,
    pub affect_allies: bool,
    pub pierces_bkb: bool,
    pub heroes_only: bool,
    pub modifier: Option<ModifierKind>,
    pub modifier_ticks: u32,
    pub vision_radius: i32,
}

state_hash!(GroundZone {
    owner,
    team,
    ability,
    center,
    radius,
    remaining_ticks,
    interval_ticks,
    next_tick_in,
    damage,
    damage_kind,
    damage_amp_bp,
    is_heal,
    affect_enemies,
    affect_allies,
    pierces_bkb,
    heroes_only,
    modifier,
    modifier_ticks,
    vision_radius
});

/// Match-wide pool of active [`GroundZone`]s. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroundZones(pub Vec<GroundZone>);

impl std::ops::Deref for GroundZones {
    type Target = Vec<GroundZone>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for GroundZones {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl StateHash for GroundZones {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.0.is_empty() {
            fnv.u8(0xd1);
            self.0.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for GroundZones {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self(vec![crate::engine::Specimen::high()])
    }
}

/// A directional linear or expanding-cone wave travelling across the map and hitting each
/// eligible enemy at most once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinearWave {
    pub owner: Entity,
    pub team: Team,
    pub ability: AbilityId,
    pub origin: Vec2,
    pub pos: Vec2,
    pub dir: Vec2,
    pub speed_per_tick: Fixed,
    pub distance_left: Fixed,
    pub start_radius: i32,
    pub end_radius: i32,
    pub total_distance: Fixed,
    pub damage: i32,
    pub damage_kind: DamageKind,
    pub damage_amp_bp: i32,
    pub pierces_bkb: bool,
    pub modifier: Option<ModifierKind>,
    pub modifier_ticks: u32,
    pub stun_ticks: u16,
    pub hit: Vec<Entity>,
    pub shadow_poison_level: Option<u8>,
    pub vision_radius: i32,
}

state_hash!(LinearWave {
    owner,
    team,
    ability,
    origin,
    pos,
    dir,
    speed_per_tick,
    distance_left,
    start_radius,
    end_radius,
    total_distance,
    damage,
    damage_kind,
    damage_amp_bp,
    pierces_bkb,
    modifier,
    modifier_ticks,
    stun_ticks,
    hit
}; 0x6d => { shadow_poison_level: None, vision_radius: 0 });

/// Match-wide pool of active [`LinearWave`]s. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinearWaves(pub Vec<LinearWave>);

impl std::ops::Deref for LinearWaves {
    type Target = Vec<LinearWave>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for LinearWaves {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl StateHash for LinearWaves {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.0.is_empty() {
            fnv.u8(0xd2);
            self.0.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for LinearWaves {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self(vec![crate::engine::Specimen::high()])
    }
}

/// Active hero timed summon or ward tracked for FIFO per-owner caps, hit-count health, and
/// `ResetHero` teardown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimedSummon {
    pub entity: Entity,
    pub owner: Entity,
    pub ability: AbilityId,
    pub fixed_hits: Option<u16>,
    pub explosion_radius: Option<bota_proto::Fixed>,
}

state_hash!(TimedSummon {
    entity,
    owner,
    ability,
    fixed_hits
}; 0xEF => { explosion_radius: None });

/// Match-wide pool of tracked [`TimedSummon`]s. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TimedSummons(pub Vec<TimedSummon>);

impl std::ops::Deref for TimedSummons {
    type Target = Vec<TimedSummon>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for TimedSummons {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl StateHash for TimedSummons {
    fn state_hash(&self, fnv: &mut Fnv) {
        if !self.0.is_empty() {
            fnv.u8(0xd3);
            self.0.state_hash(fnv);
        }
    }
}

#[cfg(test)]
impl crate::engine::Specimen for TimedSummons {
    fn low() -> Self {
        Self::default()
    }

    fn high() -> Self {
        Self(vec![crate::engine::Specimen::high()])
    }
}
