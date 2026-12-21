//! Identifiers and small enumerations used across every message.

use serde::{Deserialize, Serialize};

use crate::{
    IdSpace, OutOfBoundsError, RegisteredId, SeatSlot, deserialize_validated_newtype, registered,
    registered_count,
};

/// A handle to an entity in the world: a unit, a projectile or an item on the
/// ground.
///
/// A handle to a dead entity never becomes valid again. Meaningful only within
/// the match that issued it and, in a view through one side's eyes, only to
/// that side (see the [`contract`](crate::contract)).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    /// The side's own count, or in a view of everything the simulation's slot.
    idx: u32,
    /// Zero in a side's own handles; in a view of everything, the slot's
    /// generation, bumped every time the slot is reused and never zero.
    generation: u32,
}

/// A seat in the match, `0..` the number of seats, or [`SlotId::UNOWNED`] (`u8::MAX`) for
/// unowned items (such as Aegis, Cheese, or a free Divine Rapier).
///
/// Fixed for the whole match, so valid seat indices are usable as array indices.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId(u8);

impl EntityId {
    /// Construct a handle from its slot index and generation.
    ///
    /// Side-aliased handles use `generation == 0`; authoritative and full-map handles carry
    /// non-zero generations.
    pub const fn new(index: u32, generation: u32) -> Self {
        Self {
            idx: index,
            generation,
        }
    }

    /// Construct a side-aliased handle (`generation == 0`).
    pub const fn side(index: u32) -> Self {
        Self {
            idx: index,
            generation: 0,
        }
    }

    pub const fn index(self) -> u32 {
        self.idx
    }

    pub const fn generation(self) -> u32 {
        self.generation
    }
}

macro_rules! slot {
    ($ty:ident, $count:expr) => {
        impl $ty {
            /// Checks the protocol bound. The current roster or unit may have fewer slots.
            pub const fn new(index: u8) -> Option<Self> {
                if (index as usize) < $count {
                    Some(Self(index))
                } else {
                    None
                }
            }

            /// Compile-time checked constructor; fails to compile if `INDEX` is out of bounds.
            pub const fn of<const INDEX: u8>() -> Self {
                const { assert!((INDEX as usize) < $count) }
                Self(INDEX)
            }

            pub const fn index(self) -> u8 {
                self.0
            }
        }

        impl TryFrom<u8> for $ty {
            type Error = OutOfBoundsError;

            fn try_from(value: u8) -> Result<Self, Self::Error> {
                Self::new(value).ok_or(OutOfBoundsError::new(stringify!($ty)))
            }
        }

        impl From<$ty> for u8 {
            fn from(value: $ty) -> Self {
                value.0
            }
        }
    };
}

slot!(SlotId, crate::MAX_SEATS);
slot!(AbilitySlot, crate::MAX_ABILITY_SLOTS);
slot!(ItemSlot, crate::NEUTRAL_SLOT + 1);
slot!(TalentSlot, TalentSlot::COUNT as usize);

impl SlotId {
    /// Sentinel owner carried by [`crate::ItemView::owner`] for unowned items (Aegis, Cheese,
    /// Madstone Bundle, free Divine Rapier).
    pub const UNOWNED: Self = Self(u8::MAX);

    /// Whether this value is the unowned sentinel rather than a match seat.
    pub const fn is_unowned(self) -> bool {
        self.0 == u8::MAX
    }

    /// Returns a validated [`SeatSlot`] when this refers to a real seat (`0..MAX_SEATS`).
    pub const fn seat(self) -> Option<SeatSlot> {
        SeatSlot::new(self.0)
    }

    pub(crate) const fn from_raw(index: u8) -> Self {
        Self(index)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "T (const assert): MAX_SEATS = 10 <= u8::MAX"
    )]
    pub fn all() -> impl Iterator<Item = Self> {
        const _: () = assert!(crate::MAX_SEATS <= u8::MAX as usize);
        (0..crate::MAX_SEATS as u8).map(Self)
    }
}

impl<'de> Deserialize<'de> for SlotId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "SlotId",
            "a slot id in 0..10 or the unowned sentinel 255",
            |index: u8| {
                if usize::from(index) < crate::MAX_SEATS || index == u8::MAX {
                    Some(Self(index))
                } else {
                    None
                }
            },
        )
    }
}

impl<'de> Deserialize<'de> for AbilitySlot {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "AbilitySlot",
            "an ability slot index in 0..8",
            Self::new,
        )
    }
}

impl<'de> Deserialize<'de> for ItemSlot {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "ItemSlot",
            "an item slot index in 0..=16",
            Self::new,
        )
    }
}

impl<'de> Deserialize<'de> for TalentSlot {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "TalentSlot",
            "a talent slot index in 0..8",
            Self::new,
        )
    }
}

/// A side of the map, or nobody's side.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Team {
    /// The side spawning in the lower left corner.
    Radiant,
    /// The side spawning in the upper right corner.
    Dire,
    /// The jungle's own: hostile to both sides. No seat plays for it.
    Neutral,
    /// Hero Demo's third team (DOTA_TEAM_CUSTOM_1), hostile to both sides and the jungle.
    Demo,
}

impl Team {
    /// The side across the map; the jungle's own is nobody's enemy side.
    pub const fn enemy(self) -> Team {
        match self {
            Team::Radiant => Team::Dire,
            Team::Dire => Team::Radiant,
            Team::Neutral => Team::Neutral,
            Team::Demo => Team::Demo,
        }
    }
}

/// Selects one of the playable heroes.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HeroId(pub u16);

impl<'de> Deserialize<'de> for HeroId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "HeroId",
            "a registered HeroId",
            Self::from_number,
        )
    }
}

include!(concat!(env!("OUT_DIR"), "/HeroId.rs"));

/// Selects one kind of neutral creep: what it is called, how it looks and
/// what it can do. Neutral creeps are [`UnitKind::CreepNeutral`]; this tells
/// them apart.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NeutralId(pub u16);

impl<'de> Deserialize<'de> for NeutralId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "NeutralId",
            "a registered NeutralId",
            Self::from_number,
        )
    }
}

/// Selects the unit of Dota's a body is: the template its model, animations and
/// sounds belong to (`npc_dota_lone_druid_bear1`, `npc_dota_goodguys_tower2_mid`,
/// `npc_dota_hero_pudge`), by the key of `registry/ids.txt`'s `unit` space. A
/// summon, a creep, a building, a ward, a courier and an illusion of a hero
/// each have one; what [`UnitView::kind`](crate::UnitView::kind) tells apart is
/// only the sort of unit.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitTemplateId(pub u16);

impl UnitTemplateId {
    /// The template Dota's `key` names, if the registry has one.
    #[must_use]
    pub fn of_key(key: &str) -> Option<Self> {
        Self::from_key(key)
    }
}

/// The registry is append-only but rows can arrive out of numeric order.
struct RegistryIndex {
    by_number: Vec<RegisteredId>,
    by_key: Vec<(&'static str, u16)>,
}

impl RegistryIndex {
    fn new(space: IdSpace) -> Self {
        Self::from_entries(space, registered(space).collect())
    }

    fn from_entries(space: IdSpace, mut by_number: Vec<RegisteredId>) -> Self {
        by_number.sort_unstable_by_key(|entry| entry.id);
        for (index, entry) in by_number.iter().enumerate() {
            assert_eq!(
                usize::from(entry.id),
                index,
                "{space:?} registry ids must be dense 0..{} without gaps or duplicates (at index {index}, got id {})",
                by_number.len(),
                entry.id,
            );
        }
        let mut by_key: Vec<_> = by_number
            .iter()
            .map(|entry| (entry.name, entry.id))
            .collect();
        by_key.sort_unstable();
        Self { by_number, by_key }
    }

    fn get(&self, number: u16) -> Option<&RegisteredId> {
        let entry = self.by_number.get(usize::from(number))?;
        assert_eq!(
            entry.id, number,
            "registry index at {number} held mismatched id {}",
            entry.id
        );
        Some(entry)
    }
}

macro_rules! registered_id {
    ($ty:ident, $space:ident) => {
        impl $ty {
            fn registry() -> &'static RegistryIndex {
                static INDEX: std::sync::OnceLock<RegistryIndex> = std::sync::OnceLock::new();
                INDEX.get_or_init(|| RegistryIndex::new(IdSpace::$space))
            }

            /// Look up a live or retired number. Availability in a match is a separate check.
            pub fn from_number(number: u16) -> Option<Self> {
                const COUNT: usize = registered_count(IdSpace::$space);
                (usize::from(number) < COUNT).then_some(Self(number))
            }

            pub const fn number(self) -> u16 {
                self.0
            }

            pub fn from_key(key: &str) -> Option<Self> {
                let keys = &Self::registry().by_key;
                let at = keys.binary_search_by(|&(held, _)| held.cmp(key)).ok()?;
                keys.get(at).map(|&(_, id)| Self(id))
            }

            pub fn key(self) -> Option<&'static str> {
                Self::registry().get(self.0).map(|entry| entry.name)
            }

            pub fn is_retired(self) -> bool {
                Self::registry()
                    .get(self.0)
                    .is_some_and(|entry| entry.retired)
            }

            pub fn all() -> impl Iterator<Item = Self> {
                Self::registry()
                    .by_number
                    .iter()
                    .map(|entry| Self(entry.id))
            }
        }
    };
}

registered_id!(HeroId, Hero);
registered_id!(AbilityId, Ability);
registered_id!(ItemId, Item);
registered_id!(EffectId, Effect);
registered_id!(NeutralId, Neutral);
registered_id!(UnitTemplateId, Unit);

/// Selects one specific ability, independent of which hero owns it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilityId(pub u16);

include!(concat!(env!("OUT_DIR"), "/AbilityId.rs"));

/// Selects one purchasable item.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(pub u16);

impl<'de> Deserialize<'de> for ItemId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserialize_validated_newtype(
            deserializer,
            "ItemId",
            "a registered ItemId",
            Self::from_number,
        )
    }
}

include!(concat!(env!("OUT_DIR"), "/ItemId.rs"));

/// A map-level game rule that produces a buff or protection effect without a unit ability or item.
/// Variants are append-only.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MapRuleSource {
    /// Fountain healing and mana restoration aura (`modifier_fountain_aura_buff`).
    FountainAura,
    /// Tower armor and health regeneration aura (`modifier_tower_aura_bonus`).
    TowerGuard,
    /// Structure backdoor protection (`modifier_backdoor_protection_active`).
    BackdoorProtection,
    /// Glyph of Fortification (`modifier_fountain_glyph`).
    Fortified,
    /// Outpost capture guard while tier-two towers stand (`modifier_watch_tower_invulnerable`).
    OutpostGuard,
}

/// What did something: the ability, item, or map rule behind a blow, effect, forced motion,
/// missile or landing. Who used it travels beside it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Inflictor {
    /// An ability: a hero's, a courier's or a neutral's, an innate included.
    Ability(AbilityId),
    /// An item, used or carried.
    Item(ItemId),
    /// A map rule (fountain aura, tower guard, backdoor protection, Glyph fortification, or
    /// outpost capture guard).
    MapRule(MapRuleSource),
}

/// How an attack's missile looks: Dota's `ProjectileModel` of the kind of
/// unit that let it go, as the missile itself shows it whoever sees it. A
/// side's lane creeps, towers and fountain each throw their side's (the
/// missile's [`team`](crate::ProjectileView::team) tells which); every
/// upgrade of a creep throws its base unit's.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProjectileModel {
    /// A ranged lane creep's, of any upgrade.
    RangedCreep,
    /// A siege creep's, of any upgrade.
    SiegeCreep,
    /// A tower's.
    Tower,
    /// A fountain's.
    Fountain,
    /// A hero's, an illusion's included.
    Hero(HeroId),
    /// A neutral creep's.
    Neutral(NeutralId),
}

/// How something in a slot is aimed when it is used.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Aim {
    /// At nothing: it works on whoever used it.
    Own,
    /// At a spot on the ground.
    Point,
    Unit,
    /// At the tree standing on the spot it is pointed at.
    Tree,
    /// At an allied building: a spot on the ground carries to the building
    /// nearest it, a building is aimed at itself, and nothing at all aims at
    /// the fountain (Dota's double tap).
    Building,
    /// A direction from a position or an entity to a position.
    Vector,
}

/// Names one kind of timed effect a unit can be under.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EffectId(pub u16);

include!(concat!(env!("OUT_DIR"), "/EffectId.rs"));

/// An index into a unit's ability slots, as listed in
/// [`UnitView::abilities`](crate::UnitView::abilities).
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilitySlot(u8);

/// One of a hero's eight talents, as Dota's talent tree draws them.
///
/// Tier `n / 2` opens at hero level 10, 15, 20 and 25; an even slot is the
/// left of its tier, an odd one the right. What each slot of a hero is comes
/// with the hero, not over the wire. A hero without talents has no slots.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TalentSlot(u8);

impl TalentSlot {
    /// Slots in a whole tree.
    pub const COUNT: u8 = 8;

    /// Which tier it belongs to, from zero for the level-10 tier.
    pub const fn tier(self) -> u8 {
        self.0 >> 1
    }

    /// The other talent of its tier.
    pub const fn other(self) -> TalentSlot {
        TalentSlot(self.0 ^ 1)
    }

    #[cfg(test)]
    pub(crate) const fn from_raw(index: u8) -> Self {
        Self(index)
    }
}

/// One of a hero's seventeen item slots.
///
/// Slots 0-5 are the inventory, where items work; 6-8 the backpack, where
/// they are carried inert; 9-14 the stash waiting at the home shop; 15 the
/// town portal slot, which holds Town Portal Scrolls. Slot 16 holds a neutral item.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemSlot(u8);

impl ItemSlot {
    /// Dota's dedicated town portal slot beside the inventory: scrolls work
    /// from it and never leave it but to be read.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "T (const assert): TOWN_PORTAL_SLOT = 15 <= u8::MAX (verified in limits.rs)"
    )]
    pub const TOWN_PORTAL: ItemSlot = ItemSlot(crate::TOWN_PORTAL_SLOT as u8);
    /// Dota's dedicated neutral item slot: holds the hero's crafted neutral
    /// artifact and enchantment, never dropped, sold, or backpacked.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "T (const assert): NEUTRAL_SLOT = 16 <= u8::MAX (verified in limits.rs)"
    )]
    pub const NEUTRAL: ItemSlot = ItemSlot(crate::NEUTRAL_SLOT as u8);

    pub(crate) const fn from_raw(index: u8) -> Self {
        Self(index)
    }
}

/// Selects the terrain and building geometry a match is played on.
///
/// Only two maps exist: `0` (`dota`, the full Dota 2 map) and `1` (`demo`, the
/// Hero Demo map). Legacy ids `2` and `3` are permanently retired and must never
/// be reused; game modes live in [`crate::MatchRules`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MapId(pub u16);

impl MapId {
    pub const DOTA: Self = Self(0);
    pub const DEMO: Self = Self(1);

    pub const fn from_number(number: u16) -> Option<Self> {
        match Self(number) {
            id @ (Self::DOTA | Self::DEMO) => Some(id),
            _ => None,
        }
    }

    pub const fn number(self) -> u16 {
        self.0
    }
}

/// What kind of thing a unit in a view is.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnitKind {
    /// A hero controlled by a player or a bot.
    Hero,
    /// A melee lane creep.
    CreepMelee,
    /// A melee lane creep carrying the flag: resistant to magic, and mends
    /// the health of its own side nearby.
    CreepFlagbearer,
    /// A ranged lane creep.
    CreepRanged,
    CreepSiege,
    /// A neutral camp creep.
    CreepNeutral,
    /// A lane tower.
    Tower,
    /// The structure that ends the match when destroyed.
    Ancient,
    /// A barracks; while it stands, the enemy creeps of its kind in its lane
    /// stay plain.
    Barracks,
    /// The fountain, which mends its own side and attacks enemies in reach.
    Fountain,
    /// An observer ward placed by a hero.
    Ward,
    /// A courier, one to a seat, that carries what its owner bought.
    Courier,
    /// A filler: a statue standing in a base that does nothing but pay gold
    /// when it falls.
    Filler,
    /// An Outpost (`npc_dota_watch_tower`): an invulnerable building a side
    /// captures, and teleports to while it holds it.
    Outpost,
    /// A Watcher (`npc_dota_lantern`): an invulnerable lantern a hero lights
    /// for its side's sight.
    Watcher,
    /// A Shrine of Wisdom (`npc_dota_xp_fountain`): an invulnerable building
    /// that gives experience to the side whose hero gathers it.
    Shrine,
    /// A Lotus Pool (`npc_dota_lotus_pool`): an invulnerable building that
    /// grows healing lotuses for any hero standing in it to pluck.
    LotusPool,
    /// The neutral boss of the river pits.
    Roshan,
    /// A planted Roshan banner.
    Banner,
    /// A Twin Gate (`npc_dota_unit_twin_gate`): an invulnerable portal any
    /// unit channels at to be carried to the other gate.
    TwinGate,
    /// A Tormentor (`npc_dota_miniboss`): an immobile ancient boss in the corner chasm.
    Tormentor,
    /// A Sentry Ward.
    WardSentry,
    /// A ward-class unit created by an ability.
    WardCombat,
    /// A hero-like unit, such as Spirit Bear or a Brewling.
    CreepHero,
    /// A player-owned summoned creep.
    Summon,
    /// Hero Demo's hero-class target dummy; no player seat.
    TargetDummy,
}

/// How strong a lane creep spawned: Dota's plain, super and mega creeps, each a unit of its own
/// (`npc_dota_creep_goodguys_melee`, `..._upgraded`, `..._upgraded_mega`) with its own look.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CreepTier {
    /// Neither of the others.
    Normal,
    /// Spawned once the enemy barracks of its kind in its lane has fallen:
    /// the melee or the ranged one, the ranged one for a siege creep.
    Super,
    /// Spawned once every enemy barracks has fallen.
    Mega,
}

#[cfg(test)]
mod checked_ids {
    use super::*;

    #[test]
    fn registered_numbers_and_keys_round_trip_including_retired_entries() {
        macro_rules! check {
            ($id:ident, $space:ident) => {{
                let mut entries: Vec<_> = registered(IdSpace::$space).collect();
                entries.sort_by_key(|entry| entry.id);
                assert_eq!($id::all().count(), entries.len());
                for (entry, id) in entries.into_iter().zip($id::all()) {
                    assert_eq!(id.number(), entry.id);
                    assert_eq!($id::from_number(entry.id), Some(id));
                    assert_eq!($id::from_key(entry.name), Some(id));
                    assert_eq!(id.key(), Some(entry.name));
                    assert_eq!(id.is_retired(), entry.retired);
                    assert_eq!(postcard::to_allocvec(&id), postcard::to_allocvec(&entry.id));
                }
                assert_eq!($id::from_number(u16::MAX), None);
                assert_eq!($id::from_key(""), None);
            }};
        }
        check!(HeroId, Hero);
        check!(NeutralId, Neutral);
        check!(AbilityId, Ability);
        check!(ItemId, Item);
        check!(EffectId, Effect);
        check!(UnitTemplateId, Unit);
    }

    #[test]
    fn a_number_is_accepted_exactly_when_the_registry_has_a_row_for_it() {
        macro_rules! check {
            ($id:ident, $space:ident) => {{
                let rows: Vec<u16> = registered(IdSpace::$space).map(|entry| entry.id).collect();
                assert!(!rows.is_empty());
                for number in 0..=u16::MAX {
                    let registered = rows.contains(&number);
                    let id = $id::from_number(number);
                    assert_eq!(id, registered.then_some($id(number)), "{number}");
                }
            }};
        }
        check!(HeroId, Hero);
        check!(NeutralId, Neutral);
        check!(AbilityId, Ability);
        check!(ItemId, Item);
        check!(EffectId, Effect);
        check!(UnitTemplateId, Unit);
    }

    #[test]
    fn slots_and_maps_accept_only_their_number_space() {
        for index in 0..=u8::MAX {
            let i = usize::from(index);
            assert_eq!(
                SlotId::new(index).map(SlotId::index),
                (i < crate::MAX_SEATS).then_some(index)
            );
            assert_eq!(
                AbilitySlot::new(index).map(AbilitySlot::index),
                (i < crate::MAX_ABILITY_SLOTS).then_some(index)
            );
            assert_eq!(
                ItemSlot::new(index).map(ItemSlot::index),
                (i <= crate::NEUTRAL_SLOT).then_some(index)
            );
            assert_eq!(
                TalentSlot::new(index).map(TalentSlot::index),
                (index < TalentSlot::COUNT).then_some(index)
            );
        }
        assert_eq!(SlotId::all().count(), crate::MAX_SEATS);
        assert_eq!(MapId::from_number(0), Some(MapId::DOTA));
        assert_eq!(MapId::from_number(1), Some(MapId::DEMO));
        assert_eq!(MapId::from_number(2), None);
        assert_eq!(MapId::from_number(3), None);
    }

    fn fake_entry(id: u16, name: &'static str) -> RegisteredId {
        RegisteredId {
            space: IdSpace::Item,
            id,
            retired: false,
            name,
        }
    }

    #[test]
    fn registry_index_accepts_dense_out_of_order_ids() {
        let index = RegistryIndex::from_entries(
            IdSpace::Item,
            vec![
                fake_entry(2, "item_two"),
                fake_entry(0, "item_zero"),
                fake_entry(1, "item_one"),
            ],
        );
        assert_eq!(index.get(0).map(|e| e.name), Some("item_zero"));
        assert_eq!(index.get(1).map(|e| e.name), Some("item_one"));
        assert_eq!(index.get(2).map(|e| e.name), Some("item_two"));
        assert_eq!(index.get(3), None);
    }

    #[test]
    #[should_panic(expected = "registry ids must be dense 0..2 without gaps or duplicates")]
    fn registry_index_rejects_id_gap() {
        let _ = RegistryIndex::from_entries(
            IdSpace::Item,
            vec![fake_entry(0, "item_zero"), fake_entry(2, "item_two")],
        );
    }

    #[test]
    #[should_panic(expected = "registry ids must be dense 0..2 without gaps or duplicates")]
    fn registry_index_rejects_duplicate_id() {
        let _ = RegistryIndex::from_entries(
            IdSpace::Item,
            vec![fake_entry(0, "item_zero"), fake_entry(0, "item_dup")],
        );
    }

    #[test]
    #[should_panic(expected = "registry ids must be dense 0..1 without gaps or duplicates")]
    fn registry_index_rejects_nonzero_start() {
        let _ = RegistryIndex::from_entries(IdSpace::Item, vec![fake_entry(1, "item_one")]);
    }
}
