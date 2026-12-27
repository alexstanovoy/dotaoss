//! Validated wire newtypes and bounded scalar primitives.
//!
//! Every type in this module enforces its protocol domain during deserialization and at
//! construction, so out-of-domain values fail decoding instead of reaching match simulation.

use core::fmt;

use serde::de::{Error as DeError, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    Fixed, HERO_ITEM_SLOTS, ItemSlot, MAX_CHEAT_EXPERIENCE, MAX_CHEAT_GAME_TIME_SECS,
    MAX_CHEAT_HIT_DAMAGE, MAX_CHEAT_MADSTONE, MAX_CHEAT_VITALS, MAX_MODIFIER_TICKS,
    MAX_NEUTRAL_ARTIFACTS, MAX_NEUTRAL_ENCHANTMENTS, MAX_SEATS, ModifierSpec, STASH_SLOTS, SlotId,
    Ticks, UnitKind, Vec2, modifier_ticks_bounded,
};

/// Maximum coordinate along either map axis, in world units (`0..=MAP_EXTENT`).
pub const MAP_EXTENT: i32 = 18_432;

/// Maximum absolute gold delta accepted by [`crate::Cheat::Gold`] and [`crate::Cheat::ReliableGold`].
pub const MAX_CHEAT_GOLD: i32 = 99_999;
/// Maximum unattributed damage accepted by [`crate::Cheat::Damage`].
pub const MAX_CHEAT_DAMAGE: u16 = 1_000;
/// Maximum health or mana basis points accepted by [`crate::Cheat::Restore`].
pub const MAX_CHEAT_RESTORE_BP: u16 = 10_000;
/// Maximum 1-based neutral item tier accepted by [`crate::Cheat::EquipNeutral`].
pub const MAX_NEUTRAL_TIER: u8 = 4;
/// Number of entries in a unit's full ability book addressable by [`crate::Cheat::LearnAbility`].
pub const MAX_ABILITY_LIST_SLOTS: usize = 32;

/// Returned when constructing a bounded protocol value outside its legal domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfBoundsError {
    kind: &'static str,
}

impl OutOfBoundsError {
    pub(crate) const fn new(kind: &'static str) -> Self {
        Self { kind }
    }
}

impl fmt::Display for OutOfBoundsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} value out of protocol bounds", self.kind)
    }
}

impl core::error::Error for OutOfBoundsError {}

/// An `i32` guaranteed to lie in `MIN..=MAX`. Serializes identically to `i32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BoundedI32<const MIN: i32, const MAX: i32>(i32);

impl<const MIN: i32, const MAX: i32> BoundedI32<MIN, MAX> {
    pub const MIN: i32 = MIN;
    pub const MAX: i32 = MAX;

    pub const fn new(value: i32) -> Option<Self> {
        if value >= MIN && value <= MAX {
            Some(Self(value))
        } else {
            None
        }
    }

    /// Compile-time checked constructor; fails to compile if `V` is outside `MIN..=MAX`.
    pub const fn of<const V: i32>() -> Self {
        const { assert!(V >= MIN && V <= MAX) }
        Self(V)
    }

    pub const fn clamped(value: i32) -> Self {
        const { assert!(MIN <= MAX) }
        if value < MIN {
            Self(MIN)
        } else if value > MAX {
            Self(MAX)
        } else {
            Self(value)
        }
    }

    pub const fn get(self) -> i32 {
        self.0
    }
}

impl<const MIN: i32, const MAX: i32> TryFrom<i32> for BoundedI32<MIN, MAX> {
    type Error = OutOfBoundsError;

    fn try_from(value: i32) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("BoundedI32"))
    }
}

impl<const MIN: i32, const MAX: i32> From<BoundedI32<MIN, MAX>> for i32 {
    fn from(value: BoundedI32<MIN, MAX>) -> Self {
        value.0
    }
}

impl<const MIN: i32, const MAX: i32> Serialize for BoundedI32<MIN, MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i32(self.0)
    }
}

impl<'de, const MIN: i32, const MAX: i32> Deserialize<'de> for BoundedI32<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = i32::deserialize(deserializer)?;
        Self::new(value)
            .ok_or_else(|| D::Error::custom(format_args!("value {value} outside {MIN}..={MAX}")))
    }
}

/// A `u32` guaranteed to lie in `MIN..=MAX`. Serializes identically to `u32`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BoundedU32<const MIN: u32, const MAX: u32>(u32);

impl<const MIN: u32, const MAX: u32> BoundedU32<MIN, MAX> {
    pub const MIN: u32 = MIN;
    pub const MAX: u32 = MAX;

    pub const fn new(value: u32) -> Option<Self> {
        if value >= MIN && value <= MAX {
            Some(Self(value))
        } else {
            None
        }
    }

    /// Compile-time checked constructor; fails to compile if `V` is outside `MIN..=MAX`.
    pub const fn of<const V: u32>() -> Self {
        const { assert!(V >= MIN && V <= MAX) }
        Self(V)
    }

    pub const fn clamped(value: u32) -> Self {
        const { assert!(MIN <= MAX) }
        if value < MIN {
            Self(MIN)
        } else if value > MAX {
            Self(MAX)
        } else {
            Self(value)
        }
    }

    pub const fn get(self) -> u32 {
        self.0
    }

    /// Infallible conversion to `i32`, statically checked at compile time that `MAX <= i32::MAX`.
    #[expect(
        clippy::cast_possible_wrap,
        reason = "const assert guarantees MAX <= i32::MAX as u32"
    )]
    pub const fn as_i32(self) -> i32 {
        const { assert!(MAX <= i32::MAX as u32) }
        self.0 as i32
    }
}

impl<const MIN: u32, const MAX: u32> TryFrom<u32> for BoundedU32<MIN, MAX> {
    type Error = OutOfBoundsError;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("BoundedU32"))
    }
}

impl<const MIN: u32, const MAX: u32> From<BoundedU32<MIN, MAX>> for u32 {
    fn from(value: BoundedU32<MIN, MAX>) -> Self {
        value.0
    }
}

impl<const MIN: u32, const MAX: u32> Serialize for BoundedU32<MIN, MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(self.0)
    }
}

impl<'de, const MIN: u32, const MAX: u32> Deserialize<'de> for BoundedU32<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u32::deserialize(deserializer)?;
        Self::new(value)
            .ok_or_else(|| D::Error::custom(format_args!("value {value} outside {MIN}..={MAX}")))
    }
}

/// A `u16` guaranteed to lie in `MIN..=MAX`. Serializes identically to `u16`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BoundedU16<const MIN: u16, const MAX: u16>(u16);

impl<const MIN: u16, const MAX: u16> BoundedU16<MIN, MAX> {
    pub const MIN: u16 = MIN;
    pub const MAX: u16 = MAX;

    pub const fn new(value: u16) -> Option<Self> {
        if value >= MIN && value <= MAX {
            Some(Self(value))
        } else {
            None
        }
    }

    /// Compile-time checked constructor; fails to compile if `V` is outside `MIN..=MAX`.
    pub const fn of<const V: u16>() -> Self {
        const { assert!(V >= MIN && V <= MAX) }
        Self(V)
    }

    pub const fn clamped(value: u16) -> Self {
        const { assert!(MIN <= MAX) }
        if value < MIN {
            Self(MIN)
        } else if value > MAX {
            Self(MAX)
        } else {
            Self(value)
        }
    }

    pub const fn get(self) -> u16 {
        self.0
    }
}

impl<const MIN: u16, const MAX: u16> TryFrom<u16> for BoundedU16<MIN, MAX> {
    type Error = OutOfBoundsError;

    fn try_from(value: u16) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("BoundedU16"))
    }
}

impl<const MIN: u16, const MAX: u16> From<BoundedU16<MIN, MAX>> for u16 {
    fn from(value: BoundedU16<MIN, MAX>) -> Self {
        value.0
    }
}

impl<const MIN: u16, const MAX: u16> Serialize for BoundedU16<MIN, MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u16(self.0)
    }
}

impl<'de, const MIN: u16, const MAX: u16> Deserialize<'de> for BoundedU16<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u16::deserialize(deserializer)?;
        Self::new(value)
            .ok_or_else(|| D::Error::custom(format_args!("value {value} outside {MIN}..={MAX}")))
    }
}

/// A `u8` guaranteed to lie in `MIN..=MAX`. Serializes identically to `u8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BoundedU8<const MIN: u8, const MAX: u8>(u8);

impl<const MIN: u8, const MAX: u8> BoundedU8<MIN, MAX> {
    pub const MIN: u8 = MIN;
    pub const MAX: u8 = MAX;

    pub const fn new(value: u8) -> Option<Self> {
        if value >= MIN && value <= MAX {
            Some(Self(value))
        } else {
            None
        }
    }

    /// Compile-time checked constructor; fails to compile if `V` is outside `MIN..=MAX`.
    pub const fn of<const V: u8>() -> Self {
        const { assert!(V >= MIN && V <= MAX) }
        Self(V)
    }

    pub const fn clamped(value: u8) -> Self {
        const { assert!(MIN <= MAX) }
        if value < MIN {
            Self(MIN)
        } else if value > MAX {
            Self(MAX)
        } else {
            Self(value)
        }
    }

    pub const fn get(self) -> u8 {
        self.0
    }
}

impl<const MIN: u8, const MAX: u8> TryFrom<u8> for BoundedU8<MIN, MAX> {
    type Error = OutOfBoundsError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("BoundedU8"))
    }
}

impl<const MIN: u8, const MAX: u8> From<BoundedU8<MIN, MAX>> for u8 {
    fn from(value: BoundedU8<MIN, MAX>) -> Self {
        value.0
    }
}

impl<const MIN: u8, const MAX: u8> Serialize for BoundedU8<MIN, MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u8(self.0)
    }
}

impl<'de, const MIN: u8, const MAX: u8> Deserialize<'de> for BoundedU8<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = u8::deserialize(deserializer)?;
        Self::new(value)
            .ok_or_else(|| D::Error::custom(format_args!("value {value} outside {MIN}..={MAX}")))
    }
}

/// Gold delta accepted by [`crate::Cheat::Gold`] and [`crate::Cheat::ReliableGold`].
pub type CheatGold = BoundedI32<{ -MAX_CHEAT_GOLD }, MAX_CHEAT_GOLD>;
/// Experience amount accepted by [`crate::Cheat::Experience`].
pub type CheatExperience = BoundedU32<1, MAX_CHEAT_EXPERIENCE>;
/// Madstone amount accepted by [`crate::Cheat::Madstone`].
pub type CheatMadstone = BoundedU16<1, MAX_CHEAT_MADSTONE>;
/// Target game time in seconds accepted by [`crate::Cheat::SetGameTime`].
pub type CheatGameTime = BoundedU32<0, MAX_CHEAT_GAME_TIME_SECS>;
/// Health percentage (`1..=100`) accepted by [`crate::Cheat::SetPools`].
pub type CheatHealthPct = BoundedU8<1, 100>;
/// Mana percentage (`0..=100`) accepted by [`crate::Cheat::SetPools`].
pub type CheatManaPct = BoundedU8<0, 100>;
/// Unattributed damage (`1..=1000`) accepted by [`crate::Cheat::Damage`].
pub type CheatDamage = BoundedU16<1, MAX_CHEAT_DAMAGE>;
/// Damage amount (`1..=MAX_CHEAT_HIT_DAMAGE`) accepted by [`crate::Cheat::Hit`].
pub type CheatHitDamage = BoundedU32<1, MAX_CHEAT_HIT_DAMAGE>;
/// Restore basis points (`0..=10_000`) accepted by [`crate::Cheat::Restore`].
pub type CheatRestoreBp = BoundedU16<0, MAX_CHEAT_RESTORE_BP>;
/// Health target (`1..=MAX_CHEAT_VITALS`) accepted by [`crate::Cheat::SetVitals`].
pub type CheatHp = BoundedI32<1, MAX_CHEAT_VITALS>;
/// Mana target (`0..=MAX_CHEAT_VITALS`) accepted by [`crate::Cheat::SetVitals`].
pub type CheatMana = BoundedI32<0, MAX_CHEAT_VITALS>;
/// 1-based neutral item tier (`1..=4`) accepted by [`crate::Cheat::EquipNeutral`].
pub type CheatNeutralTier = BoundedU8<1, MAX_NEUTRAL_TIER>;

/// Helper to deserialize a newtype struct wrapping `Inner` and validate it via `validate`.
pub(crate) fn deserialize_validated_newtype<'de, D, Inner, Out>(
    deserializer: D,
    type_name: &'static str,
    expecting: &'static str,
    validate: fn(Inner) -> Option<Out>,
) -> Result<Out, D::Error>
where
    D: Deserializer<'de>,
    Inner: Deserialize<'de>,
{
    struct NewtypeVisitor<Inner, Out> {
        expecting: &'static str,
        validate: fn(Inner) -> Option<Out>,
    }

    impl<'de, Inner, Out> Visitor<'de> for NewtypeVisitor<Inner, Out>
    where
        Inner: Deserialize<'de>,
    {
        type Value = Out;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(self.expecting)
        }

        fn visit_newtype_struct<D: Deserializer<'de>>(
            self,
            deserializer: D,
        ) -> Result<Self::Value, D::Error> {
            let inner = Inner::deserialize(deserializer)?;
            (self.validate)(inner).ok_or_else(|| D::Error::custom(self.expecting))
        }
    }

    deserializer.deserialize_newtype_struct(
        type_name,
        NewtypeVisitor {
            expecting,
            validate,
        },
    )
}

/// A real player seat index (`0..MAX_SEATS`), never the unowned sentinel.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SeatSlot(u8);

impl SeatSlot {
    pub const fn new(index: u8) -> Option<Self> {
        if (index as usize) < MAX_SEATS {
            Some(Self(index))
        } else {
            None
        }
    }

    pub const fn of<const INDEX: u8>() -> Self {
        const { assert!((INDEX as usize) < MAX_SEATS) }
        Self(INDEX)
    }

    pub const fn from_slot(slot: SlotId) -> Option<Self> {
        Self::new(slot.index())
    }

    pub const fn index(self) -> u8 {
        self.0
    }

    pub const fn slot(self) -> SlotId {
        SlotId::from_raw(self.0)
    }
}

impl TryFrom<u8> for SeatSlot {
    type Error = OutOfBoundsError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("SeatSlot"))
    }
}

impl TryFrom<SlotId> for SeatSlot {
    type Error = OutOfBoundsError;

    fn try_from(value: SlotId) -> Result<Self, Self::Error> {
        Self::from_slot(value).ok_or(OutOfBoundsError::new("SeatSlot"))
    }
}

impl From<SeatSlot> for u8 {
    fn from(value: SeatSlot) -> Self {
        value.0
    }
}

impl From<SeatSlot> for SlotId {
    fn from(value: SeatSlot) -> Self {
        value.slot()
    }
}

impl<'de> Deserialize<'de> for SeatSlot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "SeatSlot",
            "a seat slot index in 0..10",
            Self::new,
        )
    }
}

/// A hero stash slot (`9..15`), matching the physical stash slice of [`ItemSlot`].
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StashSlot(u8);

impl StashSlot {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "const assert guarantees HERO_ITEM_SLOTS <= u8::MAX"
    )]
    pub const FIRST: Self = {
        const { assert!(HERO_ITEM_SLOTS <= u8::MAX as usize) }
        Self(HERO_ITEM_SLOTS as u8)
    };

    #[expect(
        clippy::cast_possible_truncation,
        reason = "const assert guarantees HERO_ITEM_SLOTS + STASH_SLOTS <= u8::MAX"
    )]
    pub const LAST: Self = {
        const { assert!(STASH_SLOTS > 0 && HERO_ITEM_SLOTS + STASH_SLOTS <= u8::MAX as usize) }
        Self((HERO_ITEM_SLOTS + STASH_SLOTS - 1) as u8)
    };

    pub const fn new(index: u8) -> Option<Self> {
        let idx = index as usize;
        if idx >= HERO_ITEM_SLOTS && idx < HERO_ITEM_SLOTS + STASH_SLOTS {
            Some(Self(index))
        } else {
            None
        }
    }

    pub const fn of<const INDEX: u8>() -> Self {
        const {
            assert!(
                (INDEX as usize) >= HERO_ITEM_SLOTS
                    && (INDEX as usize) < HERO_ITEM_SLOTS + STASH_SLOTS
            )
        }
        Self(INDEX)
    }

    pub const fn from_item_slot(slot: ItemSlot) -> Option<Self> {
        Self::new(slot.index())
    }

    pub const fn index(self) -> u8 {
        self.0
    }

    pub const fn item_slot(self) -> ItemSlot {
        ItemSlot::from_raw(self.0)
    }

    /// Zero-based index into the 6-slot stash array (`0..STASH_SLOTS`).
    pub const fn stash_offset(self) -> usize {
        (self.0 as usize).saturating_sub(HERO_ITEM_SLOTS)
    }
}

impl TryFrom<u8> for StashSlot {
    type Error = OutOfBoundsError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("StashSlot"))
    }
}

impl TryFrom<ItemSlot> for StashSlot {
    type Error = OutOfBoundsError;

    fn try_from(value: ItemSlot) -> Result<Self, Self::Error> {
        Self::from_item_slot(value).ok_or(OutOfBoundsError::new("StashSlot"))
    }
}

impl From<StashSlot> for u8 {
    fn from(value: StashSlot) -> Self {
        value.0
    }
}

impl From<StashSlot> for ItemSlot {
    fn from(value: StashSlot) -> Self {
        value.item_slot()
    }
}

impl<'de> Deserialize<'de> for StashSlot {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "StashSlot",
            "a stash slot index in 9..15",
            Self::new,
        )
    }
}

/// Zero-based index into a neutral crafting offer's artifacts (`0..MAX_NEUTRAL_ARTIFACTS`).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ArtifactIndex(u8);

impl ArtifactIndex {
    pub const fn new(index: u8) -> Option<Self> {
        if (index as usize) < MAX_NEUTRAL_ARTIFACTS {
            Some(Self(index))
        } else {
            None
        }
    }

    pub const fn of<const INDEX: u8>() -> Self {
        const { assert!((INDEX as usize) < MAX_NEUTRAL_ARTIFACTS) }
        Self(INDEX)
    }

    pub const fn index(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for ArtifactIndex {
    type Error = OutOfBoundsError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("ArtifactIndex"))
    }
}

impl From<ArtifactIndex> for u8 {
    fn from(value: ArtifactIndex) -> Self {
        value.0
    }
}

impl From<ArtifactIndex> for usize {
    fn from(value: ArtifactIndex) -> Self {
        usize::from(value.0)
    }
}

impl<'de> Deserialize<'de> for ArtifactIndex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "ArtifactIndex",
            "a neutral artifact index in 0..8",
            Self::new,
        )
    }
}

/// Zero-based index into a neutral crafting offer's enchantments (`0..MAX_NEUTRAL_ENCHANTMENTS`).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EnchantmentIndex(u8);

impl EnchantmentIndex {
    pub const fn new(index: u8) -> Option<Self> {
        if (index as usize) < MAX_NEUTRAL_ENCHANTMENTS {
            Some(Self(index))
        } else {
            None
        }
    }

    pub const fn of<const INDEX: u8>() -> Self {
        const { assert!((INDEX as usize) < MAX_NEUTRAL_ENCHANTMENTS) }
        Self(INDEX)
    }

    pub const fn index(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for EnchantmentIndex {
    type Error = OutOfBoundsError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("EnchantmentIndex"))
    }
}

impl From<EnchantmentIndex> for u8 {
    fn from(value: EnchantmentIndex) -> Self {
        value.0
    }
}

impl From<EnchantmentIndex> for usize {
    fn from(value: EnchantmentIndex) -> Self {
        usize::from(value.0)
    }
}

impl<'de> Deserialize<'de> for EnchantmentIndex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "EnchantmentIndex",
            "a neutral enchantment index in 0..8",
            Self::new,
        )
    }
}

/// Zero-based index into a hero's full ability list (`0..32`), used by [`crate::Cheat::LearnAbility`].
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilityListIndex(u8);

impl AbilityListIndex {
    pub const fn new(index: u8) -> Option<Self> {
        if (index as usize) < MAX_ABILITY_LIST_SLOTS {
            Some(Self(index))
        } else {
            None
        }
    }

    pub const fn of<const INDEX: u8>() -> Self {
        const { assert!((INDEX as usize) < MAX_ABILITY_LIST_SLOTS) }
        Self(INDEX)
    }

    pub const fn index(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for AbilityListIndex {
    type Error = OutOfBoundsError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("AbilityListIndex"))
    }
}

impl From<AbilityListIndex> for u8 {
    fn from(value: AbilityListIndex) -> Self {
        value.0
    }
}

impl From<AbilityListIndex> for usize {
    fn from(value: AbilityListIndex) -> Self {
        usize::from(value.0)
    }
}

impl<'de> Deserialize<'de> for AbilityListIndex {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "AbilityListIndex",
            "an ability list index in 0..32",
            Self::new,
        )
    }
}

/// A modifier duration guaranteed to lie in `1..=MAX_MODIFIER_TICKS`.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ModifierTicks(Ticks);

impl ModifierTicks {
    pub const MIN: u32 = 1;
    pub const MAX: u32 = MAX_MODIFIER_TICKS;

    pub const fn new(count: u32) -> Option<Self> {
        Self::from_ticks(Ticks::new(count))
    }

    pub const fn of<const COUNT: u32>() -> Self {
        const { assert!(COUNT >= 1 && COUNT <= MAX_MODIFIER_TICKS) }
        Self(Ticks::new(COUNT))
    }

    pub const fn from_ticks(ticks: Ticks) -> Option<Self> {
        if modifier_ticks_bounded(ticks) {
            Some(Self(ticks))
        } else {
            None
        }
    }

    pub const fn count(self) -> u32 {
        self.0.count()
    }

    pub const fn ticks(self) -> Ticks {
        self.0
    }
}

impl TryFrom<u32> for ModifierTicks {
    type Error = OutOfBoundsError;

    fn try_from(value: u32) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("ModifierTicks"))
    }
}

impl TryFrom<Ticks> for ModifierTicks {
    type Error = OutOfBoundsError;

    fn try_from(value: Ticks) -> Result<Self, Self::Error> {
        Self::from_ticks(value).ok_or(OutOfBoundsError::new("ModifierTicks"))
    }
}

impl From<ModifierTicks> for Ticks {
    fn from(value: ModifierTicks) -> Self {
        value.0
    }
}

impl From<ModifierTicks> for u32 {
    fn from(value: ModifierTicks) -> Self {
        value.count()
    }
}

impl<'de> Deserialize<'de> for ModifierTicks {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "ModifierTicks",
            "a modifier duration in 1..=1_000_000 ticks",
            Self::from_ticks,
        )
    }
}

/// A [`ModifierSpec`] validated to satisfy [`ModifierSpec::is_bounded`].
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BoundedModifierSpec(ModifierSpec);

impl BoundedModifierSpec {
    pub const NOMINAL: Self = Self(ModifierSpec::NOMINAL);

    pub const fn new(spec: ModifierSpec) -> Option<Self> {
        if spec.is_bounded() {
            Some(Self(spec))
        } else {
            None
        }
    }

    pub const fn get(self) -> ModifierSpec {
        self.0
    }
}

impl TryFrom<ModifierSpec> for BoundedModifierSpec {
    type Error = OutOfBoundsError;

    fn try_from(value: ModifierSpec) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("BoundedModifierSpec"))
    }
}

impl From<BoundedModifierSpec> for ModifierSpec {
    fn from(value: BoundedModifierSpec) -> Self {
        value.0
    }
}

impl<'de> Deserialize<'de> for BoundedModifierSpec {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "BoundedModifierSpec",
            "a bounded ModifierSpec",
            Self::new,
        )
    }
}

/// One of the four lane-creep [`UnitKind`] variants accepted by [`crate::DemoUnit::LaneCreep`].
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaneCreepKind(UnitKind);

impl LaneCreepKind {
    pub const MELEE: Self = Self(UnitKind::CreepMelee);
    pub const FLAGBEARER: Self = Self(UnitKind::CreepFlagbearer);
    pub const RANGED: Self = Self(UnitKind::CreepRanged);
    pub const SIEGE: Self = Self(UnitKind::CreepSiege);

    pub const fn new(kind: UnitKind) -> Option<Self> {
        match kind {
            UnitKind::CreepMelee
            | UnitKind::CreepFlagbearer
            | UnitKind::CreepRanged
            | UnitKind::CreepSiege => Some(Self(kind)),
            _ => None,
        }
    }

    pub const fn kind(self) -> UnitKind {
        self.0
    }
}

impl TryFrom<UnitKind> for LaneCreepKind {
    type Error = OutOfBoundsError;

    fn try_from(value: UnitKind) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("LaneCreepKind"))
    }
}

impl From<LaneCreepKind> for UnitKind {
    fn from(value: LaneCreepKind) -> Self {
        value.0
    }
}

impl<'de> Deserialize<'de> for LaneCreepKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "LaneCreepKind",
            "a lane creep UnitKind",
            Self::new,
        )
    }
}

/// A world position guaranteed to lie within `0..=MAP_EXTENT` on both axes.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MapPos(Vec2);

impl MapPos {
    const MAX_RAW: i32 = Fixed::from_int(MAP_EXTENT).raw;

    pub const fn new(pos: Vec2) -> Option<Self> {
        if pos.x.raw >= 0
            && pos.x.raw <= Self::MAX_RAW
            && pos.y.raw >= 0
            && pos.y.raw <= Self::MAX_RAW
        {
            Some(Self(pos))
        } else {
            None
        }
    }

    pub const fn from_ints(x: i32, y: i32) -> Option<Self> {
        if x >= 0 && x <= MAP_EXTENT && y >= 0 && y <= MAP_EXTENT {
            Some(Self(Vec2::from_ints(x, y)))
        } else {
            None
        }
    }

    const fn clamp_axis(raw: i32) -> i32 {
        if raw < 0 {
            0
        } else if raw > Self::MAX_RAW {
            Self::MAX_RAW
        } else {
            raw
        }
    }

    pub const fn clamped(pos: Vec2) -> Self {
        Self(Vec2 {
            x: Fixed {
                raw: Self::clamp_axis(pos.x.raw),
            },
            y: Fixed {
                raw: Self::clamp_axis(pos.y.raw),
            },
        })
    }

    pub const fn pos(self) -> Vec2 {
        self.0
    }
}

impl TryFrom<Vec2> for MapPos {
    type Error = OutOfBoundsError;

    fn try_from(value: Vec2) -> Result<Self, Self::Error> {
        Self::new(value).ok_or(OutOfBoundsError::new("MapPos"))
    }
}

impl From<MapPos> for Vec2 {
    fn from(value: MapPos) -> Self {
        value.0
    }
}

impl<'de> Deserialize<'de> for MapPos {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "MapPos",
            "a map position within 0..=18432 on both axes",
            Self::new,
        )
    }
}

/// Non-zero restoration share in basis points (`1..=MAX_CHEAT_RESTORE_BP`).
pub type NonZeroCheatRestoreBp = BoundedU16<1, MAX_CHEAT_RESTORE_BP>;

/// Validated non-empty health/mana restoration target for [`crate::Cheat::Restore`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CheatRestore {
    Health(NonZeroCheatRestoreBp),
    Mana(NonZeroCheatRestoreBp),
    Both {
        health: NonZeroCheatRestoreBp,
        mana: NonZeroCheatRestoreBp,
    },
}

impl CheatRestore {
    pub const fn from_bps(health_bp: u16, mana_bp: u16) -> Option<Self> {
        match (
            NonZeroCheatRestoreBp::new(health_bp),
            NonZeroCheatRestoreBp::new(mana_bp),
        ) {
            (Some(health), Some(mana)) => Some(Self::Both { health, mana }),
            (Some(health), None) if mana_bp == 0 => Some(Self::Health(health)),
            (None, Some(mana)) if health_bp == 0 => Some(Self::Mana(mana)),
            _ => None,
        }
    }

    pub const fn health_bp(self) -> u16 {
        match self {
            Self::Health(h) | Self::Both { health: h, .. } => h.get(),
            Self::Mana(_) => 0,
        }
    }

    pub const fn mana_bp(self) -> u16 {
        match self {
            Self::Mana(m) | Self::Both { mana: m, .. } => m.get(),
            Self::Health(_) => 0,
        }
    }
}

/// Validated non-empty refresh selection for [`crate::Cheat::RefreshHero`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RefreshWhat {
    Spells,
    Health,
    Both,
}

impl RefreshWhat {
    pub const fn from_flags(spells: bool, health: bool) -> Option<Self> {
        match (spells, health) {
            (true, true) => Some(Self::Both),
            (true, false) => Some(Self::Spells),
            (false, true) => Some(Self::Health),
            (false, false) => None,
        }
    }

    pub const fn spells(self) -> bool {
        matches!(self, Self::Spells | Self::Both)
    }

    pub const fn health(self) -> bool {
        matches!(self, Self::Health | Self::Both)
    }
}

/// Validated non-empty vitals selection for [`crate::Cheat::SetVitals`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CheatVitals {
    Hp(crate::CheatHp),
    Mana(crate::CheatMana),
    Both {
        hp: crate::CheatHp,
        mana: crate::CheatMana,
    },
}

impl CheatVitals {
    pub const fn from_options(
        hp: Option<crate::CheatHp>,
        mana: Option<crate::CheatMana>,
    ) -> Option<Self> {
        match (hp, mana) {
            (Some(hp), Some(mana)) => Some(Self::Both { hp, mana }),
            (Some(hp), None) => Some(Self::Hp(hp)),
            (None, Some(mana)) => Some(Self::Mana(mana)),
            (None, None) => None,
        }
    }

    pub const fn hp(self) -> Option<crate::CheatHp> {
        match self {
            Self::Hp(hp) | Self::Both { hp, .. } => Some(hp),
            Self::Mana(_) => None,
        }
    }

    pub const fn mana(self) -> Option<crate::CheatMana> {
        match self {
            Self::Mana(mana) | Self::Both { mana, .. } => Some(mana),
            Self::Hp(_) => None,
        }
    }
}
