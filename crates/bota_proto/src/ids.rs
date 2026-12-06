//! Identifiers and small enumerations used across every message.

use serde::{Deserialize, Serialize};

/// A handle to an entity in the world: a unit, a projectile or an item on the
/// ground.
///
/// A handle to a dead entity never becomes valid again. Meaningful only within
/// the match that issued it and, in a view through one side's eyes, only to
/// that side (see the [`contract`](crate::contract)).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId {
    /// The side's own count, or in a view of everything the simulation's slot.
    pub idx: u32,
    /// Zero in a side's own handles; in a view of everything, the slot's
    /// generation, bumped every time the slot is reused and never zero.
    pub generation: u32,
}

/// A seat in the match, `0..` the number of seats.
///
/// Fixed for the whole match, so it is usable as an array index.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId(pub u8);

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
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HeroId(pub u16);

include!(concat!(env!("OUT_DIR"), "/HeroId.rs"));

/// Selects one kind of neutral creep: what it is called, how it looks and
/// what it can do. Neutral creeps are [`UnitKind::CreepNeutral`]; this tells
/// them apart.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NeutralId(pub u16);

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
        let by_key = &templates().by_key;
        by_key
            .binary_search_by(|&(held, _)| held.cmp(key))
            .ok()
            .map(|at| Self(by_key[at].1))
    }

    /// Dota's key of this template, if the registry has the id.
    #[must_use]
    pub fn key(self) -> Option<&'static str> {
        templates().by_id.get(usize::from(self.0)).copied()
    }
}

/// The registry's unit space, by id and by key, read once.
struct Templates {
    by_id: Vec<&'static str>,
    by_key: Vec<(&'static str, u16)>,
}

fn templates() -> &'static Templates {
    static TEMPLATES: std::sync::OnceLock<Templates> = std::sync::OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let mut by_key: Vec<(&'static str, u16)> =
            crate::registry::registered(crate::IdSpace::Unit)
                .map(|entry| (entry.name, entry.id))
                .collect();
        by_key.sort_unstable();
        let mut by_id = vec![""; by_key.len()];
        for &(name, id) in &by_key {
            by_id[usize::from(id)] = name;
        }
        Templates { by_id, by_key }
    })
}

/// Selects one specific ability, independent of which hero owns it.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilityId(pub u16);

include!(concat!(env!("OUT_DIR"), "/AbilityId.rs"));

/// Selects one purchasable item.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(pub u16);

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
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AbilitySlot(pub u8);

/// One of a hero's eight talents, as Dota's talent tree draws them.
///
/// Tier `n / 2` opens at hero level 10, 15, 20 and 25; an even slot is the
/// left of its tier, an odd one the right. What each slot of a hero is comes
/// with the hero, not over the wire. A hero without talents has no slots.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TalentSlot(pub u8);

impl TalentSlot {
    /// Slots in a whole tree.
    pub const COUNT: u8 = 8;

    /// Which tier it belongs to, from zero for the level-10 tier.
    pub const fn tier(self) -> u8 {
        self.0 / 2
    }

    /// The other talent of its tier.
    pub const fn other(self) -> TalentSlot {
        TalentSlot(self.0 ^ 1)
    }
}

/// One of a hero's sixteen item slots.
///
/// Slots 0-5 are the inventory, where items work; 6-8 the backpack, where
/// they are carried inert; 9-14 the stash waiting at the home shop; 15 the
/// town portal slot, which holds Town Portal Scrolls and nothing else.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemSlot(pub u8);

impl ItemSlot {
    /// Dota's dedicated town portal slot beside the inventory: scrolls work
    /// from it and never leave it but to be read.
    pub const TOWN_PORTAL: ItemSlot = ItemSlot(15);
    /// Dota's dedicated neutral item slot: holds the hero's crafted neutral
    /// artifact and enchantment, never dropped, sold, or backpacked.
    pub const NEUTRAL: ItemSlot = ItemSlot(16);
}

/// Selects the terrain and building geometry a match is played on.
///
/// Only two maps exist: `0` (`dota`, the full Dota 2 map) and `1` (`demo`, the
/// Hero Demo map). Legacy ids `2` and `3` are permanently retired and must never
/// be reused; game modes live in [`crate::MatchRules`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MapId(pub u16);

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
