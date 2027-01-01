//! What has been put on an entity: what it does, who put it on and with
//! what, how long it holds.

use std::num::NonZeroU32;

use dotaoss_core::heroes::ember_spirit::data::EMBER_SPIRIT_FLAME_GUARD_V;
use dotaoss_core::{
    BarrierKind, Buff, ClockStep, Damage, DeltaModifier, DispelClass, ImmunityPolicy, ItemModifier,
    ModifierKind, NeutralAbility, Rhythm, Soaked, StackPolicy, StatDelta, TickSchedule, item_def,
    rules, spell_effect,
};
use dotaoss_proto::{AbilityId, BarrierView, DamageKind, EffectId, Fixed, Inflictor, Team, Ticks};

use crate::engine::{Entity, SlotBits, Table};
use crate::engine::{Specimen, StateHash};

/// Whether a modifier instance acts as a friendly buff or hostile debuff on its bearer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
#[specimen(low = Friendly, high = Hostile)]
#[state_hash(as_u8)]
pub enum ModifierAllegiance {
    Friendly,
    Hostile,
}

/// Which side of a unit's effects a dispel removes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispel {
    Buffs,
    Debuffs,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispelPower {
    Basic,
    Strong,
}

/// Why one or more modifiers are being removed from an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemovalReason {
    /// Natural timer expiry (`ticks_left` reached 0).
    Expired,
    /// Removed by a basic or strong dispel.
    Dispelled,
    /// Consumed by a gameplay trigger (e.g., Linken's block, invis attack, bubble burst).
    Consumed,
    /// Replaced while an effect is reapplied.
    Replaced,
    /// Explicitly taken off by a system or ability.
    Removed,
    /// The bearer was killed.
    Death,
    /// Full teardown. Skips expiry bursts and combat triggers.
    Teardown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct EchoStompSleep {
    pub wake_damage_left: dotaoss_proto::Fixed,
    pub starts_at: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct PromiseLedger {
    pub healing: i64,
    pub lethal_damage: i64,
    pub nonlethal_damage: i64,
    pub healing_bonus_pct: i32,
    pub attacker: Option<Entity>,
    pub inflictor: Option<Inflictor>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Specimen)]
#[specimen(low = TetherRestoration, high = FalsePromise)]
pub enum ModifierRuntime {
    FalsePromise(PromiseLedger),
    TetherRestoration(Fixed),
    OverchargeRegen(i32),
    FortunesEndPurge,
    FluxInstance(u32),
    AttributeShift(Fixed),
    TimeDilation(crate::game::TimeDilationParams),
    /// Initial frozen hero cooldown stack count carried by Faceless Void's Shard self-buff.
    TimeDilationSelf {
        stacks: u16,
    },
    NightmareWalk {
        direction: dotaoss_proto::Angle,
        speed: Fixed,
    },
    ColdFeetOrigin(dotaoss_proto::Vec2),
    /// Milliseconds Insatiable Hunger takes off its wearer's base attack time.
    AttackTimeCut(u32),
    /// How far past the maximum a grant of temporary mana filled the pool as it came.
    ManaRoom(Fixed),
    /// Strength it gives beyond the tenths its stat change holds.
    Strength(Fixed),
    /// Shared or out-of-modifier barrier pool backing this modifier (`BarrierStore::Pool`).
    BarrierPool(PoolId),
}

impl crate::engine::StateHash for ModifierRuntime {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        match self {
            Self::FalsePromise(ledger) => {
                fnv.u8(0);
                ledger.state_hash(fnv);
            }
            Self::TetherRestoration(amount) => {
                fnv.u8(1);
                amount.state_hash(fnv);
            }
            Self::OverchargeRegen(amount) => {
                fnv.u8(2);
                amount.state_hash(fnv);
            }
            Self::FortunesEndPurge => fnv.u8(3),
            Self::NightmareWalk { direction, speed } => {
                fnv.u8(6);
                direction.state_hash(fnv);
                speed.state_hash(fnv);
            }
            Self::AttributeShift(points) => {
                fnv.u8(5);
                points.state_hash(fnv);
            }
            Self::FluxInstance(id) => {
                fnv.u8(4);
                id.state_hash(fnv);
            }
            Self::TimeDilation(params) => {
                fnv.u8(7);
                params.state_hash(fnv);
            }
            Self::ColdFeetOrigin(pos) => {
                fnv.u8(8);
                pos.state_hash(fnv);
            }
            Self::AttackTimeCut(ms) => {
                fnv.u8(9);
                ms.state_hash(fnv);
            }
            Self::ManaRoom(room) => {
                fnv.u8(10);
                room.state_hash(fnv);
            }
            Self::Strength(points) => {
                fnv.u8(11);
                points.state_hash(fnv);
            }
            Self::BarrierPool(id) => {
                fnv.u8(12);
                id.state_hash(fnv);
            }
            Self::TimeDilationSelf { stacks } => {
                fnv.u8(13);
                stacks.state_hash(fnv);
            }
        }
    }
}

/// Lifecycle flags and the resolved allegiance, packed into a single word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
pub struct ModifierFlags(pub u32);

impl ModifierFlags {
    pub const NONE: Self = Self(0);
    pub const BREAKABLE: Self = Self(1 << 0);
    pub const PIERCES_IMMUNITY: Self = Self(1 << 1);
    pub const FIXED_DURATION: Self = Self(1 << 2);
    pub const REQUIRES_ACTIVE_ITEM: Self = Self(1 << 4);
    pub const DYNAMIC_ALLEGIANCE: Self = Self(1 << 5);
    pub const TICK_SCHEDULE_SHIFT: u32 = 6;
    pub const TICK_SCHEDULE_MASK: u32 = 0b11 << Self::TICK_SCHEDULE_SHIFT;
    pub const LEASHED: Self = Self(1 << 8);
    pub const PAUSES_WHILE_DISRUPTED: Self = Self(1 << 13);
    pub const SECONDARY_CONTROL: Self = Self(1 << 14);
    /// The admission beat of a periodic modifier has already been paid.
    pub const INITIAL_BEAT_PAID: Self = Self(1 << 15);
    /// Forces independent timed stacking (`StackPolicy::Multiple`) without replacing siblings.
    pub const INDEPENDENT_STACK: Self = Self(1 << 17);
    /// Grants a 550 movement speed haste floor while active.
    pub const HASTED: Self = Self(1 << 18);
    /// Applied after this tick's movement pass, so walk resumption holds on its expiry tick.
    pub const APPLIED_AFTER_WALK: Self = Self(1 << 19);
    pub const FRIENDLY: u32 = 1 << 9;
    pub const HOSTILE: u32 = 1 << 10;
    pub const ALLEGIANCE_MASK: u32 = Self::FRIENDLY | Self::HOSTILE;
    // An active effect can outlive its caster and even the caster's entity slot.
    pub const CASTER_TEAM_SHIFT: u32 = 11;
    pub const CASTER_TEAM_MASK: u32 = 0b11 << Self::CASTER_TEAM_SHIFT;

    pub fn caster_team(self) -> Option<Team> {
        if self.0 & (1 << 16) != 0 {
            return Some(Team::Demo);
        }
        match (self.0 & Self::CASTER_TEAM_MASK) >> Self::CASTER_TEAM_SHIFT {
            1 => Some(Team::Radiant),
            2 => Some(Team::Dire),
            3 => Some(Team::Neutral),
            _ => None,
        }
    }

    pub fn set_caster_team(&mut self, team: Team) {
        self.0 &= !(Self::CASTER_TEAM_MASK | (1 << 16));
        self.0 |= if team == Team::Demo {
            1 << 16
        } else {
            ((team as u32) + 1) << Self::CASTER_TEAM_SHIFT
        };
    }

    #[inline]
    pub const fn has(self, flag: Self) -> bool {
        self.0 & flag.0 == flag.0
    }

    #[inline]
    #[must_use]
    pub const fn with(self, flag: Self) -> Self {
        Self(self.0 | flag.0)
    }

    #[inline]
    #[must_use]
    pub const fn with_set(self, flag: Self, on: bool) -> Self {
        if on {
            Self(self.0 | flag.0)
        } else {
            Self(self.0 & !flag.0)
        }
    }

    #[inline]
    pub fn set(&mut self, flag: Self, on: bool) {
        *self = self.with_set(flag, on);
    }

    #[inline]
    pub const fn tick_schedule(self) -> TickSchedule {
        TickSchedule::from_bits(
            ((self.0 & Self::TICK_SCHEDULE_MASK) >> Self::TICK_SCHEDULE_SHIFT) as u8,
        )
    }

    #[inline]
    #[must_use]
    pub const fn with_tick_schedule(self, schedule: TickSchedule) -> Self {
        Self(
            (self.0 & !Self::TICK_SCHEDULE_MASK) | ((schedule as u32) << Self::TICK_SCHEDULE_SHIFT),
        )
    }
}

impl crate::engine::StateHash for ModifierFlags {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        (self.0 as u16).state_hash(fnv);
        if self.0 >> 16 != 0 {
            fnv.u8(0xD6);
            (self.0 >> 16).state_hash(fnv);
        }
    }
}

/// Compact 4-byte `Option<u32>` using `u32::MAX` as the `None` sentinel.
///
/// Intentionally does not implement `PartialOrd`/`Ord` because the `u32::MAX` sentinel would
/// invert `Option<u32>` ordering (making `NONE` sort greater than `Some(_)`). Compare via
/// [`Self::get`] when ordering is needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct OptTicks(pub u32);

impl OptTicks {
    pub const NONE: Self = Self(u32::MAX);

    #[inline]
    pub const fn some(ticks: u32) -> Self {
        Self(if ticks == u32::MAX {
            u32::MAX - 1
        } else {
            ticks
        })
    }

    #[inline]
    pub const fn from_option(opt: Option<u32>) -> Self {
        match opt {
            Some(ticks) => Self::some(ticks),
            None => Self::NONE,
        }
    }

    #[inline]
    pub const fn get(self) -> Option<u32> {
        if self.0 == u32::MAX {
            None
        } else {
            Some(self.0)
        }
    }

    #[inline]
    pub const fn is_some(self) -> bool {
        self.0 != u32::MAX
    }

    #[inline]
    pub const fn is_none(self) -> bool {
        self.0 == u32::MAX
    }

    #[inline]
    pub fn is_some_and(self, f: impl FnOnce(u32) -> bool) -> bool {
        self.get().is_some_and(f)
    }

    #[inline]
    pub fn is_none_or(self, f: impl FnOnce(u32) -> bool) -> bool {
        self.get().is_none_or(f)
    }

    #[inline]
    pub const fn unwrap_or(self, default: u32) -> u32 {
        if self.0 == u32::MAX { default } else { self.0 }
    }

    #[inline]
    pub const fn unwrap_or_default(self) -> u32 {
        self.unwrap_or(0)
    }

    #[inline]
    pub fn expect(self, msg: &str) -> u32 {
        self.get().expect(msg)
    }

    #[inline]
    pub fn map<U>(self, f: impl FnOnce(u32) -> U) -> Option<U> {
        self.get().map(f)
    }

    #[inline]
    pub fn map_or<U>(self, default: U, f: impl FnOnce(u32) -> U) -> U {
        self.get().map_or(default, f)
    }

    #[inline]
    pub const fn zip(self, other: Self) -> Option<(u32, u32)> {
        match (self.get(), other.get()) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => None,
        }
    }
}

impl Default for OptTicks {
    #[inline]
    fn default() -> Self {
        Self::NONE
    }
}

impl From<Option<u32>> for OptTicks {
    #[inline]
    fn from(opt: Option<u32>) -> Self {
        Self::from_option(opt)
    }
}

impl From<OptTicks> for Option<u32> {
    #[inline]
    fn from(ticks: OptTicks) -> Self {
        ticks.get()
    }
}

impl PartialEq<Option<u32>> for OptTicks {
    #[inline]
    fn eq(&self, other: &Option<u32>) -> bool {
        self.get() == *other
    }
}

impl PartialEq<OptTicks> for Option<u32> {
    #[inline]
    fn eq(&self, other: &OptTicks) -> bool {
        *self == other.get()
    }
}

impl crate::engine::StateHash for OptTicks {
    #[inline]
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        self.get().state_hash(fnv);
    }
}

#[cfg(any(test, feature = "testing"))]
impl Specimen for OptTicks {
    fn low() -> Self {
        Self::NONE
    }

    fn high() -> Self {
        Self::some(Specimen::high())
    }
}

/// One modifier on an entity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modifier {
    /// What it does, and how much of it there is.
    pub kind: ModifierKind,
    /// Who put it on: the caster, or the bearer of an innate. Absent for the
    /// world's own.
    pub source: Option<Entity>,
    /// The ability or item it came from. Absent for one that came from
    /// neither, as the Glyph's.
    pub inflictor: Option<Inflictor>,
    /// Ticks before it lifts. Absent for one that does not lift on its own.
    pub ticks_left: OptTicks,
    /// Ticks it was put on for, or last renewed for: set as it is put on.
    pub ticks_total: OptTicks,
    /// Packed lifecycle flags (`BREAKABLE`, `PIERCES_IMMUNITY`, `FIXED_DURATION`,
    /// `REQUIRES_ACTIVE_ITEM`, `DYNAMIC_ALLEGIANCE`, and 2-bit `TickSchedule`).
    pub flags: ModifierFlags,
    /// Subtract this fraction from the whole amount for shields and damage ledgers.
    pub damage_fraction: u16,
    /// Pre-resolved wire [`EffectId`] of `kind`, avoiding repeated 132-arm dispatch.
    pub cached_effect: dotaoss_proto::EffectId,
    pub extra: Option<NonZeroU32>,
}

#[cfg(any(test, feature = "testing"))]
impl Specimen for Modifier {
    fn low() -> Self {
        let kind = ModifierKind::low();
        Self {
            kind,
            source: Specimen::low(),
            inflictor: Specimen::low(),
            ticks_left: Specimen::low(),
            ticks_total: Specimen::low(),
            flags: Specimen::low(),
            damage_fraction: Specimen::low(),
            cached_effect: kind.effect_id(),
            extra: None,
        }
    }

    fn high() -> Self {
        let kind = ModifierKind::high();
        Self {
            kind,
            source: Specimen::high(),
            inflictor: Specimen::high(),
            ticks_left: Specimen::high(),
            ticks_total: Specimen::high(),
            flags: Specimen::high(),
            damage_fraction: Specimen::high(),
            cached_effect: kind.effect_id(),
            extra: None,
        }
    }
}

#[macro_export]
macro_rules! const_assert {
    ($condition:expr) => {
        const _: () = assert!($condition);
    };
}

const_assert!(std::mem::size_of::<Modifier>() <= 56);
const_assert!(std::mem::size_of::<ModifierExtra>() <= 96);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ModifierExtra {
    pub cached_radius: Option<i32>,
    pub move_speed_bp: i32,
    /// Ticks after its application a periodic modifier first beats, when that is not a whole
    /// interval: the beats then fall at that tick and every interval after it.
    pub periodic_first_beat: u16,
    /// Additional flat points of attack speed and movement speed.
    pub attack_speed_flat: Fixed,
    pub move_speed_flat: Fixed,
    /// Additional slow resistance in basis points.
    pub slow_resist_bp: i16,
    /// Additional magic resistance in basis points (positive resists, negative reduces).
    pub magic_resist_bp: i16,
    /// Additional health regeneration per second.
    pub hp_regen: Fixed,
    /// What a damage barrier soaked as it was put on or last renewed, in whole points: the
    /// ceiling of the bar a client draws it against. Zero for any other modifier.
    pub barrier_maximum: i32,
    pub echo_stomp_sleep: Option<EchoStompSleep>,
    pub runtime: Option<ModifierRuntime>,
    /// What the copied cast that laid it bound into the damage it deals.
    pub origin: crate::game::CastOrigin,
    pub buff: Option<NonZeroU32>,
    pub delta: Option<NonZeroU32>,
}

impl ModifierExtra {
    pub const EMPTY: Self = Self {
        cached_radius: None,
        move_speed_bp: 0,
        periodic_first_beat: 0,
        attack_speed_flat: Fixed::ZERO,
        move_speed_flat: Fixed::ZERO,
        slow_resist_bp: 0,
        magic_resist_bp: 0,
        hp_regen: Fixed::ZERO,
        barrier_maximum: 0,
        echo_stomp_sleep: None,
        runtime: None,
        origin: crate::game::CastOrigin::Primary,
        buff: None,
        delta: None,
    };

    /// Where this modifier's barrier capacity is stored (`Held` inline or in a `BarrierPool`).
    #[inline]
    pub fn barrier_store(&self) -> BarrierStore {
        match self.runtime {
            Some(ModifierRuntime::BarrierPool(id)) => BarrierStore::Pool(id),
            _ => BarrierStore::Held,
        }
    }

    #[inline]
    pub fn set_barrier_store(&mut self, store: BarrierStore) {
        match store {
            BarrierStore::Held => {
                if matches!(self.runtime, Some(ModifierRuntime::BarrierPool(_))) {
                    self.runtime = None;
                }
            }
            BarrierStore::Pool(id) => {
                debug_assert!(
                    self.runtime.is_none()
                        || matches!(self.runtime, Some(ModifierRuntime::BarrierPool(_))),
                    "pool-backed barrier modifier cannot overwrite unrelated ModifierRuntime"
                );
                self.runtime = Some(ModifierRuntime::BarrierPool(id));
            }
        }
    }
}

/// Input for the few modifier builders that supply cold state.
pub struct ModifierWithExtra {
    pub modifier: Modifier,
    pub extra: ModifierExtra,
    pub buff: Option<Buff>,
    pub delta: Option<StatDelta>,
}

impl ModifierWithExtra {
    pub fn with_breakable(mut self, on: bool) -> Self {
        self.modifier = self.modifier.with_breakable(on);
        self
    }

    pub fn with_pierces_immunity(mut self, on: bool) -> Self {
        self.modifier = self.modifier.with_pierces_immunity(on);
        self
    }

    pub fn with_independent_stack(mut self, on: bool) -> Self {
        self.modifier = self.modifier.with_independent_stack(on);
        self
    }

    pub fn with_hasted(mut self, on: bool) -> Self {
        self.modifier = self.modifier.with_hasted(on);
        self
    }

    pub fn with_allegiance(mut self, allegiance: ModifierAllegiance) -> Self {
        self.modifier = self.modifier.with_allegiance(allegiance);
        self
    }

    pub fn with_cached_radius(mut self, cached_radius: Option<i32>) -> Self {
        self.extra.cached_radius = cached_radius;
        self
    }

    pub fn with_delta(mut self, delta: StatDelta) -> Self {
        self.delta = Some(delta);
        self
    }

    pub fn with_extra(mut self, mut extra: ModifierExtra) -> Self {
        if extra.barrier_maximum == 0 {
            extra.barrier_maximum = self.extra.barrier_maximum;
        }
        if extra.runtime.is_none() {
            extra.runtime = self.extra.runtime;
        }
        self.extra = extra;
        self
    }

    pub fn with_barrier_store(mut self, store: BarrierStore) -> Self {
        self.extra.set_barrier_store(store);
        self
    }

    pub fn with_damage_fraction(mut self, fraction: u16) -> Self {
        self.modifier = self.modifier.with_damage_fraction(fraction);
        self
    }

    pub fn set_breakable(&mut self, on: bool) {
        self.modifier.set_breakable(on);
    }
}

impl From<Modifier> for ModifierWithExtra {
    fn from(modifier: Modifier) -> Self {
        assert!(
            modifier.extra.is_none(),
            "held Modifier ({:?}) with live payload handle converted via From<Modifier>; copy via ModifierTable::input_from instead",
            modifier.effect_id(),
        );
        let barrier_maximum = kind_barrier(modifier.kind).map_or(0, |(_, whole)| whole);
        Self {
            modifier,
            extra: ModifierExtra {
                barrier_maximum,
                ..ModifierExtra::default()
            },
            buff: None,
            delta: None,
        }
    }
}

#[derive(Clone, Copy)]
pub struct StatBuff {
    pub effect: dotaoss_proto::EffectId,
    pub buff: Buff,
    pub undispellable: bool,
}

impl StatBuff {
    pub fn kind(self) -> ModifierKind {
        ModifierKind::StatBuff {
            effect: self.effect,
            undispellable: self.undispellable,
            slows: self.buff.get(dotaoss_core::Stat::MovePct, 1) < 0
                || self.buff.get(dotaoss_core::Stat::MoveFlat, 1) < 0,
        }
    }

    pub fn modifier(
        self,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
        ticks: Option<u32>,
    ) -> ModifierWithExtra {
        ModifierWithExtra {
            buff: Some(self.buff),
            ..Modifier::new(self.kind(), source, inflictor, ticks).into()
        }
    }
}

/// The ability application helpers accept both ordinary kinds and stat buff templates.
pub trait AbilityModifier {
    fn input(
        self,
        source: Option<Entity>,
        ability: AbilityId,
        ticks: Option<u32>,
    ) -> ModifierWithExtra;
}

impl AbilityModifier for ModifierKind {
    fn input(
        self,
        source: Option<Entity>,
        ability: AbilityId,
        ticks: Option<u32>,
    ) -> ModifierWithExtra {
        assert!(
            !self.carries_delta(),
            "bare delta-carrying ModifierKind ({:?}) passed to AbilityModifier; pass a DeltaModifier, ModifierKind::state, or copy via ModifierTable::input_from",
            self.effect_id(),
        );
        Modifier::new(self, source, Some(Inflictor::Ability(ability)), ticks).into()
    }
}

impl AbilityModifier for StatBuff {
    fn input(
        self,
        source: Option<Entity>,
        ability: AbilityId,
        ticks: Option<u32>,
    ) -> ModifierWithExtra {
        self.modifier(source, Some(Inflictor::Ability(ability)), ticks)
    }
}

impl AbilityModifier for DeltaModifier {
    fn input(
        self,
        source: Option<Entity>,
        ability: AbilityId,
        ticks: Option<u32>,
    ) -> ModifierWithExtra {
        Modifier::from_delta(self, source, Some(Inflictor::Ability(ability)), ticks)
    }
}

impl Modifier {
    #[inline]
    pub const fn is_breakable(&self) -> bool {
        self.flags.has(ModifierFlags::BREAKABLE)
    }

    #[inline]
    pub const fn pierces_immunity(&self) -> bool {
        self.flags.has(ModifierFlags::PIERCES_IMMUNITY)
    }

    #[inline]
    pub const fn fixed_duration(&self) -> bool {
        self.flags.has(ModifierFlags::FIXED_DURATION)
    }

    #[inline]
    pub const fn requires_active_item(&self) -> bool {
        self.flags.has(ModifierFlags::REQUIRES_ACTIVE_ITEM)
    }

    #[inline]
    pub const fn dynamic_allegiance(&self) -> bool {
        self.flags.has(ModifierFlags::DYNAMIC_ALLEGIANCE)
    }

    #[inline]
    pub const fn tick_schedule(&self) -> TickSchedule {
        self.flags.tick_schedule()
    }

    #[inline]
    pub const fn is_leashed(&self) -> bool {
        self.flags.has(ModifierFlags::LEASHED)
    }

    #[inline]
    #[must_use]
    pub const fn with_breakable(mut self, on: bool) -> Self {
        self.flags = self.flags.with_set(ModifierFlags::BREAKABLE, on);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_pierces_immunity(mut self, on: bool) -> Self {
        self.flags = self.flags.with_set(ModifierFlags::PIERCES_IMMUNITY, on);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_independent_stack(mut self, on: bool) -> Self {
        self.flags = self.flags.with_set(ModifierFlags::INDEPENDENT_STACK, on);
        self
    }

    #[inline]
    #[must_use]
    pub const fn with_hasted(mut self, on: bool) -> Self {
        self.flags = self.flags.with_set(ModifierFlags::HASTED, on);
        self
    }

    #[inline]
    pub fn set_breakable(&mut self, on: bool) {
        self.flags.set(ModifierFlags::BREAKABLE, on);
    }

    #[inline]
    pub fn set_pierces_immunity(&mut self, on: bool) {
        self.flags.set(ModifierFlags::PIERCES_IMMUNITY, on);
    }

    pub fn explicit_allegiance(&self) -> Option<ModifierAllegiance> {
        match self.flags.0 & ModifierFlags::ALLEGIANCE_MASK {
            ModifierFlags::FRIENDLY => Some(ModifierAllegiance::Friendly),
            ModifierFlags::HOSTILE => Some(ModifierAllegiance::Hostile),
            _ => None,
        }
    }

    pub fn with_allegiance(mut self, allegiance: ModifierAllegiance) -> Self {
        let flag = match allegiance {
            ModifierAllegiance::Friendly => ModifierFlags::FRIENDLY,
            ModifierAllegiance::Hostile => ModifierFlags::HOSTILE,
        };
        self.flags.0 = (self.flags.0 & !ModifierFlags::ALLEGIANCE_MASK) | flag;
        self
    }

    pub fn with_cached_radius(self, cached_radius: Option<i32>) -> ModifierWithExtra {
        self.with_extra(ModifierExtra {
            cached_radius,
            ..Default::default()
        })
    }

    pub fn with_extra(self, mut extra: ModifierExtra) -> ModifierWithExtra {
        assert!(
            self.extra.is_none(),
            "held Modifier ({:?}) with live payload handle passed to Modifier::with_extra; copy via ModifierTable::input_from instead",
            self.effect_id(),
        );
        if extra.barrier_maximum == 0 {
            extra.barrier_maximum = kind_barrier(self.kind).map_or(0, |(_, whole)| whole);
        }
        ModifierWithExtra {
            modifier: self,
            extra,
            buff: None,
            delta: None,
        }
    }

    #[inline]
    pub fn effect_id(&self) -> dotaoss_proto::EffectId {
        debug_assert_eq!(
            self.cached_effect,
            self.kind.effect_id(),
            "Modifier cached_effect out of sync with kind"
        );
        self.cached_effect
    }

    /// Replaces `self.kind` and keeps the cached [`EffectId`](dotaoss_proto::EffectId) in sync.
    #[inline]
    pub fn set_kind(&mut self, kind: ModifierKind) {
        self.kind = kind;
        self.cached_effect = kind.effect_id();
    }

    #[inline]
    pub fn held_states(&self) -> dotaoss_core::State {
        self.kind.held_states_with_effect(self.effect_id())
    }

    #[inline]
    pub fn cleared_states(&self) -> dotaoss_core::State {
        self.kind.cleared_states_with_effect(self.effect_id())
    }

    #[inline]
    pub fn holding(&self) -> dotaoss_core::Holding {
        self.kind.holding_with_effect(self.effect_id())
    }

    pub fn allegiance(&self) -> ModifierAllegiance {
        self.explicit_allegiance().unwrap_or_else(|| {
            if modifier_is_harmful_with_effect(self.kind, self.effect_id()) {
                ModifierAllegiance::Hostile
            } else {
                ModifierAllegiance::Friendly
            }
        })
    }

    pub fn is_hostile(&self) -> bool {
        self.allegiance() == ModifierAllegiance::Hostile
    }

    /// What tells one instance from another: the effect, who laid it and with what.
    pub fn identity(&self) -> (dotaoss_proto::EffectId, Option<Entity>, Option<Inflictor>) {
        (self.effect_id(), self.source, self.inflictor)
    }

    /// Whether this is the instance that `other`, admitted this tick, became as it was stored.
    pub fn is_as_admitted(&self, other: &Self) -> bool {
        self.kind == other.kind && self.identity() == other.identity()
    }

    /// The tick it counts its beats from, if it beats.
    pub fn beats_from(&self) -> Option<u32> {
        match self.kind {
            ModifierKind::Periodic { since, .. }
            | ModifierKind::SoulDamage { since, .. }
            | ModifierKind::BattleHunger { since, .. } => Some(since),
            _ => None,
        }
    }

    /// Whether debuff immunity on its wearer holds it off: it does what hurts its wearer, and what
    /// the effect's row has held off on friend and foe alike.
    pub fn yields_to_immunity(&self) -> bool {
        !self.pierces_immunity()
            && (self.is_hostile()
                || dotaoss_core::effect_def(self.effect_id())
                    .is_some_and(|row| row.immunity == ImmunityPolicy::HeldOff))
    }

    /// Whether its effect's row has debuff immunity hold it off, though what laid it may pierce.
    pub fn is_held_off_by_its_row(&self) -> bool {
        self.is_hostile()
            && !self.pierces_immunity()
            && dotaoss_core::effect_def(self.effect_id())
                .is_some_and(|row| row.immunity == ImmunityPolicy::HeldOff)
    }

    /// Whether debuff immunity keeps its wearer out of the states it holds.
    pub fn states_yield_to_immunity(&self) -> bool {
        self.yields_to_immunity()
            || (self.is_hostile()
                && dotaoss_core::effect_def(self.effect_id())
                    .is_some_and(|row| row.immunity == ImmunityPolicy::StatesHeldOff))
    }

    /// Whether it holds on for longer than `other`.
    pub fn outlasts(&self, other: &Self) -> bool {
        match (self.ticks_left.get(), other.ticks_left.get()) {
            (Some(mine), Some(theirs)) => mine > theirs,
            (None, Some(_)) => true,
            (_, None) => false,
        }
    }

    /// Whether a dispel of `power` takes it off: as its effect's row says, or the item template
    /// that laid it, unless this one instance is made to withstand every dispel.
    pub fn taken_by(&self, power: DispelPower) -> bool {
        if self.kind.undispellable() {
            return false;
        }
        let class = dotaoss_core::effect_def(self.effect_id())
            .map_or(DispelClass::Never, dotaoss_core::EffectDef::dispel_class);
        match class {
            DispelClass::Basic => true,
            DispelClass::Strong if power == DispelPower::Strong => true,
            DispelClass::Strong | DispelClass::Never => {
                checked_item_modifier(self.kind).is_some_and(|template| template.basic_dispel)
            }
        }
    }

    /// Duration changes that affect stats before the modifier expires.
    pub fn clock_affects_stats(&self) -> bool {
        crate::game::StatCurve::of(self).changes_this_tick(self)
            || matches!(
                self.kind,
                ModifierKind::PurgeSlow { .. }
                    | ModifierKind::SuppressBuff { .. }
                    | ModifierKind::RuneInvisibility
                    | ModifierKind::ShadowStrike { .. }
                    | ModifierKind::BloodslingerDebuff { .. }
                    | ModifierKind::ViperStrike { .. }
                    | ModifierKind::StatMod {
                        effect: dotaoss_proto::EffectId::TIME_DILATION_SELFBUFF
                            | dotaoss_proto::EffectId::FIREFLY,
                        ..
                    }
            )
            || checked_item_modifier(self.kind).is_some_and(|t| {
                t.unslowable_ticks > 0
                    && self
                        .ticks_total
                        .zip(self.ticks_left)
                        .is_some_and(|(total, left)| {
                            total.saturating_sub(left) == t.unslowable_ticks
                        })
            })
    }

    /// Whether stats go by how long it has run or has left.
    fn clock_is_a_stat_input(&self) -> bool {
        crate::game::StatCurve::of(self).depends_on_elapsed() || self.clock_affects_stats()
    }

    /// Whether the stats of its wearer go by who laid it: what its effect's row says, the side it shows its wearer to,
    /// the learning of a Wraith King whose skeleton wears it, and the rank of an item's buff among its family.
    fn stats_read_its_source(&self) -> bool {
        matches!(
            self.kind,
            ModifierKind::BoneGuardSummon { .. } | ModifierKind::ItemBuff { .. }
        ) || dotaoss_core::effect_def(self.effect_id())
            .is_some_and(|row| row.stats_read_source || row.true_sight_target)
    }

    /// Applies an explicit [`ClockStep`] (`Set`, `Refresh`, `Extend`, `Hold`) to this modifier's
    /// remaining and total tick counters.
    pub fn step_clock(&mut self, step: ClockStep) {
        let (left, total) = step.advance(
            self.ticks_left.get().map(Ticks::new),
            self.ticks_total.get().map(Ticks::new),
        );
        self.ticks_left = OptTicks::from_option(left.map(Ticks::count));
        self.ticks_total = OptTicks::from_option(total.map(Ticks::count));
    }

    /// Gives a timed modifier `ticks` more time, and its full length as many:
    /// the time it has already run stays what it was, and its time left never
    /// outgrows the length a view reports.
    pub fn prolong(&mut self, ticks: u32) {
        self.step_clock(ClockStep::Extend(Ticks::new(ticks)));
    }

    /// Holds a timed modifier's countdown for one tick without growing `ticks_total`.
    pub fn pause_tick(&mut self) {
        if let Some(left) = self.ticks_left.get() {
            self.ticks_left = OptTicks::from_option(Some(left.saturating_add(1)));
        }
    }

    /// Sets a timed modifier's reported full duration (`ticks_total`), never below the time left,
    /// which stays.
    pub fn set_ticks_total(&mut self, total: u32) {
        if let Some(left) = self.ticks_left.get() {
            self.ticks_total = OptTicks::some(total.max(left));
        }
    }

    /// [`set_ticks_total`](Self::set_ticks_total) on a modifier not laid yet.
    #[must_use]
    pub fn with_ticks_total(mut self, total: u32) -> Self {
        self.set_ticks_total(total);
        self
    }

    /// Raises a timed modifier's time left to at least `ticks`, as [`prolong`](Self::prolong) does.
    pub fn prolong_to(&mut self, ticks: u32) {
        if let Some(left) = self.ticks_left.get()
            && left < ticks
        {
            self.prolong(ticks - left);
        }
    }

    pub fn from_delta(
        dm: DeltaModifier,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
        ticks_left: Option<u32>,
    ) -> ModifierWithExtra {
        ModifierWithExtra {
            delta: (dm.delta != StatDelta::ZERO).then_some(dm.delta),
            ..Self::new_raw(dm.kind, source, inflictor, ticks_left).into()
        }
    }

    pub fn new(
        kind: ModifierKind,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
        ticks_left: Option<u32>,
    ) -> Modifier {
        assert!(
            !kind.carries_delta(),
            "bare delta-carrying ModifierKind ({:?}) passed to Modifier::new; use Modifier::from_delta with a DeltaModifier or ModifierKind::state",
            kind.effect_id(),
        );
        Self::new_raw(kind, source, inflictor, ticks_left)
    }

    pub fn new_raw(
        kind: ModifierKind,
        source: Option<Entity>,
        inflictor: Option<Inflictor>,
        ticks_left: Option<u32>,
    ) -> Modifier {
        let cached_effect = kind.effect_id();
        let item_mod = checked_item_modifier(kind);
        let mut flags = ModifierFlags::NONE;
        if let Some(def) = dotaoss_core::effect_def(cached_effect) {
            flags = flags.with_tick_schedule(def.tick_schedule);
            flags.set(
                ModifierFlags::FIXED_DURATION,
                def.resist == dotaoss_core::Resist::Fixed,
            );
            flags.set(ModifierFlags::DYNAMIC_ALLEGIANCE, def.dynamic_allegiance);
        }
        if let Some(t) = item_mod {
            if t.fixed_duration {
                flags = flags.with(ModifierFlags::FIXED_DURATION);
            }
            if t.requires_active_item {
                flags = flags.with(ModifierFlags::REQUIRES_ACTIVE_ITEM);
            }
        }
        flags.set(
            ModifierFlags::PIERCES_IMMUNITY,
            default_pierces_immunity(kind, cached_effect, inflictor, item_mod),
        );
        flags.set(ModifierFlags::LEASHED, kind_leashes(kind, cached_effect));
        let ticks_left = OptTicks::from_option(ticks_left);
        Modifier {
            kind,
            source,
            inflictor,
            ticks_left,
            ticks_total: ticks_left,
            flags,
            damage_fraction: 0,
            cached_effect,
            extra: None,
        }
    }

    /// The damage barrier this modifier holds directly and the whole points it still soaks.
    /// Pool-backed barriers are read through [`ModifierTable::barriers`].
    pub fn barrier(&self) -> Option<(BarrierKind, i32)> {
        kind_barrier(self.kind)
    }
}

/// The barrier `kind` is, with the whole points it soaks now.
pub fn kind_barrier(kind: ModifierKind) -> Option<(BarrierKind, i32)> {
    match kind {
        ModifierKind::Barrier {
            kind, remaining, ..
        } => Some((kind, remaining)),
        ModifierKind::RuneShield { left } | ModifierKind::ConsecratedBarrier { left, .. } => {
            Some((BarrierKind::All, left))
        }
        ModifierKind::ItemInvis {
            magic_barrier_left, ..
        } => Some((BarrierKind::Magical, magic_barrier_left)),
        ModifierKind::ItemBuff { amount, .. } => {
            let barrier = checked_item_modifier(kind)?.barrier?;
            let tier = match barrier.kind {
                dotaoss_proto::DamageKind::Physical => BarrierKind::Physical,
                dotaoss_proto::DamageKind::Magical => BarrierKind::Magical,
                dotaoss_proto::DamageKind::Pure => BarrierKind::All,
            };
            Some((tier, amount))
        }
        ModifierKind::Spell {
            ability, amount, ..
        } if crate::game::is_bubble(ability) => Some((BarrierKind::Magical, i32::from(amount))),
        _ => None,
    }
}

pub fn checked_item_modifier(kind: ModifierKind) -> Option<ItemModifier> {
    let ModifierKind::ItemBuff { item, index, .. } = kind else {
        return None;
    };
    item_def(item)?.modifiers.get(usize::from(index)).copied()
}

/// Whether an entity's modifier list currently grants Debuff Immunity (BKB, Lion Mana Drain Shard, etc.).
#[inline]
pub fn has_debuff_immunity(on_it: &Modifiers) -> bool {
    on_it.state_cache().debuff_immune
}

/// Uncached reference computation of debuff immunity, used for debug equivalence checks.
#[cfg(any(debug_assertions, test))]
pub fn compute_debuff_immunity_uncached(on_it: &Modifiers) -> bool {
    on_it.active().any(|h| {
        h.kind
            .held_states()
            .contains(dotaoss_core::State::DEBUFF_IMMUNE)
            || matches!(
                h.kind,
                ModifierKind::SpellImmunity | ModifierKind::ManaDrainImmunity { .. }
            )
            || checked_item_modifier(h.kind).is_some_and(|t| t.debuff_immune)
    })
}

/// Whether a working modifier disables the unit's passives.
#[inline]
pub fn has_break(on_it: &Modifiers) -> bool {
    let cached = on_it
        .state_cache()
        .held
        .contains(dotaoss_core::State::BROKEN);
    #[cfg(debug_assertions)]
    {
        let expected = break_with_immunity(on_it, compute_debuff_immunity_uncached(on_it));
        debug_assert_eq!(cached, expected, "cached has_break diverged");
    }
    cached
}

pub fn break_with_immunity(on_it: &Modifiers, immune: bool) -> bool {
    on_it
        .working(immune)
        .any(|held| held.held_states().contains(dotaoss_core::State::BROKEN))
}

#[inline]
pub fn modifier_is_harmful_with_effect(
    kind: ModifierKind,
    effect: dotaoss_proto::EffectId,
) -> bool {
    match kind {
        ModifierKind::Periodic {
            effect: dotaoss_proto::EffectId::SHADOW_WORD,
            is_heal,
            ..
        } => !is_heal,
        ModifierKind::Stacks {
            effect: dotaoss_proto::EffectId::INNATE_WEAVE_ARMOR,
            harmful,
            ..
        } => harmful,
        _ => dotaoss_core::effect_def(effect).is_some_and(|def| def.harmful),
    }
}

pub fn modifier_is_harmful(kind: ModifierKind) -> bool {
    modifier_is_harmful_with_effect(kind, kind.effect_id())
}

pub fn kind_leashes(kind: ModifierKind, effect: dotaoss_proto::EffectId) -> bool {
    kind.held_states_with_effect(effect)
        .contains(dotaoss_core::State::LEASHED)
        || matches!(
            kind,
            ModifierKind::PounceLeash { .. }
                | ModifierKind::ColdFeet { leashed: true, .. }
                | ModifierKind::DeadInTheWater { .. }
        )
}

pub fn inflictor_pierces_immunity(inflictor: Option<dotaoss_proto::Inflictor>) -> bool {
    match inflictor {
        Some(dotaoss_proto::Inflictor::Ability(ab)) => {
            dotaoss_core::ability_def(ab).is_some_and(|d| d.pierces != dotaoss_core::Pierces::No)
        }
        Some(dotaoss_proto::Inflictor::Item(item)) => {
            dotaoss_core::item_def(item).is_some_and(|def| {
                matches!(
                    def.effect,
                    dotaoss_core::UseSpec::TargetEffect(dotaoss_core::TargetEffectSpec {
                        pierces_immunity: true,
                        ..
                    }) | dotaoss_core::UseSpec::AreaEffect(dotaoss_core::AreaEffectSpec {
                        pierces_immunity: true,
                        ..
                    })
                ) || def
                    .carried
                    .strikes
                    .iter()
                    .any(|s| matches!(s, dotaoss_core::Strike::Bash { .. }))
            })
        }
        Some(dotaoss_proto::Inflictor::MapRule(_)) | None => false,
    }
}

/// Whether an instance works through debuff immunity unless whoever lays it says otherwise: as the
/// effect's row says, and where the row leaves it to the inflictor, as the ability or item does.
pub fn default_pierces_immunity(
    kind: ModifierKind,
    effect: dotaoss_proto::EffectId,
    inflictor: Option<dotaoss_proto::Inflictor>,
    item_mod: Option<ItemModifier>,
) -> bool {
    match dotaoss_core::effect_def(effect).map(|row| row.immunity) {
        Some(ImmunityPolicy::Pierces | ImmunityPolicy::StatesHeldOff) => return true,
        Some(ImmunityPolicy::HeldOff) => return false,
        Some(ImmunityPolicy::AsInflictor) | None => {}
    }
    match kind {
        ModifierKind::ItemBuff { .. } => item_mod.is_some_and(|t| t.pierces_immunity),
        ModifierKind::Laid { item, .. } => dotaoss_core::item_def(item)
            .and_then(|d| d.on_attack)
            .is_some_and(|l| l.pierces_immunity),
        // The Shard's Ensnare, which also breaks, is the one that holds the debuff immune.
        ModifierKind::StatMod {
            effect: dotaoss_proto::EffectId::ENSNARE,
            flags,
            ..
        } if flags.has(dotaoss_core::ModFlags::BROKEN) => true,
        ModifierKind::Spell { ability, .. } => dotaoss_core::ability_def(ability.id())
            .is_some_and(|d| d.pierces != dotaoss_core::Pierces::No),
        ModifierKind::Marker { .. }
        | ModifierKind::Control { .. }
        | ModifierKind::AstralStepMark { .. }
        | ModifierKind::StatMod { .. }
        | ModifierKind::Periodic { .. }
        | ModifierKind::Stacks { .. }
        | ModifierKind::Counter { .. }
        | ModifierKind::Track { .. } => inflictor_pierces_immunity(inflictor),
        // Whoever lays one of the other kinds says that it pierces.
        _ => false,
    }
}

/// Whether `held` is a non-piercing harmful debuff currently suppressed (dormant) by
/// Dota 7.33+ Debuff Immunity. Its timer and Magical DoT ticks still run, and any
/// remaining duration takes effect immediately when Debuff Immunity expires.
#[inline]
pub fn modifier_suppressed_by_immunity(held: &Modifier, spell_immune: bool) -> bool {
    spell_immune && held.yields_to_immunity()
}

/// Whether a modifier is disabled: a breakable aura put it on, and a Break
/// holds on its source (not suppressed by Debuff Immunity). It stays on and
/// does nothing until the break lifts, as Dota's: "The aura itself continues
/// to place its buff or debuff on units, but when Break is applied on the
/// source of the aura, the buff or debuff is disabled for the duration"
/// (Liquipedia, Break).
pub fn disabled_in(modifiers: &Table<Modifiers>, held: &Modifier) -> bool {
    held.is_breakable()
        && held
            .source
            .is_some_and(|source| modifiers.get(source).is_some_and(has_break))
}

pub fn stack_policy(kind: ModifierKind, effect: dotaoss_proto::EffectId) -> StackPolicy {
    if let ModifierKind::BattleHunger {
        stacks_independently: true,
        ..
    } = kind
    {
        return StackPolicy::Multiple;
    }
    let row = dotaoss_core::effect_def(effect).map(dotaoss_core::EffectDef::row);
    if let (ModifierKind::StatMod { stackable, .. }, Some(row)) = (kind, row) {
        debug_assert_eq!(
            stackable,
            row.stack == StackPolicy::Multiple,
            "StatMod stackable flag disagrees with EffectRow stack policy for {effect:?}"
        );
        return row.stack;
    }
    row.map_or(StackPolicy::Replace, |row| row.stack)
}

/// Whether two laid item modifiers share one buff slot and replace each other instead of stacking.
pub fn laid_replaces(had: dotaoss_proto::EffectId, incoming: dotaoss_proto::EffectId) -> bool {
    had == incoming
}

/// Whether putting `fresh` on takes `held` off, driven by declarative [`StackPolicy`]
/// plus a small set of identity predicates where multiple variants or keys share a kind.
pub fn replaces_instance(
    fresh: &Modifier,
    held: &Modifier,
    fresh_runtime: Option<ModifierRuntime>,
    runtime: &impl Fn(&Modifier) -> Option<ModifierRuntime>,
) -> bool {
    let same_kind = held.kind.same_kind(fresh.kind);
    if !same_kind
        || fresh.flags.has(ModifierFlags::INDEPENDENT_STACK)
        || held.flags.has(ModifierFlags::INDEPENDENT_STACK)
    {
        return false;
    }
    if let (
        ModifierKind::ItemBuff {
            item: had_item,
            index: had_index,
            ..
        },
        ModifierKind::ItemBuff { item, index, .. },
    ) = (held.kind, fresh.kind)
    {
        let fresh_family = checked_item_modifier(fresh.kind).and_then(|t| t.lockout_family);
        let held_family = checked_item_modifier(held.kind).and_then(|t| t.lockout_family);
        if fresh_family.is_some() && fresh_family == held_family {
            return true;
        }
        let same_origin = (had_item == item && had_index == index)
            || (!dotaoss_core::is_neutral_item(had_item) && !dotaoss_core::is_neutral_item(item));
        if !same_origin {
            return false;
        }
    }
    let effect = fresh.effect_id();
    if effect == dotaoss_proto::EffectId::FLUX_DEBUFF && held.effect_id() == effect {
        return held.source == fresh.source && runtime(held) == fresh_runtime;
    }
    let same_identity = match (held.kind, fresh.kind) {
        // Keep unlanded Earth Spike knock-ups independent so overlapping casts both deal damage.
        (ModifierKind::EarthSpikeStun { damage, .. }, ModifierKind::EarthSpikeStun { .. }) => {
            return damage == 0;
        }
        // Keep unlanded spike knock-ups independent so overlapping waves both deal damage.
        (
            ModifierKind::SpikeStun {
                effect: old_effect,
                damage,
                ..
            },
            ModifierKind::SpikeStun { effect, .. },
        ) if old_effect == effect => {
            return damage == 0;
        }
        (
            ModifierKind::GlaivesTransfer {
                partner: old_partner,
                expires_at: old_expiry,
                ..
            },
            ModifierKind::GlaivesTransfer {
                partner,
                expires_at,
                ..
            },
        ) => {
            return old_partner == partner
                && old_expiry == expires_at
                && held.effect_id() == effect;
        }
        (
            ModifierKind::Periodic {
                effect: dotaoss_proto::EffectId::ARCANE_CURSE,
                ..
            },
            ModifierKind::Periodic {
                effect: dotaoss_proto::EffectId::ARCANE_CURSE,
                ..
            },
        ) => return held.inflictor == fresh.inflictor,
        (ModifierKind::Shadowraze { .. }, ModifierKind::Shadowraze { .. }) => {
            return held.ticks_left == Some(0) || held.source == fresh.source;
        }
        (ModifierKind::Journey { ability: had, .. }, ModifierKind::Journey { ability, .. })
        | (
            ModifierKind::DelayedSpell { ability: had, .. },
            ModifierKind::DelayedSpell { ability, .. },
        )
        | (
            ModifierKind::AuraEmitter { ability: had, .. },
            ModifierKind::AuraEmitter { ability, .. },
        ) => return had == ability,
        (ModifierKind::Laid { .. }, ModifierKind::Laid { .. })
        | (ModifierKind::LaidMagicResist { .. }, ModifierKind::LaidMagicResist { .. }) => {
            return laid_replaces(held.effect_id(), effect);
        }
        (ModifierKind::Spell { ability: had, .. }, ModifierKind::Spell { ability, .. }) => {
            spell_effect(had) == spell_effect(ability)
        }
        (
            ModifierKind::Control {
                control: had,
                effect: had_effect,
            },
            ModifierKind::Control { control, effect },
        ) => had == control && had_effect == effect,
        _ => held.effect_id() == effect,
    };
    if !same_identity {
        return false;
    }
    match stack_policy(fresh.kind, effect) {
        StackPolicy::Multiple => false,
        StackPolicy::PerSource => held.source == fresh.source,
        StackPolicy::PerInflictor => held.identity() == fresh.identity() && !held.outlasts(fresh),
        StackPolicy::Replace | StackPolicy::LockoutFamily(_) => true,
    }
}

/// Decoded snapshot of an entity's derived modifier state cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachedModState {
    pub held: dotaoss_core::State,
    pub cleared: dotaoss_core::State,
    pub debuff_immune: bool,
    pub has_taunt: bool,
    pub has_wearer_only_stun: bool,
    /// Whether anything on the wearer may have a say in where it goes: a fear, a taunt, or an effect whose row
    /// [steers its movement](dotaoss_core::EffectDef::steers_movement), suppressed or not.
    pub steered: bool,
}

/// Single-word dirty-tracked cache for an entity's active modifier states and debuff immunity.
/// Always cleared to `0` (dirty) before any mutable access to [`Modifiers`].
#[derive(Debug, Default)]
pub struct ModStateCache(pub std::sync::atomic::AtomicU64);

const _: () = assert!(dotaoss_core::State::BIT_COUNT == 23);
pub const STATE_MASK: u64 = (1u64 << dotaoss_core::State::BIT_COUNT) - 1;
pub const CLEARED_SHIFT: u32 = dotaoss_core::State::BIT_COUNT;
pub const DEBUFF_IMMUNE_BIT: u64 = 1u64 << (2 * dotaoss_core::State::BIT_COUNT);
pub const HAS_TAUNT_BIT: u64 = 1u64 << (2 * dotaoss_core::State::BIT_COUNT + 1);
pub const HAS_WEARER_ONLY_STUN_BIT: u64 = 1u64 << (2 * dotaoss_core::State::BIT_COUNT + 2);
pub const STEERED_BIT: u64 = 1u64 << 49;
const _: () = assert!(STEERED_BIT == 1u64 << (2 * dotaoss_core::State::BIT_COUNT + 3));
const _: () = assert!(STEERED_BIT == HAS_WEARER_ONLY_STUN_BIT << 1);
pub const CACHE_VALID_BIT: u64 = 1u64 << 63;

impl ModStateCache {
    #[inline]
    pub const fn dirty() -> Self {
        Self(std::sync::atomic::AtomicU64::new(0))
    }

    #[inline]
    pub fn invalidate(&self) {
        self.0.store(0, std::sync::atomic::Ordering::Relaxed);
    }

    #[inline]
    pub fn load(&self) -> Option<CachedModState> {
        let bits = self.0.load(std::sync::atomic::Ordering::Relaxed);
        if bits & CACHE_VALID_BIT == 0 {
            return None;
        }
        Some(CachedModState {
            held: dotaoss_core::State::from_bits_u32((bits & STATE_MASK) as u32),
            cleared: dotaoss_core::State::from_bits_u32(
                ((bits >> CLEARED_SHIFT) & STATE_MASK) as u32,
            ),
            debuff_immune: bits & DEBUFF_IMMUNE_BIT != 0,
            has_taunt: bits & HAS_TAUNT_BIT != 0,
            has_wearer_only_stun: bits & HAS_WEARER_ONLY_STUN_BIT != 0,
            steered: bits & STEERED_BIT != 0,
        })
    }

    #[inline]
    pub fn store(&self, state: CachedModState) {
        let mut bits = CACHE_VALID_BIT
            | (u64::from(state.held.bits_u32()) & STATE_MASK)
            | ((u64::from(state.cleared.bits_u32()) & STATE_MASK) << CLEARED_SHIFT);
        if state.debuff_immune {
            bits |= DEBUFF_IMMUNE_BIT;
        }
        if state.has_taunt {
            bits |= HAS_TAUNT_BIT;
        }
        if state.has_wearer_only_stun {
            bits |= HAS_WEARER_ONLY_STUN_BIT;
        }
        if state.steered {
            bits |= STEERED_BIT;
        }
        self.0.store(bits, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Clone for ModStateCache {
    fn clone(&self) -> Self {
        Self(std::sync::atomic::AtomicU64::new(
            self.0.load(std::sync::atomic::Ordering::Relaxed),
        ))
    }
}

impl PartialEq for ModStateCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for ModStateCache {}

/// Projection-only parallel creation-time instance IDs for [`Modifiers`], kept in lockstep
/// with `Modifiers.0` and ignored by equality, hashing, and specimens.
#[derive(Clone, Debug, Default)]
pub struct ModifierIds(pub Vec<u32>);

impl PartialEq for ModifierIds {
    #[inline]
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for ModifierIds {}

#[cfg(any(test, feature = "testing"))]
impl Specimen for Modifiers {
    fn low() -> Self {
        Self::from_vec(Vec::low())
    }

    fn high() -> Self {
        Self::from_vec(Vec::high())
    }
}

/// Everything on an entity right now. Present on every unit; empty when
/// nothing is on.
///
/// Invariant: callers in `systems/` must remove modifiers through
/// [`crate::game::World::remove_modifiers_where`] rather than mutating `.0` directly so
/// cleanup hooks (`temp_mana`, restoration sync, health-pool floor, expiry triggers) always run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Modifiers(pub Vec<Modifier>, pub ModStateCache, pub ModifierIds);

impl std::ops::Deref for Modifiers {
    type Target = [Modifier];

    #[inline]
    fn deref(&self) -> &[Modifier] {
        &self.0
    }
}

impl std::ops::DerefMut for Modifiers {
    #[inline]
    fn deref_mut(&mut self) -> &mut [Modifier] {
        &mut self.0
    }
}

/// Whether a barrier stays on its bearer once it is spent, to fill again: Block of Cheese's does,
/// and Reactive Armor's (Dota 7.42a, build 7029).
pub const fn barrier_refills(effect: dotaoss_proto::EffectId) -> bool {
    matches!(
        effect,
        dotaoss_proto::EffectId::ROYALE_WITH_CHEESE_SHIELD
            | dotaoss_proto::EffectId::REACTIVE_ARMOR_BOMB
    )
}

pub fn depleted_kit_barrier(held: &Modifier) -> bool {
    matches!(held.kind, ModifierKind::Barrier {
        effect: dotaoss_proto::EffectId::APHOTIC_SHIELD,
        remaining, ..
    } if remaining <= 0)
}

impl Modifiers {
    /// Wraps a modifier list with an initially dirty derived state cache.
    pub fn from_vec(list: Vec<Modifier>) -> Self {
        let ids = ModifierIds(vec![0; list.len()]);
        Self(list, ModStateCache::dirty(), ids)
    }

    /// Marks the per-entity modifier state cache dirty.
    #[inline]
    pub fn invalidate_cache(&self) {
        self.1.invalidate();
    }

    /// Returns cached active modifier states and debuff immunity, recomputing on cache miss.
    #[inline]
    pub fn state_cache(&self) -> CachedModState {
        if let Some(cached) = self.1.load() {
            #[cfg(debug_assertions)]
            {
                let fresh = self.compute_state_cache();
                debug_assert_eq!(cached, fresh, "stale Modifiers state cache");
            }
            return cached;
        }
        let fresh = self.compute_state_cache();
        self.1.store(fresh);
        fresh
    }

    pub fn compute_state_cache(&self) -> CachedModState {
        use dotaoss_core::State;

        let mut debuff_immune = false;
        let mut always_held = State::NONE;
        let mut always_cleared = State::NONE;
        let mut always_taunt = false;
        let mut always_wos = false;
        let mut dormant_held = State::NONE;
        let mut dormant_cleared = State::NONE;
        let mut dormant_taunt = false;
        let mut dormant_wos = false;
        let mut steered = false;

        for held in self.active() {
            let effect = held.effect_id();
            let mut states = held.kind.held_states_with_effect(effect);
            if held.is_leashed() {
                states |= State::LEASHED;
            }
            if !debuff_immune
                && (states.contains(State::DEBUFF_IMMUNE)
                    || matches!(
                        held.kind,
                        ModifierKind::SpellImmunity | ModifierKind::ManaDrainImmunity { .. }
                    )
                    || checked_item_modifier(held.kind).is_some_and(|t| t.debuff_immune))
            {
                debuff_immune = true;
            }
            steered |= states.intersects(State::FEARED.union(State::TAUNTED))
                || dotaoss_core::effect_def(effect).is_some_and(|row| row.steers_movement);
            let is_taunt = states.contains(State::TAUNTED);
            let non_taunt = states.without(State::TAUNTED);
            let cleared = held.kind.cleared_states_with_effect(effect);
            let wos = dotaoss_core::disclosure::wearer_only_stun(effect);
            if states == State::NONE && cleared == State::NONE && !wos {
                continue;
            }
            if held.states_yield_to_immunity() {
                dormant_held |= non_taunt;
                dormant_cleared |= cleared;
                dormant_taunt |= is_taunt;
                dormant_wos |= wos;
            } else {
                always_held |= non_taunt;
                always_cleared |= cleared;
                always_taunt |= is_taunt;
                always_wos |= wos;
            }
        }

        if debuff_immune {
            CachedModState {
                held: always_held,
                cleared: always_cleared,
                debuff_immune: true,
                has_taunt: always_taunt,
                has_wearer_only_stun: always_wos,
                steered,
            }
        } else {
            CachedModState {
                held: always_held | dormant_held,
                cleared: always_cleared | dormant_cleared,
                debuff_immune: false,
                has_taunt: always_taunt | dormant_taunt,
                has_wearer_only_stun: always_wos | dormant_wos,
                steered,
            }
        }
    }

    /// Every modifier that has not run out.
    pub fn active(&self) -> impl Iterator<Item = &Modifier> {
        self.0.iter().filter(|held| held.ticks_left != Some(0))
    }

    /// Every active modifier paired with its creation-time instance id (`0` if unallocated).
    pub fn active_with_ids(&self) -> impl Iterator<Item = (&Modifier, u32)> {
        self.assert_ids_in_sync();
        self.0
            .iter()
            .zip(self.2.0.iter().copied())
            .filter(|(held, _)| held.ticks_left != Some(0))
    }

    fn assert_ids_in_sync(&self) {
        assert_eq!(
            self.2.0.len(),
            self.0.len(),
            "modifier instance id table fell out of sync with modifiers"
        );
    }

    fn remove_index(&mut self, index: usize) -> Modifier {
        self.assert_ids_in_sync();
        self.2.0.remove(index);
        self.0.remove(index)
    }

    fn retain_in_lockstep(&mut self, mut keep: impl FnMut(&Modifier) -> bool) {
        self.assert_ids_in_sync();
        let mut write = 0usize;
        for read in 0..self.0.len() {
            if keep(&self.0[read]) {
                if write != read {
                    self.0[write] = self.0[read];
                    self.2.0[write] = self.2.0[read];
                }
                write += 1;
            }
        }
        self.0.truncate(write);
        self.2.0.truncate(write);
    }

    /// Whether an active instance already owns this effect's shared lockout.
    pub fn in_lockout_family(&self, effect: dotaoss_proto::EffectId) -> bool {
        let Some(StackPolicy::LockoutFamily(family)) =
            dotaoss_core::effect_def(effect).map(dotaoss_core::EffectDef::stack_policy)
        else {
            return false;
        };
        self.active().any(|held| {
            stack_policy(held.kind, held.effect_id()) == StackPolicy::LockoutFamily(family)
        })
    }

    /// Every active modifier whose source's Break permits it to act.
    pub fn effective<'a>(
        &'a self,
        table: &'a Table<Modifiers>,
    ) -> impl Iterator<Item = &'a Modifier> {
        self.active().filter(move |held| !disabled_in(table, held))
    }

    /// Every active modifier not currently suppressed by Debuff Immunity.
    #[inline]
    pub fn working(&self, immune: bool) -> impl Iterator<Item = &Modifier> {
        self.active()
            .filter(move |held| !modifier_suppressed_by_immunity(held, immune))
    }

    /// Removes every modifier matching `remove` (preserving relative order of kept modifiers)
    /// and pushes each removed record into `removed`. Returns the number removed.
    pub fn extract_where(
        &mut self,
        mut remove: impl FnMut(&Modifier) -> bool,
        removed: &mut Vec<Modifier>,
    ) -> usize {
        self.invalidate_cache();
        let mut count = 0;
        self.retain_in_lockstep(|held| {
            if remove(held) {
                removed.push(*held);
                count += 1;
                false
            } else {
                true
            }
        });
        count
    }

    /// What is laid again on its wearer by the same source goes on beating where it was: laying it
    /// anew moves no beat and pays none. [`ModifierKind::SoulDamage`] begins again instead, though
    /// not twice in one tick.
    pub fn keep_periodic_phase(modifier: &mut Modifier, previous: Option<&Modifier>) {
        let Some(previous) = previous.filter(|held| held.identity() == modifier.identity()) else {
            return;
        };
        let started = match (&modifier.kind, previous.kind) {
            (
                ModifierKind::Periodic {
                    rhythm,
                    kind,
                    is_heal,
                    ..
                },
                ModifierKind::Periodic {
                    rhythm: old_rhythm,
                    kind: old_kind,
                    is_heal: old_heal,
                    since,
                    ..
                },
            ) if *rhythm == old_rhythm && *kind == old_kind && *is_heal == old_heal => since,
            (ModifierKind::BattleHunger { .. }, ModifierKind::BattleHunger { since, .. }) => since,
            (
                ModifierKind::SoulDamage { since: now, .. },
                ModifierKind::SoulDamage { since, .. },
            ) if *now == since => since,
            _ => return,
        };
        if let ModifierKind::Periodic { since, .. } | ModifierKind::BattleHunger { since, .. } =
            &mut modifier.kind
        {
            *since = started;
        }
        let paid = ModifierFlags::INITIAL_BEAT_PAID;
        modifier.flags.set(paid, previous.flags.has(paid));
    }

    pub fn replaced_by(&self, fresh: &Modifier) -> Option<&Modifier> {
        self.active()
            .find(|held| replaces_instance(fresh, held, None, &|_| None))
    }

    /// Whether the instance that `fresh`, which a zone lays, would replace is another's and holds
    /// for as long: of the zones that overlap, one keeps the debuff and the others leave it.
    pub fn kept_by_another(&self, fresh: &Modifier) -> bool {
        self.replaced_by(fresh).is_some_and(|held| {
            held.source != fresh.source && held.ticks_left.get() >= fresh.ticks_left.get()
        })
    }

    /// Whether an instance is worn already that `fresh`, which a zone lays, would replace.
    pub fn is_replaced_by(&self, fresh: &Modifier) -> bool {
        self.replaced_by(fresh).is_some()
    }

    /// Has `fresh`, which a zone lays, beat by the clock of the instance it would replace, whoever
    /// laid that one: a zone that takes over from another moves no beat.
    pub fn go_on_beating(&self, fresh: &mut Modifier) {
        let worn = self.replaced_by(fresh).map(|held| Modifier {
            source: fresh.source,
            inflictor: fresh.inflictor,
            ..*held
        });
        Self::keep_periodic_phase(fresh, worn.as_ref());
    }

    /// The one held instance a [`put`](Self::put) of `fresh` would replace,
    /// when it already equals `fresh` in everything but its timer: an aura
    /// renewing what it holds. Kinds a put admits beside, or carries an item's
    /// state over into, are never renewable, nor are those whose clock is a stat
    /// input. A periodic one is renewable while it counts its beats from the tick the held one does
    /// ([`go_on_beating`](Self::go_on_beating)).
    pub fn renewable_index(
        &self,
        fresh: &Modifier,
        fresh_runtime: Option<ModifierRuntime>,
        runtime: impl Fn(&Modifier) -> Option<ModifierRuntime>,
    ) -> Option<usize> {
        if matches!(fresh.kind, ModifierKind::ItemBuff { .. })
            || stack_policy(fresh.kind, fresh.effect_id()) == StackPolicy::Multiple
            || fresh.clock_is_a_stat_input()
        {
            return None;
        }
        let only = {
            let mut replaced = (0..self.0.len())
                .filter(|&at| replaces_instance(fresh, &self.0[at], fresh_runtime, &runtime));
            let only = replaced.next()?;
            replaced.next().is_none().then_some(only)?
        };
        let held = &self.0[only];
        let same = held.ticks_left.is_some_and(|left| left > 0)
            && *held
                == Modifier {
                    extra: held.extra,
                    ticks_left: held.ticks_left,
                    ticks_total: held.ticks_total,
                    ..*fresh
                };
        same.then_some(only)
    }

    /// Replaces the same kind; Shadowraze replaces only the same source's
    /// record, and a neutral's spell the same spell (the same source's, for
    /// those [`per_source`](dotaoss_core::NeutralAbility::per_source) keeps
    /// apart). Its time left is its full length from here.
    pub fn put(&mut self, modifier: Modifier) -> Option<Modifier> {
        self.put_with(modifier, None, |_| None, |_| {}, || 0).1
    }

    pub fn put_with(
        &mut self,
        mut modifier: Modifier,
        fresh_runtime: Option<ModifierRuntime>,
        runtime: impl Fn(&Modifier) -> Option<ModifierRuntime>,
        mut retire: impl FnMut(Modifier),
        alloc_id: impl FnOnce() -> u32,
    ) -> (bool, Option<Modifier>) {
        self.invalidate_cache();
        if matches!(modifier.kind, ModifierKind::ItemBuff { .. })
            && checked_item_modifier(modifier.kind).is_none()
        {
            return (false, None);
        }
        let previous_entry = self
            .active_with_ids()
            .find(|(held, _)| replaces_instance(&modifier, held, fresh_runtime, &runtime));
        let previous = previous_entry.map(|(held, _)| held);
        let prev_instance_id = previous_entry.map(|(_, id)| id).filter(|&id| id != 0);
        let prev_kind = previous.map(|held| held.kind);
        Self::keep_periodic_phase(&mut modifier, previous);
        if let ModifierKind::ItemBuff {
            item,
            index,
            since,
            amount,
        } = &mut modifier.kind
        {
            let template = checked_item_modifier(ModifierKind::ItemBuff {
                item: *item,
                index: *index,
                since: *since,
                amount: *amount,
            })
            .expect("item modifier was validated");
            if (template.pulse.is_some()
                || template.collection_period.is_some()
                || template.movement_steal.is_some()
                || template.damage_burn_end_pct > 0)
                && let Some(ModifierKind::ItemBuff {
                    since: began,
                    amount: pending,
                    ..
                }) = prev_kind
            {
                *since = began;
                if template.collection_period.is_some() || template.damage_burn_end_pct > 0 {
                    *amount = pending;
                    modifier.damage_fraction = previous.map_or(0, |held| held.damage_fraction);
                }
            }
        }
        let ticks_left = modifier.ticks_left;
        let ticks_total = if modifier
            .ticks_total
            .get()
            .zip(ticks_left.get())
            .is_some_and(|(total, left)| total >= left)
        {
            modifier.ticks_total
        } else {
            ticks_left
        };
        let instance_id = prev_instance_id.unwrap_or_else(alloc_id);
        let modifier = Modifier {
            ticks_left,
            ticks_total,
            ..modifier
        };
        self.retain_in_lockstep(|held| {
            let replaced = replaces_instance(&modifier, held, fresh_runtime, &runtime);
            if replaced {
                retire(*held);
            }
            !replaced
        });
        if let ModifierKind::Shadowraze { stacks, .. } = modifier.kind {
            assert!(stacks > 0);
            let left = modifier.ticks_left.expect("a Shadowraze record runs out");
            assert!(left > 0);
            let count = self
                .0
                .iter()
                .filter(|held| matches!(held.kind, ModifierKind::Shadowraze { .. }))
                .count();
            assert!(count <= rules::RAZE_MAX_SOURCES);
            if count == rules::RAZE_MAX_SOURCES {
                let at = self
                    .0
                    .iter()
                    .enumerate()
                    .filter(|(_, held)| matches!(held.kind, ModifierKind::Shadowraze { .. }))
                    .min_by_key(|(_, held)| held.ticks_left.unwrap_or(u32::MAX))
                    .map(|(at, _)| at)
                    .expect("a full Shadowraze source set has an expiry");
                let evicted = self.remove_index(at);
                retire(evicted);
            }
        }
        let (admitted, displaced) = self.admit(modifier, |held| {
            matches!(runtime(held), Some(ModifierRuntime::FalsePromise(_)))
        });
        if admitted && let Some(slot) = self.2.0.last_mut() {
            *slot = instance_id;
        }
        (admitted, displaced)
    }

    /// Adds a modifier to a unit that may be full
    /// ([`rules::MAX_MODIFIERS_PER_UNIT`]): the modifier with the least time
    /// left, one that ran out first of all, makes room for it. A unit
    /// carrying nothing but untimed ones takes no more.
    pub fn admit(
        &mut self,
        modifier: Modifier,
        protected: impl Fn(&Modifier) -> bool,
    ) -> (bool, Option<Modifier>) {
        self.invalidate_cache();
        self.assert_ids_in_sync();
        let displaced = if self.0.len() >= rules::MAX_MODIFIERS_PER_UNIT {
            let soonest = self
                .0
                .iter()
                .enumerate()
                .filter(|(_, held)| !protected(held))
                .filter_map(|(at, held)| held.ticks_left.map(|left| (left, at)))
                .min();
            let Some((_, at)) = soonest else {
                return (false, None);
            };
            Some(self.remove_index(at))
        } else {
            None
        };
        self.0.push(modifier);
        self.2.0.push(0);
        (true, displaced)
    }

    /// Ticks the modifier of `kind`'s kind from `source` still holds: none when it is not on.
    pub fn held_ticks(&self, kind: ModifierKind, source: Option<Entity>) -> u32 {
        let effect = kind.effect_id();
        self.active()
            .find(|held| {
                held.kind.same_kind(kind) && held.effect_id() == effect && held.source == source
            })
            .and_then(|held| held.ticks_left.get())
            .unwrap_or(0)
    }

    /// Puts a timed modifier on, adding its time to what the same kind from
    /// the same source already holds, up to `cap` ticks in all.
    pub fn extend(&mut self, modifier: Modifier, cap: u32) {
        let more = modifier.ticks_left.expect("an extended modifier runs out");
        let held = self.held_ticks(modifier.kind, modifier.source);
        self.put(Modifier {
            ticks_left: OptTicks::some(held.saturating_add(more).min(cap)),
            ..modifier
        });
    }

    /// The count a counted kind holds, `of` making that kind from a count:
    /// zero while none is on.
    pub fn count_of(&self, of: fn(u32) -> ModifierKind) -> u32 {
        let sample = of(0);
        let effect = sample.effect_id();
        self.active()
            .find(|held| held.kind.same_kind(sample) && held.effect_id() == effect)
            .and_then(|held| held.kind.stacks())
            .unwrap_or(0)
    }

    pub fn count_position(&self, sample: ModifierKind) -> Option<usize> {
        let effect = sample.effect_id();
        self.0
            .iter()
            .position(|held| held.kind.same_kind(sample) && held.effect_id() == effect)
    }

    /// The active modifier a neutral's spell left, from `source` when the
    /// spell keeps its sources apart.
    pub fn spell(&self, ability: NeutralAbility, source: Option<Entity>) -> Option<&Modifier> {
        self.active().find(|held| {
            matches!(held.kind, ModifierKind::Spell { ability: it, .. } if it == ability)
                && (!ability.per_source() || held.source == source)
        })
    }

    /// Whether what is on already outranks a fresh modifier an aura hands
    /// out, which then stays off: the one the fresh one would take off is
    /// the stronger instance of the same aura ([`ModifierKind::outranks`]),
    /// and it holds while it lasts, the weaker going on once it has run
    /// out. Of two equal ones the fresh one replaces the other, so the
    /// carrier later in the slots is named on it and its time is the
    /// freshest. Instances of an aura that stacks (a source's own Dragonhide
    /// or Rally) never meet here: each source keeps its own.
    ///
    /// An instance `disabled` says a Break disables ranks below every one
    /// that works.
    pub fn outranks(&self, fresh: &Modifier, disabled: impl Fn(&Modifier) -> bool) -> bool {
        self.active().any(|held| {
            replaces_instance(fresh, held, None, &|_| None)
                && match (disabled(held), disabled(fresh)) {
                    (false, true) => true,
                    (true, false) => false,
                    _ => held.kind.outranks(fresh.kind),
                }
        })
    }

    pub fn raze_stacks_in<'a>(mut iter: impl Iterator<Item = &'a Modifier>, caster: Entity) -> u8 {
        iter.find_map(|held| match held.kind {
            ModifierKind::Shadowraze { stacks, .. } if held.source == Some(caster) => Some(stacks),
            _ => None,
        })
        .unwrap_or(0)
    }

    /// Active Shadowraze hits held for this exact caster generation; zero when absent.
    pub fn raze_stacks(&self, caster: Entity) -> u8 {
        Self::raze_stacks_in(self.active(), caster)
    }

    /// Active, unsuppressed Shadowraze stacks held for `caster` (zero while Debuff Immune).
    pub fn working_raze_stacks(&self, caster: Entity) -> u8 {
        Self::raze_stacks_in(self.working(has_debuff_immunity(self)), caster)
    }

    /// The fountain's shots stacked on the unit; zero for none.
    pub fn fountain_damage_stacks(&self) -> u32 {
        self.active()
            .find_map(|held| match held.kind {
                ModifierKind::FountainDamage { stacks } => Some(stacks),
                _ => None,
            })
            .unwrap_or(0)
    }

    /// Adds one successful hit of the raze `inflictor` names and refreshes
    /// its caster's complete stack to [`rules::RAZE_DEBUFF_TICKS`].
    pub fn stack_raze(&mut self, caster: Entity, inflictor: Option<Inflictor>) {
        self.stack_raze_with(caster, inflictor, 0, rules::RAZE_DEBUFF_TICKS);
    }

    /// Adds one successful hit of the raze `inflictor` names and refreshes
    /// its caster's complete stack to `ticks` (status-resistance-adjusted when slowing).
    pub fn stack_raze_with(
        &mut self,
        caster: Entity,
        inflictor: Option<Inflictor>,
        slow_pct: u8,
        ticks: u32,
    ) {
        let stacks = self.raze_stacks(caster).saturating_add(1);
        self.put(Modifier::new(
            ModifierKind::Shadowraze { stacks, slow_pct },
            Some(caster),
            inflictor,
            Some(ticks),
        ));
    }
}

#[derive(Clone)]
pub enum PayloadSlot<T> {
    Occupied(T),
    Vacant(Option<NonZeroU32>),
}

#[derive(Clone)]
pub struct PayloadSlab<T> {
    pub slots: Vec<PayloadSlot<T>>,
    pub free: Option<NonZeroU32>,
}

impl<T> Default for PayloadSlab<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: None,
        }
    }
}

impl<T> PayloadSlab<T> {
    pub fn insert(&mut self, value: T) -> NonZeroU32 {
        if let Some(index) = self.free {
            let slot = &mut self.slots[index.get() as usize - 1];
            let PayloadSlot::Vacant(next) = std::mem::replace(slot, PayloadSlot::Occupied(value))
            else {
                unreachable!("free-list entry is occupied");
            };
            self.free = next;
            index
        } else {
            self.slots.push(PayloadSlot::Occupied(value));
            NonZeroU32::new(
                u32::try_from(self.slots.len()).expect("modifier payload capacity exceeded"),
            )
            .expect("pushed slot yields nonzero length")
        }
    }

    pub fn get(&self, index: NonZeroU32) -> &T {
        let PayloadSlot::Occupied(value) = &self.slots[index.get() as usize - 1] else {
            panic!("vacant modifier payload");
        };
        value
    }

    pub fn get_mut(&mut self, index: NonZeroU32) -> &mut T {
        let PayloadSlot::Occupied(value) = &mut self.slots[index.get() as usize - 1] else {
            panic!("vacant modifier payload");
        };
        value
    }

    pub fn remove(&mut self, index: NonZeroU32) -> T {
        let slot = &mut self.slots[index.get() as usize - 1];
        let PayloadSlot::Occupied(value) = std::mem::replace(slot, PayloadSlot::Vacant(self.free))
        else {
            panic!("vacant modifier payload");
        };
        self.free = Some(index);
        value
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn occupied_count(&self) -> usize {
        self.slots
            .iter()
            .filter(|slot| matches!(slot, PayloadSlot::Occupied(_)))
            .count()
    }
}

/// Identifier of a [`BarrierPool`] owned by [`ModifierTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct PoolId(pub NonZeroU32);

impl StateHash for PoolId {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        self.0.get().state_hash(fnv);
    }
}

#[cfg(any(test, feature = "testing"))]
impl Specimen for PoolId {
    fn low() -> Self {
        Self(NonZeroU32::MIN)
    }

    fn high() -> Self {
        Self(NonZeroU32::MAX)
    }
}

/// Shared or standalone damage barrier pool stored alongside [`ModifierTable`].
///
/// Used for barriers shared across two bearers (e.g. Marci Bodyguard), barriers whose
/// modifier persists past shield break (e.g. Bex Howling Mass), and artifact barriers
/// without a modifier row (e.g. Safety Bubble).
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash)]
pub struct BarrierPool {
    pub bearers: [Option<Entity>; 2],
    pub remaining: Fixed,
    pub capacity: Fixed,
}

/// Where the remaining capacity of a barrier-bearing modifier lives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BarrierStore {
    #[default]
    Held,
    Pool(PoolId),
}

impl BarrierStore {
    #[inline]
    pub fn pool_id(self) -> Option<PoolId> {
        match self {
            Self::Held => None,
            Self::Pool(id) => Some(id),
        }
    }
}

/// Barrier consumption priority tier: typed barriers drain before universal barriers,
/// preserving modifier application order within each tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrierTier {
    Magical,
    Physical,
    All,
}

pub const fn barrier_tier(kind: BarrierKind) -> BarrierTier {
    match kind {
        BarrierKind::Magical => BarrierTier::Magical,
        BarrierKind::Physical | BarrierKind::PhysicalAttack => BarrierTier::Physical,
        BarrierKind::All => BarrierTier::All,
    }
}

fn proto_barrier_kind(kind: BarrierKind) -> dotaoss_proto::BarrierKind {
    match kind {
        BarrierKind::Physical | BarrierKind::PhysicalAttack => dotaoss_proto::BarrierKind::Physical,
        BarrierKind::Magical => dotaoss_proto::BarrierKind::Magical,
        BarrierKind::All => dotaoss_proto::BarrierKind::All,
    }
}

fn barrier_kind_tag(kind: BarrierKind) -> u8 {
    match kind {
        BarrierKind::Physical => 0,
        BarrierKind::PhysicalAttack => 1,
        BarrierKind::Magical => 2,
        BarrierKind::All => 3,
    }
}

/// How a unit's barriers are spent. Shattering takes points of capacity directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrierSpend {
    Hit {
        target: Entity,
        kind: DamageKind,
        attack: bool,
        reflected: bool,
        hostile: bool,
        illusion_bp: i32,
    },
    Shatter(Entity),
}

impl BarrierSpend {
    pub fn target(self) -> Entity {
        match self {
            Self::Hit { target, .. } => target,
            Self::Shatter(target) => target,
        }
    }

    pub fn accepts_tier(self, tier: BarrierTier) -> bool {
        match self {
            Self::Shatter(_) => true,
            Self::Hit { kind, .. } => matches!(
                (tier, kind),
                (BarrierTier::Physical, DamageKind::Physical)
                    | (BarrierTier::Magical, DamageKind::Magical)
                    | (BarrierTier::All, _)
            ),
        }
    }

    pub fn accepts_kind(self, barrier: BarrierKind) -> bool {
        match self {
            Self::Shatter(_) => true,
            Self::Hit { kind, attack, .. } => match (barrier, kind) {
                (BarrierKind::All, _)
                | (BarrierKind::Physical, DamageKind::Physical)
                | (BarrierKind::Magical, DamageKind::Magical) => true,
                (BarrierKind::PhysicalAttack, DamageKind::Physical) => attack,
                _ => false,
            },
        }
    }
}

/// Side-effect event emitted while spending modifier-backed barriers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarrierEvent {
    SpentBubble(Entity),
    BarrierAbsorbed {
        target: Entity,
        effect: EffectId,
        absorbed: Damage,
        reflected: bool,
        depleted: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct BarrierPoolEntry {
    id: PoolId,
    pool: BarrierPool,
    kind: BarrierKind,
    standalone_inflictor: Option<Inflictor>,
    attached: u16,
}

impl BarrierPoolEntry {
    fn has_bearer(&self, entity: Entity) -> bool {
        self.pool.bearers[0] == Some(entity) || self.pool.bearers[1] == Some(entity)
    }

    fn detach_bearer(&mut self, entity: Entity) {
        for slot in &mut self.pool.bearers {
            if *slot == Some(entity) {
                *slot = None;
            }
        }
    }
}

pub fn soak_capacity(remaining: &mut i32, fraction: &mut u16, taken: Damage) -> Damage {
    let capacity = Modifier::damage_amount(*remaining, *fraction);
    let absorbed = taken.min(capacity);
    (*remaining, *fraction) = Modifier::split_damage_amount(capacity.subtract(absorbed));
    absorbed
}

fn absorb_capacity_barrier(
    taken: Damage,
    effect: EffectId,
    (remaining, fraction): (&mut i32, &mut u16),
    ticks_left: &mut OptTicks,
) -> Damage {
    let absorbed = soak_capacity(remaining, fraction, taken);
    if *remaining == 0 && !barrier_refills(effect) {
        *ticks_left = OptTicks::some(0);
    }
    if effect == EffectId::REFRACTION_ABSORB {
        taken
    } else {
        absorbed
    }
}

fn absorb_item_barrier(
    taken: Damage,
    kind: DamageKind,
    item: dotaoss_proto::ItemId,
    index: u8,
    (amount, fraction): (&mut i32, &mut u16),
    ticks_left: &mut OptTicks,
) -> Damage {
    let Some(template) = item_def(item).and_then(|def| def.modifiers.get(usize::from(index)))
    else {
        return Damage::ZERO;
    };
    if !template.barrier.is_some_and(|barrier| barrier.kind == kind) {
        return Damage::ZERO;
    }
    let absorbed = soak_capacity(amount, fraction, taken);
    if *amount == 0 && template.buff == Buff::EMPTY && template.ranged_buff.is_none() {
        *ticks_left = OptTicks::some(0);
    }
    absorbed
}

/// A world's modifier rows, compact payload slabs, and unified barrier pools.
#[derive(Clone)]
pub struct ModifierTable {
    pub rows: Table<Modifiers>,
    pub extras: PayloadSlab<ModifierExtra>,
    pub buffs: PayloadSlab<Buff>,
    pub deltas: PayloadSlab<StatDelta>,
    pools: Vec<BarrierPoolEntry>,
    /// Monotonic creation-time instance counter for [`Modifier::instance_id`] (projection-only).
    next_instance_id: u32,
    /// Monotonic non-zero pool identifier counter.
    next_pool_id: u32,
    /// Whether this tick's movement pass has already run (`Phase::Movement`).
    walked_this_tick: bool,
    /// Rows that changed and had their own stats settled since the last flush: whoever wears their auras may still have
    /// to follow.
    settled_alone: SlotBits,
}

impl std::ops::Deref for ModifierTable {
    type Target = Table<Modifiers>;

    fn deref(&self) -> &Self::Target {
        &self.rows
    }
}

impl ModifierTable {
    pub fn stat_and_index_tracked() -> Self {
        Self {
            rows: Table::stat_and_index_tracked(),
            extras: PayloadSlab::default(),
            buffs: PayloadSlab::default(),
            deltas: PayloadSlab::default(),
            pools: Vec::new(),
            next_instance_id: 0,
            next_pool_id: 0,
            walked_this_tick: false,
            settled_alone: SlotBits::default(),
        }
    }

    /// Marks whether this tick's movement pass has already run.
    pub fn set_walked_this_tick(&mut self, walked: bool) {
        self.walked_this_tick = walked;
    }

    /// Mutable access to an entity's modifiers, always invalidating its derived state cache.
    pub fn get_mut(&mut self, target: Entity) -> Option<&mut Modifiers> {
        let row = self.rows.get_mut(target)?;
        row.invalidate_cache();
        Some(row)
    }

    /// Untracked mutable access to an entity's modifiers, still invalidating its derived state cache.
    pub fn get_mut_untracked(&mut self, target: Entity) -> Option<&mut Modifiers> {
        let row = self.rows.get_mut_untracked(target)?;
        row.invalidate_cache();
        Some(row)
    }

    pub fn get_or_insert_with(
        &mut self,
        target: Entity,
        open: impl FnOnce() -> Modifiers,
    ) -> &mut Modifiers {
        let row = self.rows.get_or_insert_with(target, open);
        row.invalidate_cache();
        row
    }

    pub fn mark_changed(&mut self, entity: Entity) {
        self.rows.mark_changed(entity);
    }

    pub fn clear_changes(&mut self) {
        self.rows.clear_changes();
    }

    pub fn clear_stat_changes(&mut self) {
        self.rows.clear_stat_changes();
        self.settled_alone.clear();
    }

    pub fn clear_stat_change(&mut self, slot: crate::engine::Index) {
        if self.rows.stat_changed(slot) {
            self.settled_alone.reserve_slots(slot.0 as usize + 1);
            self.settled_alone.set(slot, true);
            self.rows.clear_stat_change(slot);
        }
    }

    pub fn remove(&mut self, target: Entity) -> Option<Modifiers> {
        self.pools
            .retain(|entry| !(entry.standalone_inflictor.is_some() && entry.has_bearer(target)));
        let removed = self.rows.remove(target);
        if let Some(mut row) = removed {
            for held in &mut row.0 {
                self.release(held);
            }
            for entry in &mut self.pools {
                entry.detach_bearer(target);
            }
            Some(row)
        } else {
            for entry in &mut self.pools {
                entry.detach_bearer(target);
            }
            None
        }
    }

    fn alloc_pool_id(&mut self) -> PoolId {
        loop {
            self.next_pool_id = self.next_pool_id.wrapping_add(1);
            if let Some(id) = NonZeroU32::new(self.next_pool_id).map(PoolId)
                && !self.pools.iter().any(|entry| entry.id == id)
            {
                return id;
            }
        }
    }

    fn attach_pool_ref(&mut self, id: PoolId) {
        if let Some(entry) = self.pools.iter_mut().find(|entry| entry.id == id) {
            entry.attached = entry.attached.saturating_add(1);
        }
    }

    fn detach_pool_ref(pools: &mut Vec<BarrierPoolEntry>, id: PoolId) {
        if let Some(pos) = pools.iter().position(|entry| entry.id == id) {
            pools[pos].attached = pools[pos].attached.saturating_sub(1);
            if pools[pos].attached == 0 && pools[pos].standalone_inflictor.is_none() {
                pools.remove(pos);
            }
        }
    }

    /// Creates a modifier-attached [`BarrierPool`] shared by `bearers` in deterministic order.
    /// Returns `None` without evicting existing pools if the pool table is at capacity.
    pub fn create_barrier_pool(
        &mut self,
        bearers: [Option<Entity>; 2],
        capacity: Fixed,
        kind: BarrierKind,
    ) -> Option<PoolId> {
        if self.pools.len() >= dotaoss_proto::limits::MAX_VIEW_UNITS {
            return None;
        }
        let id = self.alloc_pool_id();
        self.pools.push(BarrierPoolEntry {
            id,
            pool: BarrierPool {
                bearers,
                remaining: capacity.max(Fixed::ZERO),
                capacity: capacity.max(Fixed::ZERO),
            },
            kind,
            standalone_inflictor: None,
            attached: 0,
        });
        Some(id)
    }

    /// Creates a standalone hostile-only, post-illusion [`BarrierPool`] for a barrier that
    /// carries no modifier row (e.g. an artifact barrier such as Safety Bubble). Returns `None`
    /// without evicting existing pools if the pool table is at capacity.
    pub fn create_standalone_barrier_pool(
        &mut self,
        bearer: Entity,
        capacity: Fixed,
        kind: BarrierKind,
        inflictor: Inflictor,
    ) -> Option<PoolId> {
        if self.pools.len() >= dotaoss_proto::limits::MAX_VIEW_UNITS {
            return None;
        }
        let id = self.alloc_pool_id();
        let cap = capacity.max(Fixed::ZERO);
        self.pools.push(BarrierPoolEntry {
            id,
            pool: BarrierPool {
                bearers: [Some(bearer), None],
                remaining: cap,
                capacity: cap,
            },
            kind,
            standalone_inflictor: Some(inflictor),
            attached: 0,
        });
        Some(id)
    }

    pub fn barrier_pool(&self, id: PoolId) -> Option<BarrierPool> {
        self.pools
            .iter()
            .find(|entry| entry.id == id)
            .map(|entry| entry.pool)
    }

    fn barrier_pool_mut(&mut self, id: PoolId) -> Option<&mut BarrierPool> {
        self.pools
            .iter_mut()
            .find(|entry| entry.id == id)
            .map(|entry| &mut entry.pool)
    }

    pub fn barrier_pools_bearing(
        &self,
        entity: Entity,
    ) -> impl Iterator<Item = (PoolId, BarrierPool)> + '_ {
        self.pools
            .iter()
            .filter(move |entry| entry.has_bearer(entity))
            .map(|entry| (entry.id, entry.pool))
    }

    /// Replenishes a pool up to its existing capacity.
    pub fn replenish_barrier_pool(&mut self, id: PoolId, amount: Fixed) {
        if amount > Fixed::ZERO
            && let Some(pool) = self.barrier_pool_mut(id)
        {
            pool.remaining = (pool.remaining + amount).min(pool.capacity);
        }
    }

    /// Adds bonus shield capacity and remaining points to a pool.
    pub fn add_barrier_pool(&mut self, id: PoolId, bonus: Fixed) {
        if bonus > Fixed::ZERO
            && let Some(pool) = self.barrier_pool_mut(id)
        {
            pool.remaining += bonus;
            pool.capacity += bonus;
        }
    }

    /// Refills a pool to `capacity` (updating capacity to match).
    pub fn refill_barrier_pool(&mut self, id: PoolId, capacity: Fixed) {
        let cap = capacity.max(Fixed::ZERO);
        if let Some(pool) = self.barrier_pool_mut(id) {
            pool.capacity = cap;
            pool.remaining = cap;
        }
    }

    /// Updates a pool's capacity without refilling its remaining amount.
    pub fn set_barrier_pool_capacity(&mut self, id: PoolId, capacity: Fixed) {
        let cap = capacity.max(Fixed::ZERO);
        if let Some(pool) = self.barrier_pool_mut(id) {
            pool.capacity = cap;
        }
    }

    /// Explicitly removes a barrier pool by ID.
    pub fn remove_barrier_pool(&mut self, id: PoolId) -> Option<BarrierPool> {
        let pos = self.pools.iter().position(|entry| entry.id == id)?;
        Some(self.pools.remove(pos).pool)
    }

    /// Drops a modifier-backed pool if no modifier ended up attaching to it.
    pub fn cleanup_unattached_pool(&mut self, id: PoolId) {
        if let Some(pos) = self.pools.iter().position(|entry| {
            entry.id == id && entry.attached == 0 && entry.standalone_inflictor.is_none()
        }) {
            self.pools.remove(pos);
        }
    }

    /// Whether `on` carries a standalone pool that absorbs post-illusion-scaled damage
    /// for a hit with the given hostility.
    pub fn has_post_illusion_barrier(&self, on: Entity, hostile: bool) -> bool {
        hostile
            && self
                .pools
                .iter()
                .any(|entry| entry.standalone_inflictor.is_some() && entry.has_bearer(on))
    }

    fn modifier_barrier_view(
        &self,
        on: Entity,
        held: &Modifier,
    ) -> Option<(BarrierTier, BarrierView)> {
        let extra = self.extra(held);
        let (kind, remaining, maximum) = match extra.barrier_store() {
            BarrierStore::Pool(pool_id) => {
                let entry = self
                    .pools
                    .iter()
                    .find(|entry| entry.id == pool_id && entry.has_bearer(on))?;
                (
                    entry.kind,
                    Damage::fixed(entry.pool.remaining).ceil(),
                    Damage::fixed(entry.pool.capacity).ceil(),
                )
            }
            BarrierStore::Held => {
                let (kind, remaining) = held.barrier()?;
                (kind, remaining, extra.barrier_maximum)
            }
        };
        (remaining > 0).then(|| {
            (
                barrier_tier(kind),
                BarrierView {
                    kind: proto_barrier_kind(kind),
                    remaining: remaining as u32,
                    maximum: maximum.max(remaining) as u32,
                    effect: Some(held.effect_id()),
                    inflictor: held.inflictor,
                },
            )
        })
    }

    fn standalone_barrier_view(entry: &BarrierPoolEntry) -> Option<BarrierView> {
        let inflictor = entry.standalone_inflictor?;
        let remaining = Damage::fixed(entry.pool.remaining).ceil();
        let maximum = Damage::fixed(entry.pool.capacity).ceil();
        (remaining > 0).then(|| BarrierView {
            kind: proto_barrier_kind(entry.kind),
            remaining: remaining as u32,
            maximum: maximum.max(remaining) as u32,
            effect: None,
            inflictor: Some(inflictor),
        })
    }

    /// All active barriers on `on` in consumption order (`Magical`, `Physical`, `All`, then
    /// standalone pools). Single source of truth for both hitting and view projection.
    pub fn barriers(&self, on: Entity) -> impl Iterator<Item = BarrierView> + '_ {
        let tiers = [
            BarrierTier::Magical,
            BarrierTier::Physical,
            BarrierTier::All,
        ];
        let modifier_barriers = tiers.into_iter().flat_map(move |tier| {
            self.rows
                .get(on)
                .into_iter()
                .flat_map(|row| row.active())
                .filter_map(move |held| {
                    let (t, view) = self.modifier_barrier_view(on, held)?;
                    (t == tier).then_some(view)
                })
        });
        let standalone_barriers = self
            .pools
            .iter()
            .filter(move |entry| entry.standalone_inflictor.is_some() && entry.has_bearer(on))
            .filter_map(Self::standalone_barrier_view);
        modifier_barriers.chain(standalone_barriers)
    }

    fn spend_standalone_pools(
        pools: &mut [BarrierPoolEntry],
        target: Entity,
        by: BarrierSpend,
        mut left: Damage,
        record_empty: bool,
        drained: &mut Vec<(PoolId, Fixed)>,
    ) -> Soaked {
        let mut absorbed = Damage::ZERO;
        for entry in pools {
            if left == Damage::ZERO {
                break;
            }
            if entry.standalone_inflictor.is_none()
                || !entry.has_bearer(target)
                || !by.accepts_kind(entry.kind)
            {
                continue;
            }
            let soaked = left.min(Damage::fixed(entry.pool.remaining));
            if soaked > Damage::ZERO || record_empty {
                let lost = soaked.health();
                entry.pool.remaining.raw = entry.pool.remaining.raw.saturating_sub(lost.raw).max(0);
                drained.push((entry.id, lost));
                left = left.subtract(soaked);
                absorbed = absorbed.saturating_add(soaked);
            }
        }
        Soaked { absorbed, left }
    }

    /// Single deterministic barrier-consumption engine shared by hitting and shattering.
    /// Spends `by.target()`'s barriers against `taken`, records per-pool drain amounts in
    /// `drained`, emits modifier-barrier combat events through `on_event`, and returns [`Soaked`].
    pub fn spend_barriers(
        &mut self,
        by: BarrierSpend,
        taken: Damage,
        drained: &mut Vec<(PoolId, Fixed)>,
        on_event: &mut impl FnMut(BarrierEvent),
    ) -> Soaked {
        let target = by.target();
        let mut left = taken;
        {
            let Self {
                rows,
                extras,
                pools,
                ..
            } = self;
            if let Some(on_it) = rows.get_mut(target) {
                on_it.invalidate_cache();
                for tier in [
                    BarrierTier::Magical,
                    BarrierTier::Physical,
                    BarrierTier::All,
                ] {
                    if !by.accepts_tier(tier) {
                        continue;
                    }
                    for held in on_it.iter_mut() {
                        if left == Damage::ZERO {
                            break;
                        }
                        if held.ticks_left == Some(0) {
                            continue;
                        }
                        let store = held
                            .extra
                            .map_or(BarrierStore::Held, |idx| extras.get(idx).barrier_store());
                        left = Self::spend_modifier_barrier(
                            held, store, left, tier, by, pools, drained, on_event,
                        );
                    }
                }
            }
        }
        self.remove_depleted_barriers(target);
        let ordinary_absorbed = taken.subtract(left);

        match by {
            BarrierSpend::Shatter(target) => {
                let standalone =
                    Self::spend_standalone_pools(&mut self.pools, target, by, left, false, drained);
                Soaked {
                    absorbed: ordinary_absorbed.saturating_add(standalone.absorbed),
                    left: standalone.left,
                }
            }
            BarrierSpend::Hit {
                target,
                hostile,
                illusion_bp,
                ..
            } => {
                if !self.has_post_illusion_barrier(target, hostile) {
                    return Soaked {
                        absorbed: ordinary_absorbed,
                        left,
                    };
                }
                // An illusion's post-illusion barrier (Safety Bubble) absorbs of the blow so
                // multiplied (Dota 7.42a, build 7029: of 60 pure one that takes three times as
                // much loses 3 x 60 - 125 = 55).
                let due = left.basis_points(illusion_bp);
                let post =
                    Self::spend_standalone_pools(&mut self.pools, target, by, due, true, drained);
                Soaked {
                    absorbed: ordinary_absorbed.saturating_add(post.absorbed),
                    left: post.left,
                }
            }
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "internal helper borrows disjoint ModifierTable fields during barrier consumption"
    )]
    fn spend_modifier_barrier(
        held: &mut Modifier,
        store: BarrierStore,
        taken: Damage,
        tier: BarrierTier,
        spending: BarrierSpend,
        pools: &mut [BarrierPoolEntry],
        drained: &mut Vec<(PoolId, Fixed)>,
        on_event: &mut impl FnMut(BarrierEvent),
    ) -> Damage {
        let target = spending.target();
        if let BarrierStore::Pool(pool_id) = store {
            let Some(entry) = pools
                .iter_mut()
                .find(|entry| entry.id == pool_id && entry.has_bearer(target))
            else {
                return taken;
            };
            if barrier_tier(entry.kind) != tier || !spending.accepts_kind(entry.kind) {
                return taken;
            }
            let soaked = taken.min(Damage::fixed(entry.pool.remaining));
            if soaked > Damage::ZERO {
                let lost = soaked.health();
                entry.pool.remaining.raw = entry.pool.remaining.raw.saturating_sub(lost.raw).max(0);
                drained.push((pool_id, lost));
            }
            return taken.subtract(soaked);
        }

        let shatter = matches!(spending, BarrierSpend::Shatter(_));
        let absorbed = match &mut held.kind {
            ModifierKind::Spell {
                ability, amount, ..
            } if tier == BarrierTier::Magical && crate::game::is_bubble(*ability) => {
                let mut remaining = i32::from(*amount);
                let absorbed = soak_capacity(&mut remaining, &mut held.damage_fraction, taken);
                if remaining == 0 && *amount != 0 {
                    on_event(BarrierEvent::SpentBubble(target));
                }
                *amount = remaining as u16;
                absorbed
            }
            ModifierKind::ItemBuff {
                item,
                index,
                amount,
                ..
            } if shatter || tier != BarrierTier::All => {
                let kind = match tier {
                    BarrierTier::Magical => DamageKind::Magical,
                    BarrierTier::Physical => DamageKind::Physical,
                    BarrierTier::All => DamageKind::Pure,
                };
                absorb_item_barrier(
                    taken,
                    kind,
                    *item,
                    *index,
                    (amount, &mut held.damage_fraction),
                    &mut held.ticks_left,
                )
            }
            ModifierKind::Barrier {
                effect,
                kind,
                remaining,
                ..
            } if barrier_tier(*kind) == tier && spending.accepts_kind(*kind) => {
                let effect = *effect;
                let incoming = if !shatter && effect == EffectId::FLAME_GUARD {
                    taken.percent(EMBER_SPIRIT_FLAME_GUARD_V.shield_pct_absorb.first().int())
                } else {
                    taken
                };
                let absorbed = absorb_capacity_barrier(
                    incoming,
                    effect,
                    (remaining, &mut held.damage_fraction),
                    &mut held.ticks_left,
                );
                let reflected = matches!(
                    spending,
                    BarrierSpend::Hit {
                        reflected: true,
                        ..
                    }
                );
                if absorbed > Damage::ZERO {
                    on_event(BarrierEvent::BarrierAbsorbed {
                        target,
                        effect,
                        absorbed,
                        reflected,
                        depleted: depleted_kit_barrier(held),
                    });
                }
                return taken.subtract(absorbed);
            }
            ModifierKind::ItemInvis {
                magic_barrier_left, ..
            } if tier == BarrierTier::Magical => {
                soak_capacity(magic_barrier_left, &mut held.damage_fraction, taken)
            }
            ModifierKind::RuneShield { left } | ModifierKind::ConsecratedBarrier { left, .. }
                if tier == BarrierTier::All =>
            {
                soak_capacity(left, &mut held.damage_fraction, taken)
            }
            _ => return taken,
        };
        taken.subtract(absorbed)
    }

    fn alloc_instance_id(&mut self) -> u32 {
        self.next_instance_id = self.next_instance_id.wrapping_add(1);
        if self.next_instance_id == 0 || self.next_instance_id >= 0x8000_0000 {
            self.next_instance_id = 1;
        }
        self.next_instance_id
    }

    pub fn insert(&mut self, target: Entity, mut row: Modifiers) -> Option<Modifiers> {
        row.invalidate_cache();
        row.assert_ids_in_sync();
        for id in &mut row.2.0 {
            if *id == 0 {
                *id = self.alloc_instance_id();
            }
        }
        for held in &mut row.0 {
            if let Some(index) = held.extra {
                let mut extra = *self.extras.get(index);
                extra.buff = extra
                    .buff
                    .map(|index| self.buffs.insert(*self.buffs.get(index)));
                extra.delta = extra
                    .delta
                    .map(|index| self.deltas.insert(*self.deltas.get(index)));
                if let BarrierStore::Pool(pool_id) = extra.barrier_store() {
                    self.attach_pool_ref(pool_id);
                }
                held.extra = Some(self.extras.insert(extra));
            }
        }
        let mut previous = self.rows.insert(target, row)?;
        for held in &mut previous.0 {
            self.release(held);
        }
        Some(previous)
    }

    pub fn extra(&self, held: &Modifier) -> &ModifierExtra {
        held.extra
            .map_or(&ModifierExtra::EMPTY, |index| self.extras.get(index))
    }

    pub fn extract_where(
        &mut self,
        target: Entity,
        mut remove: impl FnMut(&Modifier, &ModifierExtra) -> bool,
        removed: &mut Vec<Modifier>,
    ) -> usize {
        self.rows.get_mut(target).map_or(0, |row| {
            row.extract_where(
                |held| {
                    let extra = held
                        .extra
                        .map_or(&ModifierExtra::EMPTY, |index| self.extras.get(index));
                    remove(held, extra)
                },
                removed,
            )
        })
    }

    pub fn edit_extra(&mut self, target: Entity, at: usize, edit: impl FnOnce(&mut ModifierExtra)) {
        let held = &mut self.rows.get_mut(target).expect("modifier row").0[at];
        if let Some(index) = held.extra {
            edit(self.extras.get_mut(index));
        } else {
            let mut extra = ModifierExtra::default();
            edit(&mut extra);
            if extra != ModifierExtra::default() {
                held.extra = Some(self.extras.insert(extra));
            }
        }
    }

    pub fn edit_matching(
        &mut self,
        target: Entity,
        mut matches: impl FnMut(&Modifier) -> bool,
        mut edit: impl FnMut(&mut Modifier, &mut ModifierExtra),
    ) {
        let Some(row) = self.rows.get_mut(target) else {
            return;
        };
        row.invalidate_cache();
        for held in row.0.iter_mut().filter(|held| matches(held)) {
            if let Some(index) = held.extra {
                edit(held, self.extras.get_mut(index));
            } else {
                let mut extra = ModifierExtra::default();
                edit(held, &mut extra);
                if extra != ModifierExtra::default() {
                    held.extra = Some(self.extras.insert(extra));
                }
            }
            held.cached_effect = held.kind.effect_id();
        }
    }

    pub fn edit_matching_with_delta(
        &mut self,
        target: Entity,
        mut matches: impl FnMut(&Modifier) -> bool,
        mut edit: impl FnMut(&mut Modifier, &mut ModifierExtra, &mut StatDelta),
    ) {
        let Some(row) = self.rows.get_mut(target) else {
            return;
        };
        row.invalidate_cache();
        for held in row.0.iter_mut().filter(|held| matches(held)) {
            let mut extra = held
                .extra
                .map_or_else(ModifierExtra::default, |index| *self.extras.get(index));
            let mut delta = extra
                .delta
                .map_or(StatDelta::ZERO, |index| *self.deltas.get(index));
            let prev_delta = delta;
            let prev_extra = extra;
            edit(held, &mut extra, &mut delta);
            held.cached_effect = held.kind.effect_id();
            match &mut held.kind {
                ModifierKind::StatMod { slows, .. } => *slows = delta.is_slow(),
                ModifierKind::Stacks { slows, harmful, .. } => {
                    *slows = delta.is_slow();
                    *harmful = delta.armor_tenths < 0;
                }
                ModifierKind::Periodic { slows, .. } => *slows = delta.move_speed_bp < 0,
                _ => {}
            }
            if delta != prev_delta {
                match (extra.delta, delta != StatDelta::ZERO) {
                    (Some(idx), true) => *self.deltas.get_mut(idx) = delta,
                    (Some(idx), false) => {
                        self.deltas.remove(idx);
                        extra.delta = None;
                    }
                    (None, true) => extra.delta = Some(self.deltas.insert(delta)),
                    (None, false) => {}
                }
            }
            if extra != prev_extra {
                match (held.extra, extra != ModifierExtra::default()) {
                    (Some(idx), true) => *self.extras.get_mut(idx) = extra,
                    (Some(idx), false) => {
                        self.extras.remove(idx);
                        held.extra = None;
                    }
                    (None, true) => held.extra = Some(self.extras.insert(extra)),
                    (None, false) => {}
                }
            }
        }
    }

    pub fn remove_at(&mut self, target: Entity, index: usize) -> Option<Modifier> {
        let row = self.rows.get_mut(target)?;
        if index >= row.0.len() {
            return None;
        }
        row.invalidate_cache();
        let mut removed = row.remove_index(index);
        self.release(&mut removed);
        Some(removed)
    }

    /// Drops depleted barriers whose removal has no associated combat effect, releasing payloads.
    pub fn remove_depleted_barriers(&mut self, target: Entity) {
        self.retain_with_extra(target, |held, _| {
            !matches!(held.kind, ModifierKind::RuneShield { left } if left <= 0)
                && !matches!(held.kind, ModifierKind::ConsecratedBarrier { left, .. } if left <= 0)
                && !matches!(held.kind, ModifierKind::Barrier { effect, remaining, .. }
                    if remaining <= 0 && !barrier_refills(effect) && !depleted_kit_barrier(held))
        });
    }

    pub fn retain_with_extra(
        &mut self,
        target: Entity,
        mut retain: impl FnMut(&Modifier, &mut ModifierExtra) -> bool,
    ) -> bool {
        let Some(row) = self.rows.get_mut(target) else {
            return false;
        };
        row.invalidate_cache();
        let before = row.0.len();
        row.retain_in_lockstep(|held| {
            let Some(index) = held.extra else {
                return retain(held, &mut ModifierExtra::default());
            };
            let keep = retain(held, self.extras.get_mut(index));
            if !keep {
                Self::release_payload_with_pools(
                    &mut self.extras,
                    &mut self.buffs,
                    &mut self.deltas,
                    &mut self.pools,
                    index,
                );
            }
            keep
        });
        before != row.0.len()
    }

    pub fn tether_restoration(&mut self, target: Entity, active_only: bool) -> Option<&mut Fixed> {
        let index = self.rows.get(target)?.0.iter().find_map(|held| {
            if active_only && held.ticks_left == Some(0) {
                return None;
            }
            match self.runtime(held) {
                Some(ModifierRuntime::TetherRestoration(_)) => held.extra,
                _ => None,
            }
        })?;
        match self.extras.get_mut(index).runtime.as_mut() {
            Some(ModifierRuntime::TetherRestoration(pending)) => Some(pending),
            _ => unreachable!(),
        }
    }

    pub fn cached_radius(&self, held: &Modifier) -> Option<i32> {
        self.extra(held).cached_radius
    }

    pub fn runtime(&self, held: &Modifier) -> Option<ModifierRuntime> {
        self.extra(held).runtime
    }

    pub fn promise_ledger(&mut self, target: Entity) -> Option<&mut PromiseLedger> {
        let index = self
            .rows
            .get(target)?
            .active()
            .find_map(|held| match self.runtime(held) {
                Some(ModifierRuntime::FalsePromise(_)) => held.extra,
                _ => None,
            })?;
        match self.extras.get_mut(index).runtime.as_mut() {
            Some(ModifierRuntime::FalsePromise(ledger)) => Some(ledger),
            _ => unreachable!(),
        }
    }

    pub fn stat_buff(&self, held: &Modifier) -> Option<(Buff, u8)> {
        self.stat_buff_for(held, false)
    }

    /// What `held` changes on a melee or a `ranged` wearer.
    pub fn stat_buff_for(&self, held: &Modifier, ranged: bool) -> Option<(Buff, u8)> {
        match held.kind {
            ModifierKind::StatBuff { .. } => Some((self.buff(held), 1)),
            kind => kind.stat_buff_for(ranged),
        }
    }

    pub fn buff(&self, held: &Modifier) -> Buff {
        self.extra(held)
            .buff
            .map_or(Buff::EMPTY, |index| *self.buffs.get(index))
    }

    #[inline]
    pub fn delta(&self, held: &Modifier) -> StatDelta {
        self.extra(held)
            .delta
            .map_or(StatDelta::ZERO, |index| *self.deltas.get(index))
    }

    pub fn release(&mut self, held: &mut Modifier) {
        if let Some(index) = held.extra.take() {
            Self::release_payload_with_pools(
                &mut self.extras,
                &mut self.buffs,
                &mut self.deltas,
                &mut self.pools,
                index,
            );
        }
    }

    pub fn release_payload(
        extras: &mut PayloadSlab<ModifierExtra>,
        buffs: &mut PayloadSlab<Buff>,
        deltas: &mut PayloadSlab<StatDelta>,
        index: NonZeroU32,
    ) {
        let extra = extras.remove(index);
        if let Some(buff) = extra.buff {
            buffs.remove(buff);
        }
        if let Some(delta) = extra.delta {
            deltas.remove(delta);
        }
    }

    fn release_payload_with_pools(
        extras: &mut PayloadSlab<ModifierExtra>,
        buffs: &mut PayloadSlab<Buff>,
        deltas: &mut PayloadSlab<StatDelta>,
        pools: &mut Vec<BarrierPoolEntry>,
        index: NonZeroU32,
    ) {
        let extra = extras.remove(index);
        if let Some(buff) = extra.buff {
            buffs.remove(buff);
        }
        if let Some(delta) = extra.delta {
            deltas.remove(delta);
        }
        if let BarrierStore::Pool(pool_id) = extra.barrier_store() {
            Self::detach_pool_ref(pools, pool_id);
        }
    }

    pub fn renewable(
        &mut self,
        target: Entity,
        fresh: &Modifier,
        input: &ModifierWithExtra,
    ) -> Option<&mut Modifier> {
        let row = self.rows.get_mut_untracked(target)?;
        let only = row.renewable_index(fresh, input.extra.runtime, |held| {
            held.extra.and_then(|index| self.extras.get(index).runtime)
        })?;
        let held = &row.0[only];
        let mut extra = held
            .extra
            .map_or_else(ModifierExtra::default, |index| *self.extras.get(index));
        let buff = extra.buff.take().map(|index| self.buffs.get(index));
        let delta = extra.delta.take().map(|index| self.deltas.get(index));
        let input_buff = input.buff.as_ref().filter(|buff| **buff != Buff::EMPTY);
        let input_delta = input
            .delta
            .as_ref()
            .filter(|delta| **delta != StatDelta::ZERO);
        if extra == input.extra && buff == input_buff && delta == input_delta {
            row.invalidate_cache();
            Some(&mut row.0[only])
        } else {
            None
        }
    }

    /// Copies a live modifier and its payload for independent application.
    pub fn input_from(&self, mut modifier: Modifier) -> ModifierWithExtra {
        let mut extra = *self.extra(&modifier);
        let buff = extra.buff.take().map(|index| *self.buffs.get(index));
        let delta = extra.delta.take().map(|index| *self.deltas.get(index));
        modifier.extra = None;
        ModifierWithExtra {
            modifier,
            extra,
            buff,
            delta,
        }
    }

    pub fn put(&mut self, target: Entity, input: ModifierWithExtra) -> Option<Modifier> {
        let mut replaced = Vec::new();
        let displaced = self.put_with_replaced(target, input, &mut replaced);
        for mut old in replaced {
            self.release(&mut old);
        }
        displaced
    }

    /// Inserts `input` on `target`, appending any replaced instances to `replaced` (with their
    /// payloads still attached until the caller calls [`Self::release`]) and returning any
    /// capacity-evicted modifier.
    pub fn put_with_replaced(
        &mut self,
        target: Entity,
        mut input: ModifierWithExtra,
        replaced: &mut Vec<Modifier>,
    ) -> Option<Modifier> {
        let already_due = self.rows.stat_changed(target.index());
        let already_replaced = replaced.len();
        let row = self.rows.get_mut(target)?;
        let stood_last = row.0.last().copied();
        if self.walked_this_tick {
            input
                .modifier
                .flags
                .set(ModifierFlags::APPLIED_AFTER_WALK, true);
        }
        input.modifier.extra = None;
        if input.extra.barrier_maximum == 0 {
            input.extra.barrier_maximum =
                kind_barrier(input.modifier.kind).map_or(0, |(_, whole)| whole);
        }
        input.extra.buff = input
            .buff
            .filter(|buff| *buff != Buff::EMPTY)
            .map(|buff| self.buffs.insert(buff));
        input.extra.delta = input
            .delta
            .filter(|delta| *delta != StatDelta::ZERO)
            .map(|delta| self.deltas.insert(delta));
        if input.extra != ModifierExtra::default() {
            input.modifier.extra = Some(self.extras.insert(input.extra));
        }

        let pool_to_attach = input.extra.barrier_store().pool_id();
        let next_id = &mut self.next_instance_id;
        let (admitted, displaced) = row.put_with(
            input.modifier,
            input.extra.runtime,
            |held| held.extra.and_then(|index| self.extras.get(index).runtime),
            |held| replaced.push(held),
            || {
                *next_id = next_id.wrapping_add(1);
                if *next_id == 0 || *next_id >= 0x8000_0000 {
                    *next_id = 1;
                }
                *next_id
            },
        );
        if admitted {
            if let Some(pool_id) = pool_to_attach {
                self.attach_pool_ref(pool_id);
            }
        } else if let Some(index) = input.modifier.extra.take() {
            Self::release_payload(&mut self.extras, &mut self.buffs, &mut self.deltas, index);
        }
        // Stats go by the order of a row, too: the new one stands last, so the old one must have.
        if !already_due
            && admitted
            && displaced.is_none()
            && let [old] = replaced[already_replaced..]
            && stood_last == Some(old)
            && self.only_changed_hands(&old, &input.modifier)
        {
            self.rows.clear_stat_change(target.index());
        }
        displaced
    }

    /// Whether the stats of a wearer cannot tell `new` from the `old` it replaced, as of an aura that passes from one
    /// carrier to an equal one on every tick.
    fn only_changed_hands(&self, old: &Modifier, new: &Modifier) -> bool {
        let same = *old
            == Modifier {
                source: old.source,
                ticks_left: old.ticks_left,
                ticks_total: old.ticks_total,
                extra: old.extra,
                ..*new
            };
        let bare = |held: &Modifier| ModifierExtra {
            buff: None,
            delta: None,
            ..*self.extra(held)
        };
        same && old.ticks_left != Some(0)
            && new.ticks_left != Some(0)
            && !new.clock_is_a_stat_input()
            && !new.stats_read_its_source()
            && bare(old) == bare(new)
            && self.buff(old) == self.buff(new)
            && self.delta(old) == self.delta(new)
            && (!new.is_breakable() || self.same_break(old, new))
    }

    /// Whether a Break holds on neither carrier or on both, as it did when the wearer's stats were last settled: the old
    /// carrier's own row has not changed since.
    fn same_break(&self, old: &Modifier, new: &Modifier) -> bool {
        let changed = old.source.is_some_and(|carrier| {
            let slot = carrier.index();
            self.rows.stat_changed(slot) || self.settled_alone.contains(slot)
        });
        !changed && disabled_in(&self.rows, old) == disabled_in(&self.rows, new)
    }

    pub fn set_count(
        &mut self,
        of: fn(u32) -> ModifierKind,
        count: u32,
        (target, ability): (Entity, AbilityId),
    ) {
        let Some(row) = self.rows.get_mut(target) else {
            return;
        };
        row.invalidate_cache();
        match (row.count_position(of(0)), count) {
            (Some(at), 0) => {
                let mut held = row.remove_index(at);
                self.release(&mut held);
            }
            (Some(at), _) => {
                let kind = of(count);
                row.0[at].kind = kind;
                row.0[at].cached_effect = kind.effect_id();
            }
            (None, 0) => {}
            (None, _) => self.put_raw(
                target,
                Modifier::new(
                    of(count),
                    Some(target),
                    Some(Inflictor::Ability(ability)),
                    None,
                ),
            ),
        }
    }

    /// Puts an already admitted modifier from combat code, which has already resolved its duration.
    pub fn put_raw(&mut self, target: Entity, modifier: impl Into<ModifierWithExtra>) {
        if let Some(mut displaced) = self.put(target, modifier.into()) {
            self.release(&mut displaced);
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub fn assert_payload_accounting(&self) {
        let mut live_extras = 0usize;
        let mut live_buffs = 0usize;
        let mut live_deltas = 0usize;
        for (_, row) in self.rows.iter() {
            for held in &row.0 {
                if let Some(extra_idx) = held.extra {
                    live_extras += 1;
                    let extra = self.extras.get(extra_idx);
                    if let Some(buff_idx) = extra.buff {
                        live_buffs += 1;
                        let _ = self.buffs.get(buff_idx);
                    }
                    if let Some(delta_idx) = extra.delta {
                        live_deltas += 1;
                        let _ = self.deltas.get(delta_idx);
                    }
                }
            }
        }
        assert_eq!(
            live_extras,
            self.extras.occupied_count(),
            "ModifierExtra slab leak: {live_extras} live handles vs {} occupied slots",
            self.extras.occupied_count()
        );
        assert_eq!(
            live_buffs,
            self.buffs.occupied_count(),
            "Buff slab leak: {live_buffs} live handles vs {} occupied slots",
            self.buffs.occupied_count()
        );
        assert_eq!(
            live_deltas,
            self.deltas.occupied_count(),
            "StatDelta slab leak: {live_deltas} live handles vs {} occupied slots",
            self.deltas.occupied_count()
        );
        for (_, row) in self.rows.iter() {
            for held in &row.0 {
                if let BarrierStore::Pool(pool_id) = self.extra(held).barrier_store() {
                    assert!(
                        self.pools.iter().any(|entry| entry.id == pool_id),
                        "modifier references missing BarrierPool {pool_id:?}"
                    );
                }
            }
        }
        for entry in &self.pools {
            let live_refs = self
                .rows
                .iter()
                .flat_map(|(_, row)| row.0.iter())
                .filter(|held| self.extra(held).barrier_store() == BarrierStore::Pool(entry.id))
                .count();
            assert_eq!(
                live_refs,
                usize::from(entry.attached),
                "BarrierPool {:?} refcount mismatch: {live_refs} live modifiers vs attached={}",
                entry.id,
                entry.attached
            );
            if entry.standalone_inflictor.is_none() {
                assert!(
                    entry.attached > 0,
                    "leaked unattached BarrierPool {:?}",
                    entry.id
                );
            }
        }
    }

    pub fn hash_row(&self, entity: Entity, tag: u8, fnv: &mut crate::engine::Fnv) {
        if let Some(row) = self.rows.get(entity) {
            fnv.u8(tag);
            row.0.len().state_hash(fnv);
            for held in &row.0 {
                let extra = self.extra(held);
                let buff = extra
                    .buff
                    .map_or(&Buff::EMPTY, |index| self.buffs.get(index));
                let delta = extra
                    .delta
                    .map_or(&StatDelta::ZERO, |index| self.deltas.get(index));
                held.hash_with_extra(fnv, extra, buff, delta);
                if let BarrierStore::Pool(pool_id) = extra.barrier_store()
                    && let Some(entry) = self.pools.iter().find(|entry| entry.id == pool_id)
                {
                    fnv.u8(0xDA);
                    entry.pool.state_hash(fnv);
                    fnv.u8(barrier_kind_tag(entry.kind));
                }
            }
        }
        for entry in self
            .pools
            .iter()
            .filter(|entry| entry.standalone_inflictor.is_some() && entry.has_bearer(entity))
        {
            fnv.u8(0xDB);
            entry.pool.state_hash(fnv);
            fnv.u8(barrier_kind_tag(entry.kind));
            entry.standalone_inflictor.state_hash(fnv);
        }
    }
}

impl StateHash for Modifier {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        assert!(
            self.extra.is_none(),
            "stored modifier requires its payload for hashing"
        );
        self.hash_with_extra(fnv, &ModifierExtra::EMPTY, &Buff::EMPTY, &StatDelta::ZERO);
    }
}

impl Modifier {
    pub fn with_damage_fraction(mut self, fraction: u16) -> Self {
        self.damage_fraction = fraction;
        self
    }

    pub fn damage_amount(whole: i32, fraction: u16) -> dotaoss_core::Damage {
        dotaoss_core::Damage::whole(whole).subtract(dotaoss_core::Damage::fixed(
            dotaoss_proto::Fixed {
                raw: i32::from(fraction),
            },
        ))
    }

    pub fn split_damage_amount(amount: dotaoss_core::Damage) -> (i32, u16) {
        let whole = amount.ceil();
        let fraction = dotaoss_core::Damage::whole(whole)
            .subtract(amount)
            .health()
            .raw;
        (whole, fraction as u16)
    }

    pub fn hash_with_delta(&self, delta: &StatDelta, fnv: &mut crate::engine::Fnv) {
        assert!(
            self.extra.is_none(),
            "stored modifier requires its payload for hashing"
        );
        self.hash_with_extra(fnv, &ModifierExtra::EMPTY, &Buff::EMPTY, delta);
    }

    pub fn hash_with_extra(
        &self,
        fnv: &mut crate::engine::Fnv,
        extra: &ModifierExtra,
        buff: &Buff,
        delta: &StatDelta,
    ) {
        match self.kind {
            ModifierKind::StatBuff {
                effect,
                undispellable,
                ..
            } => {
                crate::game::hash::hash_stat_buff(effect, buff, undispellable, fnv);
            }
            ModifierKind::StatMod {
                effect,
                stackable,
                flags,
                ..
            } => {
                crate::game::hash::hash_stat_mod(effect, stackable, delta, flags, fnv);
            }
            ModifierKind::Periodic {
                effect,
                rhythm,
                amount,
                kind,
                is_heal,
                lethal,
                since,
                flags,
                ..
            } => {
                crate::game::hash::hash_periodic(
                    effect, rhythm, amount, kind, is_heal, lethal, since, delta, flags, fnv,
                );
            }
            ModifierKind::Stacks {
                effect,
                dispel,
                stacks,
                max_stacks,
                ..
            } => {
                crate::game::hash::hash_stacks(effect, dispel, stacks, max_stacks, delta, fnv);
            }
            ModifierKind::ColdFeet {
                break_dist,
                dps,
                slow_pct,
                stun_ticks,
                leashed,
                since,
            } => {
                let origin = match extra.runtime {
                    Some(ModifierRuntime::ColdFeetOrigin(pos)) => pos,
                    _ => dotaoss_proto::Vec2::ZERO,
                };
                crate::game::hash::hash_cold_feet(
                    origin, break_dist, dps, slow_pct, stun_ticks, leashed, since, fnv,
                );
            }
            _ => {
                self.kind.state_hash(fnv);
            }
        }
        self.source.state_hash(fnv);
        self.inflictor.state_hash(fnv);
        self.ticks_left.state_hash(fnv);
        self.ticks_total.state_hash(fnv);
        ModifierFlags(self.flags.0 & !ModifierFlags::ALLEGIANCE_MASK).state_hash(fnv);
        let allegiance = self.explicit_allegiance();
        if allegiance.is_some() {
            fnv.u8(0xB6);
            allegiance.state_hash(fnv);
        }
        if extra.cached_radius.is_some() {
            fnv.u8(0xB5);
            extra.cached_radius.state_hash(fnv);
        }
        if extra.move_speed_bp != 0 || extra.echo_stomp_sleep.is_some() {
            fnv.u8(0x5A);
            extra.move_speed_bp.state_hash(fnv);
            extra.echo_stomp_sleep.state_hash(fnv);
        }
        if extra.attack_speed_flat != Fixed::ZERO
            || extra.move_speed_flat != Fixed::ZERO
            || extra.slow_resist_bp != 0
            || extra.hp_regen != Fixed::ZERO
        {
            fnv.u8(0xD7);
            extra.attack_speed_flat.state_hash(fnv);
            extra.move_speed_flat.state_hash(fnv);
            extra.slow_resist_bp.state_hash(fnv);
            extra.hp_regen.state_hash(fnv);
        }
        if let ModifierKind::Periodic {
            rhythm: Rhythm::Every(period),
            ..
        } = self.kind
        {
            crate::game::hash::hash_period_fraction(period, fnv);
        }
        if let Some(ModifierRuntime::AttackTimeCut(ms)) = extra.runtime {
            fnv.u8(0xD6);
            ms.state_hash(fnv);
        }
        if extra.periodic_first_beat != 0 {
            fnv.u8(0xD4);
            extra.periodic_first_beat.state_hash(fnv);
        }
        if self.damage_fraction != 0 {
            fnv.u8(0xD5);
            self.damage_fraction.state_hash(fnv);
        }
        if extra.barrier_maximum != 0 {
            fnv.u8(0xD3);
            extra.barrier_maximum.state_hash(fnv);
        }
        if extra.magic_resist_bp != 0 {
            fnv.u8(0xD8);
            extra.magic_resist_bp.state_hash(fnv);
        }
        if extra.runtime.is_some()
            && !matches!(
                extra.runtime,
                Some(
                    ModifierRuntime::ColdFeetOrigin(_)
                        | ModifierRuntime::AttackTimeCut(_)
                        | ModifierRuntime::BarrierPool(_)
                )
            )
        {
            fnv.u8(0x5E);
            extra.runtime.state_hash(fnv);
        }
        if extra.origin != crate::game::CastOrigin::Primary {
            fnv.u8(0xD9);
            extra.origin.state_hash(fnv);
        }
    }
}

#[cfg(test)]
mod effect_seam_tests {
    use super::*;
    use dotaoss_proto::EffectId;

    /// Whether the stats of a settled wearer are due once `second` lays on it, too, what it wears from `first`.
    fn due_after_handover(
        laid: impl Fn(Entity) -> ModifierWithExtra,
        meanwhile: impl FnOnce(&mut ModifierTable, Entity, Entity),
    ) -> bool {
        let mut units = crate::engine::EntityAllocator::new();
        let [first, second, wearer] = [units.alloc(), units.alloc(), units.alloc()];
        let mut table = ModifierTable::stat_and_index_tracked();
        for unit in [first, second, wearer] {
            table.insert(unit, Modifiers::default());
        }
        table.put_raw(wearer, laid(first));
        table.clear_stat_changes();
        meanwhile(&mut table, first, wearer);
        table.put_raw(wearer, laid(second));
        table.assert_payload_accounting();
        let worn = table.get(wearer).expect("a row").last().expect("an aura");
        assert_eq!(worn.source, Some(second));
        table.stat_changed(wearer.index())
    }

    fn aura(effect: EffectId, armor_tenths: i16, carrier: Entity) -> ModifierWithExtra {
        let mut delta = StatDelta::ZERO;
        delta.armor_tenths = armor_tenths;
        let kind = ModifierKind::stat_mod(effect, delta, dotaoss_core::ModFlags::NONE);
        Modifier::from_delta(kind, Some(carrier), None, Some(15))
    }

    const PLAIN: EffectId = EffectId::VENGEANCE_AURA;

    fn breaks(table: &mut ModifierTable, unit: Entity) {
        let broken = ModifierKind::Control {
            control: dotaoss_core::Control::Break,
            effect: EffectId::BROKEN,
        };
        table.put_raw(unit, Modifier::new(broken, None, None, Some(30)));
    }

    #[test]
    fn an_aura_that_passes_between_equal_carriers_leaves_stats_settled() {
        assert!(!due_after_handover(|by| aura(PLAIN, 30, by), |_, _, _| ()));
        assert!(!due_after_handover(
            |by| aura(PLAIN, 30, by).with_breakable(true),
            |_, _, _| ()
        ));
    }

    #[test]
    fn an_aura_from_an_unequal_carrier_makes_stats_due() {
        let armor = std::cell::Cell::new(10);
        let growing = |by| aura(PLAIN, armor.replace(20), by);
        assert!(due_after_handover(growing, |_, _, _| ()));
    }

    #[test]
    fn an_expired_replacement_aura_makes_stats_due() {
        let ticks = std::cell::Cell::new(Some(15));
        let expiring = |by| {
            let mut next = aura(PLAIN, 30, by);
            next.modifier.ticks_left = ticks.replace(Some(0)).into();
            next
        };
        assert!(due_after_handover(expiring, |_, _, _| ()));
    }

    #[test]
    fn an_aura_that_moves_past_another_modifier_makes_stats_due() {
        let above = |table: &mut ModifierTable, _, wearer| {
            breaks(table, wearer);
            table.clear_stat_changes();
        };
        assert!(due_after_handover(|by| aura(PLAIN, 30, by), above));
    }

    #[test]
    fn what_was_due_before_an_aura_changed_hands_stays_due() {
        let opened = |table: &mut ModifierTable, _, wearer| table.mark_changed(wearer);
        assert!(due_after_handover(|by| aura(PLAIN, 30, by), opened));
    }

    #[test]
    fn a_break_on_the_old_carrier_makes_stats_due_when_its_aura_changes_hands() {
        let breakable = |by| aura(PLAIN, 30, by).with_breakable(true);
        // It is broken still; it was until this tick; and it was, and its own stats are settled since.
        assert!(due_after_handover(breakable, |table, first, _| breaks(
            table, first
        )));
        let lifted = |table: &mut ModifierTable, first: Entity| {
            breaks(table, first);
            table.clear_stat_changes();
            table.remove_at(first, 0);
        };
        assert!(due_after_handover(breakable, |table, first, _| lifted(
            table, first
        )));
        assert!(due_after_handover(breakable, |table, first, _| {
            lifted(table, first);
            table.clear_stat_change(first.index());
        }));
    }

    #[test]
    fn an_effect_whose_stats_read_their_source_makes_them_due_when_it_changes_hands() {
        for effect in [
            EffectId::MARCI_BODYGUARDED,
            EffectId::STICKY_NAPALM,
            EffectId::CORROSIVE_WEAPONRY,
            EffectId::LYCAN_WOLF,
            EffectId::BEX_COSMIC_HORROR_BEHAVIOR,
            EffectId::LUNAR_BLESSING,
            EffectId::PRECISION_AURA_BUFF,
        ] {
            let due = due_after_handover(|by| aura(effect, 30, by), |_, _, _| ());
            assert!(due, "{effect:?}");
        }
        // Each source keeps its own Ink Trail, so it never changes hands.
        assert!(
            dotaoss_core::effect_def(EffectId::INK_TRAIL_DEBUFF).is_some_and(|row| {
                row.stats_read_source && row.stack_policy() == StackPolicy::PerSource
            })
        );
    }

    #[test]
    fn whatever_steers_its_wearer_marks_it_for_as_long_as_it_is_worn() {
        use dotaoss_core::State;
        let compelling = State::FEARED.union(State::TAUNTED);
        let steering: Vec<EffectId> = dotaoss_core::EFFECTS
            .iter()
            .filter(|row| row.steers_movement || row.states.always.intersects(compelling))
            .map(|row| row.id)
            .collect();
        for effect in [
            EffectId::AETHER_REMNANT_PULL,
            EffectId::PUDGE_SWALLOW_HIDE,
            EffectId::DARK_WILLOW_FEAR,
            EffectId::HUSKAR_LIFE_BREAK_TAUNT,
        ] {
            assert!(steering.contains(&effect), "{effect:?}");
        }

        let mut units = crate::engine::EntityAllocator::new();
        let unit = units.alloc();
        let mut table = ModifierTable::stat_and_index_tracked();
        table.insert(unit, Modifiers::default());
        let worn = |effect| {
            let state = ModifierKind::state(effect, dotaoss_core::ModFlags::NONE);
            Modifier::from_delta(state, None, None, Some(30))
        };
        table.put_raw(unit, worn(EffectId::VENGEANCE_AURA));
        let steered = |table: &ModifierTable| table.get(unit).expect("a row").state_cache().steered;
        assert!(!steered(&table));
        for effect in steering {
            table.put_raw(unit, worn(effect));
            assert!(steered(&table), "{effect:?}");
            table.remove_at(unit, 1);
            assert!(!steered(&table), "{effect:?}");
        }
    }

    #[test]
    fn modifier_step_clock_handles_set_refresh_extend_and_hold() {
        let mut held = Modifier::new(ModifierKind::Stunned, None, None, Some(60));
        held.ticks_left = OptTicks::some(20);

        held.step_clock(ClockStep::Hold);
        assert_eq!(
            (held.ticks_left.get(), held.ticks_total.get()),
            (Some(20), Some(60))
        );

        held.step_clock(ClockStep::Refresh);
        assert_eq!(
            (held.ticks_left.get(), held.ticks_total.get()),
            (Some(60), Some(60))
        );

        held.ticks_left = OptTicks::some(25);
        held.step_clock(ClockStep::Extend(Ticks::new(15)));
        assert_eq!(
            (held.ticks_left.get(), held.ticks_total.get()),
            (Some(40), Some(75))
        );

        held.step_clock(ClockStep::Set(Ticks::new(90)));
        assert_eq!(
            (held.ticks_left.get(), held.ticks_total.get()),
            (Some(90), Some(90))
        );
    }

    #[test]
    fn battle_hunger_preserves_per_source_base_and_shard_multiple_override() {
        let base = ModifierKind::BattleHunger {
            tick_damage: 10,
            slow_pct: 12,
            since: 0,
            facing_away: false,
            stacks_independently: false,
        };
        let shard = ModifierKind::BattleHunger {
            tick_damage: 10,
            slow_pct: 12,
            since: 0,
            facing_away: false,
            stacks_independently: true,
        };
        assert_eq!(
            stack_policy(base, EffectId::BATTLE_HUNGER),
            StackPolicy::PerSource
        );
        assert_eq!(
            stack_policy(shard, EffectId::BATTLE_HUNGER),
            StackPolicy::Multiple
        );
    }

    #[test]
    fn neutral_per_source_and_vile_phial_policies_match_runtime() {
        assert_eq!(
            stack_policy(
                ModifierKind::Spell {
                    ability: NeutralAbility::DragonhideAura,
                    level: 1,
                    amount: 0,
                },
                EffectId(41),
            ),
            StackPolicy::PerSource
        );
        assert_eq!(
            stack_policy(
                ModifierKind::VilePhialCounter {
                    stacks: 1,
                    max_potency_bp: 10_000,
                },
                EffectId::VILE_PHIAL_COUNTER,
            ),
            StackPolicy::Replace
        );
    }
}
