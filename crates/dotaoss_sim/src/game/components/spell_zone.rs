//! Generic bounded ground zones and timed-summon tracking for hero spells.

use std::num::NonZeroU32;

use dotaoss_proto::{AbilityId, DamageKind, Fixed, Period, Team, Vec2};

use crate::engine::{Fnv, Specimen, StateHash};
use crate::game::Entity;

/// Hard capacity cap on active generic [`GroundZone`] instances across a match.
pub const MAX_GROUND_ZONES: usize = 128;

/// Hard capacity cap on active tracked [`TimedSummon`] instances across a match.
pub const MAX_TIMED_SUMMONS: usize = 128;

/// A bounded circular ground zone that ticks periodically for enemy damage, ally healing,
/// modifier application, and optional ground vision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GroundZone {
    pub owner: Entity,
    pub team: Team,
    pub ability: AbilityId,
    pub center: Vec2,
    pub radius: i32,
    pub remaining_ticks: u32,
    /// The time between two pulses; a zone without one never pulses.
    pub period: Option<Period>,
    pub next_tick_in: u16,
    pub damage: i32,
    pub damage_kind: DamageKind,
    pub is_heal: bool,
    pub affect_enemies: bool,
    pub affect_allies: bool,
    pub pierces_bkb: bool,
    pub heroes_only: bool,
    pub modifier: Option<dotaoss_core::DeltaModifier>,
    pub modifier_ticks: u32,
    pub vision_radius: i32,
    #[state_hash(ext = 0x99)]
    pub true_sight_radius: i32,
    /// Fractional part of a damage beat for zones that settle precise packets.
    #[state_hash(ext = 0x9b)]
    pub damage_fraction: u16,
    #[state_hash(ext = 0x9c)]
    pub water: Option<GroundWater>,
    #[state_hash(ext = 0x9d)]
    pub impact: Option<GroundImpact>,
    #[state_hash(ext = 0x9e)]
    pub fells_trees: bool,
    /// Whether it keeps its modifier on whoever stands in it, as a [`ZoneDef`] says, rather than
    /// lay it with each pulse.
    #[state_hash(ext = 0x9f)]
    pub keeps_modifier: bool,
    /// Unit whose live position this zone follows, when bound to a bearer (e.g. Luna Eclipse).
    #[state_hash(ext = 0xa0)]
    pub host: Option<Entity>,
}

/// What a zone keeps on whoever stands in it.
///
/// A periodic debuff beats on its wearer and by the clock of the instance worn: from the tick the
/// wearer steps in, as the effect's schedule says, once however many such zones overlap there, and
/// on for `linger` ticks after it has left the last of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoneDef {
    pub debuff: dotaoss_core::DeltaModifier,
    pub linger: NonZeroU32,
}

impl GroundZone {
    /// The zone, keeping what `def` says on whoever stands in it.
    #[must_use]
    pub fn keeping(self, def: ZoneDef) -> Self {
        Self {
            period: None,
            modifier: Some(def.debuff),
            modifier_ticks: def.linger.get(),
            keeps_modifier: true,
            ..self
        }
    }

    pub fn with_impact(mut self, now: u32, payload: GroundImpactPayload) -> Self {
        self.impact = Some(GroundImpact {
            land_at: now + self.remaining_ticks,
            payload,
        });
        self
    }

    pub fn new(
        owner: Entity,
        team: Team,
        ability: AbilityId,
        center: Vec2,
        radius: i32,
        remaining_ticks: u32,
    ) -> Self {
        Self {
            owner,
            team,
            ability,
            center,
            radius,
            remaining_ticks,
            period: Some(Period::of_ticks::<1>()),
            next_tick_in: 1,
            damage: 0,
            damage_kind: DamageKind::Magical,
            is_heal: false,
            affect_enemies: false,
            affect_allies: false,
            pierces_bkb: false,
            heroes_only: false,
            modifier: None,
            modifier_ticks: 0,
            vision_radius: 0,
            true_sight_radius: 0,
            damage_fraction: 0,
            water: None,
            impact: None,
            fells_trees: false,
            keeps_modifier: false,
            host: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GroundWater {
    pub radius: Fixed,
    pub expires_at: u32,
}

/// Delayed work carried by a zone, with the first tick when it is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct GroundImpact {
    pub land_at: u32,
    pub payload: GroundImpactPayload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub enum GroundImpactPayload {
    #[state_hash(tag = 0)]
    SplitEarth {
        repeats_left: u8,
        interval: u32,
        radius_increase: i32,
    },
    #[state_hash(tag = 1)]
    Starfall {
        target: Option<Entity>,
        secondary: bool,
    },
    #[state_hash(tag = 2)]
    Turret { level: u8, scepter: bool },
    #[state_hash(tag = 3)]
    Offering { level: u8 },
    #[state_hash(tag = 4)]
    Mad(MadBarrel),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct MadBarrel {
    pub owner: Entity,
    pub unit: Option<Entity>,
    pub pos: Vec2,
    pub shard: bool,
}

/// Active hero timed summon or ward tracked for FIFO per-owner caps, hit-count health, and
/// `ResetHero` teardown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct TimedSummon {
    pub entity: Entity,
    pub owner: Entity,
    pub ability: AbilityId,
    pub fixed_hits: Option<u16>,
    #[state_hash(ext = 0xEF)]
    pub explosion_radius: Option<dotaoss_proto::Fixed>,
    /// The tick a Lycan wolf whose invisibility broke goes invisible again: the fade of Dota's
    /// `modifier_lycan_summon_wolves_invisibility`, which has no modifier of its own.
    #[state_hash(ext = 0xEE)]
    pub invisible_again_at: Option<u32>,
}

/// Match-wide pool of tracked [`TimedSummon`]s. Emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen)]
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
