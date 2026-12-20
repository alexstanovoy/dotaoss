//! What each kind of unit is worth before anything is done to it.
//!
//! Every entity that fights points at one of these. The numbers here are the
//! plain form of its type; level, upgrades, items and whatever is on it are
//! added by the server as it works out what a unit fights by.

use dotaoss_proto::{AbilityId, Attribute, Attributes, CreepTier, Fixed, Team, UnitKind};

use crate::{Aura, AuraModifier, GoldRange, HitCount, ModifierKind, Reach, Whom, rules};

/// What an entity gains for each step of whatever raises it: a level past the
/// first, or an upgrade interval.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Growth {
    /// Attributes added.
    pub attributes: Attributes,
    /// Health added.
    pub hp: i32,
    /// Mana added.
    pub mana: i32,
    /// Attack damage added.
    pub damage: i32,
    /// Half points of armor added, so an odd number is half a point a step.
    pub armor_halves: i32,
    /// Attack speed added.
    pub attack_speed: i32,
    /// Half points of gold added to both ends of the bounty, so an odd
    /// number is half a gold a step; a part gold left over is not paid.
    pub gold_halves: i32,
    /// Whether the gold goes to one end of the bounty a step, the greatest end first and then the
    /// least in turn, rather than to both (Dota 7.42: "now gold bounty upgrade alternates between
    /// +1 min gold bounty and +1 max bounty"): then `gold_halves` is two of the gold each step adds
    /// to its end.
    pub gold_alternates: bool,
    /// Experience added to the bounty.
    pub xp: i32,
    /// World units a second added to its pace.
    pub move_speed: i32,
    /// Gold added to the bounty its fall pays every enemy seat.
    pub team_gold: i32,
}

/// Where a building's backdoor protection looks for enemy lane creeps:
/// Dota's `backdoor_protection` and `backdoor_protection_in_base`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackdoorWatch {
    /// Round itself, out to `radius` world units: a tier two tower's own.
    Own { radius: i32 },
    /// Round itself, out to `radius` world units, for its whole base: the
    /// Ancient's, which every [`InBase`](Self::InBase) building of its side
    /// holds by.
    Base { radius: i32 },
    /// Through its side's [`Base`](Self::Base) watch.
    InBase,
}

/// Which unit of Dota's a definition stands for, by the keys of the wire's unit registry
/// (`registry/ids.txt`): what its model, animations and sounds are named after.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// No unit of Dota's: a definition a test makes up.
    None,
    /// One unit, whichever side it fights for.
    Unit(&'static str),
    /// A unit of each side, Radiant's first (`npc_dota_goodguys_*`, then `npc_dota_badguys_*`).
    Sided(&'static str, &'static str),
    /// A lane tower, which its place on the map names ([`tower_key`](crate::tower_key)).
    Tower,
    /// A barracks, which its place on the map names ([`barracks_key`](crate::barracks_key)).
    Barracks,
}

/// The plain form of one kind of unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitDef {
    /// What kind of thing it is.
    pub kind: UnitKind,
    /// Which unit of Dota's it is.
    pub template: Template,
    /// The NPC level at creation, before player experience.
    pub base_level: u8,
    /// How strong it is, for a lane creep. Absent for any other unit.
    pub tier: Option<CreepTier>,
    /// Attributes it spawns with. All zero for whatever has none.
    pub attributes: Attributes,
    /// Which attribute pays its attack damage. Absent for whatever has none.
    pub primary: Option<Attribute>,
    /// Health it spawns with, before strength.
    pub max_hp: i32,
    /// Mana it spawns with, before intelligence. Zero for whatever casts
    /// nothing.
    pub max_mana: i32,
    /// Health mended each tick.
    pub hp_regen: Fixed,
    /// Mana mended each tick.
    pub mana_regen: Fixed,
    /// The least damage one attack deals, before the primary attribute.
    /// Zero for whatever does not attack.
    pub damage: i32,
    /// How much more one attack may deal: each swing adds a whole number
    /// drawn evenly from `0..=damage_spread`. Zero for a fixed amount.
    pub damage_spread: i32,
    /// How far it reaches, edge to edge, in world units.
    pub attack_range: i32,
    /// How far it looks for something to attack, in world units.
    pub acquisition: i32,
    /// Milliseconds between the starts of two attacks at
    /// [`rules::BASE_ATTACK_SPEED`].
    pub attack_time: u32,
    /// The attack speed it has before anything raises it.
    pub attack_speed: i32,
    /// Milliseconds from the start of an attack to the hit.
    pub attack_point: u32,
    /// Milliseconds after the hit before it may move again.
    pub attack_backswing: u32,
    /// Speed of the missile it throws, in world units per second. Absent for a
    /// melee attack.
    pub projectile_speed: Option<i32>,
    /// Armor, reducing physical damage, before agility.
    pub armor: i32,
    /// Minimum effective armor floor enforced on derived stats and physical mitigation.
    pub min_armor: Option<i32>,
    /// Magic resistance, percent.
    pub magic_resist_pct: i32,
    /// World units per second on the ground. Zero for whatever cannot walk.
    pub move_speed: i32,
    /// Brads per tick it turns.
    pub turn_rate: u16,
    /// Native class override when a semantic kind contains several facing policies (wards).
    pub facing_class: Option<crate::UnitFacingClass>,
    /// How far it sees by day, in world units.
    pub day_vision: i32,
    /// How far it sees by night, in world units.
    pub night_vision: i32,
    /// How far it reveals what hides, in world units. Zero for whatever gives
    /// no true sight.
    pub true_sight: i32,
    /// Whether the other side sees it only through true sight.
    pub hides: bool,
    /// Ordinary vision is suppressed inside a boss pit.
    pub pit_blind: bool,
    /// Whether neutrals with a ward-clearing policy seek this unit.
    pub neutral_ward_target: bool,
    /// Whether it flies: closed ground is nothing to it.
    pub flies: bool,
    /// Passes terrain and pathing obstacles while its vision remains grounded.
    pub pathing_flight: bool,
    /// Trees are passable; terrain, structures and ground vision still apply.
    pub tree_walking: bool,
    /// Other units cannot carry this body with forced movement.
    pub forced_move_immune: bool,
    /// Whether it only carries for another: what is in its bag is worth
    /// nothing to it.
    pub porter: bool,
    /// Whether its pace knows no upper limit, as Dota's courier's does: no
    /// haste of it stops at [`rules::MAX_MOVE_SPEED`].
    pub unbounded_pace: bool,
    /// Collision size: how near another body's centre may come, less that
    /// body's own, in world units. Zero for what has no body.
    pub collision: i32,
    /// Bound radius: where its edge is for attack range, cast range and
    /// areas, in world units.
    pub bound: i32,
    /// Whether damage passes it by.
    pub invulnerable: bool,
    /// Whether the fountain's Rejuvenation Aura shelters it while it wears the
    /// aura's buff, as it does Dota's couriers: invulnerable, and moving at
    /// [`rules::COURIER_FOUNTAIN_SPEED`].
    pub fountain_shelters: bool,
    /// Whether it is spell immune: an enemy's spell passes it by unless the
    /// spell [`pierces`](crate::AbilityDef::pierces) it.
    pub spell_immune: bool,
    /// Its health counted in hits, `max_hp` of them in all: Dota's hits to
    /// kill. Absent for health that damage takes.
    pub hit_count: Option<HitCount>,
    /// Whether it counts as ancient.
    pub ancient: bool,
    /// Whether it is a Dota creep-hero (`ConsideredHero = 1`: Brewlings, Familiars, Warlock
    /// Golems, Astral Spirit, Spirit Bear).
    pub creep_hero: bool,
    /// Whether standing inside a neutral camp's trigger volume blocks the camp from spawning.
    pub blocks_camp: bool,
    /// Attacks only land when launched from one of the map's boss zones.
    pub pit_attacked: bool,
    /// Gold killing it pays.
    pub bounty_gold: GoldRange,
    /// Gold its fall pays every seat of the side that brought it down, half
    /// to every seat of both sides on a deny. Zero for whatever pays none.
    pub bounty_team: i32,
    /// Experience killing it pays.
    pub bounty_xp: i32,
    /// What each level past the first adds.
    pub per_level: Growth,
    /// What each upgrade interval adds.
    pub per_upgrade: Growth,
    /// The auras it carries of its own, beside those of its abilities.
    pub auras: &'static [Aura],
    /// Its backdoor protection. Absent for whatever has none.
    pub backdoor: Option<BackdoorWatch>,
    /// What its own passives have it wear from the start and for good, as
    /// Dota's intrinsic modifiers: the fountain's
    /// [`ModifierKind::FountainPassive`].
    pub innate: &'static [ModifierKind],
}

/// The gold a unit's fall pays after `steps` upgrade intervals: its `base` raised by what its
/// `growth` adds each step. The one place that says how an upgrade adds gold: to both ends of the
/// range, or (a neutral, Dota 7.42: "Now gold bounty upgrade alternates between +1 min gold bounty
/// and +1 max bounty") to the greatest end and the least in turn, the greatest first: at upgrade
/// level `L` the least end holds `L / 2` times the gold of a step and the greatest `(L + 1) / 2`
/// times, so level one raises the greatest end by 1, level two both, level three the greatest by
/// 2 and the least by 1.
pub const fn upgraded_bounty_gold(base: GoldRange, growth: &Growth, steps: i32) -> GoldRange {
    let gold = growth.gold_halves / 2;
    if growth.gold_alternates {
        GoldRange::new(
            base.min + gold * (steps / 2),
            base.max + gold * ((steps + 1) / 2),
        )
    } else {
        base.raised(growth.gold_halves * steps / 2)
    }
}

impl UnitDef {
    /// The gold range and experience awarded for killing this creep after
    /// `upgrades` intervals ([`upgraded_bounty_gold`]).
    #[must_use]
    pub fn upgraded_bounty(&self, upgrades: u32) -> (GoldRange, i32) {
        let steps = i32::try_from(upgrades).expect("upgrade count fits an i32");
        let gold = upgraded_bounty_gold(self.bounty_gold, &self.per_upgrade, steps);
        let experience = self.bounty_xp + self.per_upgrade.xp * steps;
        (gold, experience)
    }

    /// Sets the intrinsic modifiers worn from spawn ([`Self::innate`]).
    #[must_use]
    pub const fn with_innate(mut self, innate: &'static [ModifierKind]) -> Self {
        self.innate = innate;
        self
    }

    /// Overrides the collision size ([`Self::collision`]).
    #[must_use]
    pub const fn with_collision(mut self, collision: i32) -> Self {
        self.collision = collision;
        self
    }

    /// Overrides the bound radius ([`Self::bound`]).
    #[must_use]
    pub const fn with_bound(mut self, bound: i32) -> Self {
        self.bound = bound;
        self
    }

    /// Sets the unit's intrinsic auras ([`Self::auras`]).
    #[must_use]
    pub const fn with_auras(mut self, auras: &'static [Aura]) -> Self {
        self.auras = auras;
        self
    }

    /// Whether this unit definition is a Dota creep-hero (`ConsideredHero = 1`,
    /// `DOTA_NPC_UNIT_RELATIONSHIP_TYPE_HERO` non-hero body: Spirit Bear, Brewlings,
    /// Visage Familiars, Warlock Golems, Astral Spirit).
    #[must_use]
    pub const fn is_creep_hero(&self) -> bool {
        self.creep_hero
    }
}

/// No gain at all.
pub(crate) const NO_GROWTH: Growth = Growth {
    attributes: Attributes::ZERO,
    hp: 0,
    mana: 0,
    damage: 0,
    armor_halves: 0,
    attack_speed: 0,
    gold_halves: 0,
    gold_alternates: false,
    xp: 0,
    move_speed: 0,
    team_gold: 0,
};

/// Nothing at all, so a definition names only the fields that differ.
pub(crate) const BARE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    template: crate::Template::None,
    base_level: 1,
    tier: None,
    attributes: Attributes::ZERO,
    primary: None,
    max_hp: 0,
    max_mana: 0,
    hp_regen: Fixed::ZERO,
    mana_regen: Fixed::ZERO,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 0,
    attack_speed: rules::BASE_ATTACK_SPEED,
    attack_point: 0,
    attack_backswing: 0,
    projectile_speed: None,
    armor: 0,
    min_armor: None,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: 0,
    facing_class: None,
    day_vision: 0,
    night_vision: 0,
    true_sight: 0,
    hides: false,
    pit_blind: false,
    neutral_ward_target: false,
    flies: false,
    pathing_flight: false,
    tree_walking: false,
    forced_move_immune: false,
    porter: false,
    unbounded_pace: false,
    collision: 0,
    bound: 0,
    invulnerable: false,
    fountain_shelters: false,
    spell_immune: false,
    hit_count: None,
    ancient: false,
    creep_hero: false,
    blocks_camp: true,
    pit_attacked: false,
    bounty_gold: GoldRange::ZERO,
    bounty_team: 0,
    bounty_xp: 0,
    per_level: NO_GROWTH,
    per_upgrade: NO_GROWTH,
    auras: &[],
    backdoor: None,
    innate: &[],
};

// The lane creeps' numbers are the game's `scripts/npc/npc_units.txt`
// (client 6874, 2026-07-31) and the creep abilities of its
// `npc_abilities.txt`, checked against Liquipedia's *Lane Creeps* (oldid
// 2401399, read 2026-10-10) and *Flagbearer Creep* (oldid 2364908) and dated
// by Valve's patch notes 7.39 to 7.41; hull radii from the Valve Developer
// Community's *BoundsHullName Size Reference*.

/// A melee lane creep.
pub const MELEE_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_melee",
        "npc_dota_creep_badguys_melee",
    ),
    kind: UnitKind::CreepMelee,
    base_level: crate::creep_data::GOODGUYS_MELEE.first("Level").int() as u8,
    tier: Some(CreepTier::Normal),
    max_hp: rules::MELEE_CREEP_HP,
    damage: rules::MELEE_CREEP_ATTACK_DAMAGE,
    damage_spread: rules::MELEE_CREEP_DAMAGE_SPREAD,
    attack_range: rules::MELEE_CREEP_ATTACK_RANGE,
    acquisition: rules::MELEE_CREEP_ACQUISITION,
    attack_time: rules::CREEP_ATTACK_TIME,
    attack_point: rules::MELEE_CREEP_ATTACK_POINT,
    attack_backswing: rules::MELEE_CREEP_ATTACK_BACKSWING,
    armor: rules::MELEE_CREEP_ARMOR,
    move_speed: rules::CREEP_MOVE_SPEED,
    turn_rate: rules::TURN_RATE_BRADS,
    day_vision: rules::CREEP_VISION,
    night_vision: rules::CREEP_VISION,
    collision: rules::MELEE_CREEP_COLLISION,
    bound: rules::MELEE_CREEP_BOUND,
    bounty_gold: rules::MELEE_CREEP_BOUNTY,
    bounty_xp: rules::MELEE_CREEP_XP,
    hp_regen: rules::MELEE_CREEP_HP_REGEN,
    per_upgrade: Growth {
        hp: rules::MELEE_UPGRADE_HP,
        damage: rules::MELEE_UPGRADE_DAMAGE,
        gold_halves: 2 * rules::MELEE_UPGRADE_GOLD,
        ..NO_GROWTH
    },
    ..BARE_UNIT
};

/// What a flagbearer mends in the creeps marching with it, and the magic
/// resistance it grows into with the upgrade intervals it spawned after:
/// Dota's `flagbearer_creep_aura_effect`, a passive a Break silences.
const FLAGBEARER_AURAS: [Aura; 1] = [Aura {
    growth_clock: Some(crate::GrowthClock {
        first_after_horn: rules::WAVE_UPGRADE_PERIOD * rules::WAVE_PERIOD_TICKS,
        period: rules::WAVE_UPGRADE_PERIOD * rules::WAVE_PERIOD_TICKS,
        cap: rules::FLAGBEARER_AURA_MAGIC_RESIST_CAP,
    }),
    whom: Whom::Allies,
    reaches: Reach::Units,
    radius: rules::FLAGBEARER_AURA_RADIUS,
    linger: rules::AURA_LINGER_TICKS,
    breakable: true,
    invulnerable: false,
    water: false,
    modifier: AuraModifier::Kind(ModifierKind::Inspired {
        hp_per_second: rules::FLAGBEARER_AURA_REGEN,
        magic_resist_pct: 0,
    }),
}];

/// A melee lane creep carrying the flag. Upgrades as a melee creep does.
pub const FLAGBEARER_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_flagbearer",
        "npc_dota_creep_badguys_flagbearer",
    ),
    kind: UnitKind::CreepFlagbearer,
    magic_resist_pct: rules::FLAGBEARER_MAGIC_RESIST_PCT,
    bounty_xp: rules::FLAGBEARER_XP,
    auras: &FLAGBEARER_AURAS,
    ..MELEE_CREEP
};

/// A super flagbearer creep: what spawns once the enemy melee barracks of
/// the lane has fallen.
pub const SUPER_FLAGBEARER_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_flagbearer_upgraded",
        "npc_dota_creep_badguys_flagbearer_upgraded",
    ),
    kind: UnitKind::CreepFlagbearer,
    magic_resist_pct: rules::FLAGBEARER_MAGIC_RESIST_PCT,
    bounty_xp: rules::SUPER_FLAGBEARER_XP,
    auras: &FLAGBEARER_AURAS,
    ..SUPER_MELEE_CREEP
};

/// A mega flagbearer creep, once every enemy barracks has fallen.
pub const MEGA_FLAGBEARER_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_flagbearer_upgraded_mega",
        "npc_dota_creep_badguys_flagbearer_upgraded_mega",
    ),
    kind: UnitKind::CreepFlagbearer,
    magic_resist_pct: rules::FLAGBEARER_MAGIC_RESIST_PCT,
    bounty_xp: rules::SUPER_FLAGBEARER_XP,
    auras: &FLAGBEARER_AURAS,
    ..MEGA_MELEE_CREEP
};

/// A ranged lane creep.
pub const RANGED_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_ranged",
        "npc_dota_creep_badguys_ranged",
    ),
    kind: UnitKind::CreepRanged,
    base_level: crate::creep_data::GOODGUYS_RANGED.first("Level").int() as u8,
    max_mana: crate::creep_data::GOODGUYS_RANGED.first("StatusMana").int(),
    mana_regen: crate::per_tick_of(crate::creep_data::GOODGUYS_RANGED.first("StatusManaRegen")),
    max_hp: rules::RANGED_CREEP_HP,
    damage: rules::RANGED_CREEP_ATTACK_DAMAGE,
    damage_spread: rules::RANGED_CREEP_DAMAGE_SPREAD,
    attack_range: rules::RANGED_CREEP_ATTACK_RANGE,
    acquisition: rules::RANGED_CREEP_ACQUISITION,
    attack_point: rules::RANGED_CREEP_ATTACK_POINT,
    armor: rules::RANGED_CREEP_ARMOR,
    attack_backswing: rules::RANGED_CREEP_ATTACK_BACKSWING,
    projectile_speed: Some(rules::RANGED_CREEP_PROJECTILE_SPEED),
    collision: rules::RANGED_CREEP_COLLISION,
    bound: rules::RANGED_CREEP_BOUND,
    bounty_gold: rules::RANGED_CREEP_BOUNTY,
    bounty_xp: rules::RANGED_CREEP_XP,
    hp_regen: rules::RANGED_CREEP_HP_REGEN,
    per_upgrade: Growth {
        hp: rules::RANGED_UPGRADE_HP,
        damage: rules::RANGED_UPGRADE_DAMAGE,
        gold_halves: 2 * rules::RANGED_UPGRADE_GOLD,
        xp: rules::RANGED_UPGRADE_XP,
        ..NO_GROWTH
    },
    ..MELEE_CREEP
};

/// A super melee creep: what spawns once the enemy melee barracks of the
/// lane has fallen.
pub const SUPER_MELEE_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_melee_upgraded",
        "npc_dota_creep_badguys_melee_upgraded",
    ),
    tier: Some(CreepTier::Super),
    base_level: crate::creep_data::GOODGUYS_MELEE_UPGRADED
        .first("Level")
        .int() as u8,
    max_hp: rules::SUPER_MELEE_HP,
    damage: rules::SUPER_MELEE_ATTACK_DAMAGE,
    damage_spread: rules::SUPER_MELEE_DAMAGE_SPREAD,
    armor: rules::SUPER_MELEE_ARMOR,
    bounty_gold: rules::SUPER_MELEE_BOUNTY,
    bounty_xp: rules::SUPER_MELEE_XP,
    per_upgrade: Growth {
        hp: rules::SUPER_MELEE_UPGRADE_HP,
        damage: rules::SUPER_MELEE_UPGRADE_DAMAGE,
        gold_halves: rules::SUPER_MELEE_UPGRADE_GOLD_HALVES,
        ..NO_GROWTH
    },
    ..MELEE_CREEP
};

/// A mega melee creep, once every enemy barracks has fallen: a fully
/// upgraded super one whose bounty alone still grows.
pub const MEGA_MELEE_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_melee_upgraded_mega",
        "npc_dota_creep_badguys_melee_upgraded_mega",
    ),
    tier: Some(CreepTier::Mega),
    max_hp: rules::MEGA_MELEE_HP,
    damage: rules::MEGA_MELEE_ATTACK_DAMAGE,
    per_upgrade: Growth {
        gold_halves: rules::SUPER_MELEE_UPGRADE_GOLD_HALVES,
        ..NO_GROWTH
    },
    ..SUPER_MELEE_CREEP
};

pub const SUPER_RANGED_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_ranged_upgraded",
        "npc_dota_creep_badguys_ranged_upgraded",
    ),
    tier: Some(CreepTier::Super),
    max_hp: rules::SUPER_RANGED_HP,
    damage: rules::SUPER_RANGED_ATTACK_DAMAGE,
    damage_spread: rules::SUPER_RANGED_DAMAGE_SPREAD,
    armor: rules::SUPER_RANGED_ARMOR,
    bounty_gold: rules::SUPER_RANGED_BOUNTY,
    bounty_xp: rules::SUPER_RANGED_XP,
    per_upgrade: Growth {
        hp: rules::SUPER_RANGED_UPGRADE_HP,
        damage: rules::SUPER_RANGED_UPGRADE_DAMAGE,
        gold_halves: 2 * rules::SUPER_RANGED_UPGRADE_GOLD,
        ..NO_GROWTH
    },
    ..RANGED_CREEP
};

/// A mega ranged creep, once every enemy barracks has fallen: a fully
/// upgraded super one whose bounty alone still grows.
pub const MEGA_RANGED_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_creep_goodguys_ranged_upgraded_mega",
        "npc_dota_creep_badguys_ranged_upgraded_mega",
    ),
    tier: Some(CreepTier::Mega),
    max_hp: rules::MEGA_RANGED_HP,
    damage: rules::MEGA_RANGED_ATTACK_DAMAGE,
    per_upgrade: Growth {
        gold_halves: 2 * rules::SUPER_RANGED_UPGRADE_GOLD,
        ..NO_GROWTH
    },
    ..SUPER_RANGED_CREEP
};

/// A siege creep. Takes no upgrades.
pub const SIEGE_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided("npc_dota_goodguys_siege", "npc_dota_badguys_siege"),
    kind: UnitKind::CreepSiege,
    base_level: crate::creep_data::GOODGUYS_SIEGE.first("Level").int() as u8,
    max_hp: rules::SIEGE_CREEP_HP,
    damage: rules::SIEGE_CREEP_ATTACK_DAMAGE,
    damage_spread: rules::SIEGE_CREEP_DAMAGE_SPREAD,
    attack_range: rules::SIEGE_CREEP_ATTACK_RANGE,
    acquisition: rules::SIEGE_CREEP_ACQUISITION,
    attack_time: rules::SIEGE_CREEP_ATTACK_TIME,
    attack_point: rules::SIEGE_CREEP_ATTACK_POINT,
    attack_backswing: rules::SIEGE_CREEP_ATTACK_BACKSWING,
    projectile_speed: Some(rules::SIEGE_CREEP_PROJECTILE_SPEED),
    armor: rules::SIEGE_CREEP_ARMOR,
    magic_resist_pct: rules::SIEGE_CREEP_MAGIC_RESIST_PCT,
    collision: rules::SIEGE_CREEP_COLLISION,
    bound: rules::SIEGE_CREEP_BOUND,
    bounty_gold: rules::SIEGE_CREEP_BOUNTY,
    bounty_xp: rules::SIEGE_CREEP_XP,
    hp_regen: Fixed::ZERO,
    per_upgrade: NO_GROWTH,
    ..MELEE_CREEP
};

/// Standard hero hull `(collision, bound)` for `DOTA_HULL_SIZE_HERO` (`(27, 24)`).
pub const HERO_HULL: (i32, i32) = (rules::HERO_COLLISION, rules::HERO_BOUND);

/// Small hero hull `(collision, bound)` for `DOTA_HULL_SIZE_SMALL` (`(18, 8)`).
pub const SMALL_HULL: (i32, i32) = (rules::RANGED_CREEP_COLLISION, rules::RANGED_CREEP_BOUND);

/// A hero at level one.
pub const HERO: UnitDef = UnitDef {
    kind: UnitKind::Hero,
    attributes: rules::HERO_ATTRIBUTES,
    primary: Some(Attribute::Agility),
    max_hp: rules::HERO_HP,
    max_mana: rules::HERO_MANA,
    hp_regen: rules::HERO_HP_REGEN,
    mana_regen: rules::HERO_MANA_REGEN,
    damage: rules::HERO_ATTACK_DAMAGE,
    attack_range: rules::HERO_ATTACK_RANGE,
    acquisition: rules::ACQUISITION_RANGE,
    attack_time: rules::HERO_ATTACK_TIME,
    attack_point: rules::HERO_ATTACK_POINT,
    attack_backswing: rules::HERO_ATTACK_BACKSWING,
    projectile_speed: Some(rules::HERO_PROJECTILE_SPEED),
    armor: rules::HERO_ARMOR,
    magic_resist_pct: rules::HERO_MAGIC_RESIST_PCT,
    move_speed: rules::HERO_MOVE_SPEED,
    turn_rate: rules::TURN_RATE_BRADS,
    day_vision: rules::HERO_DAY_VISION,
    night_vision: rules::HERO_NIGHT_VISION,
    collision: rules::HERO_COLLISION,
    bound: rules::HERO_BOUND,
    per_level: Growth {
        attributes: rules::HERO_ATTRIBUTES_PER_LEVEL,
        hp: rules::HERO_HP_PER_LEVEL,
        mana: rules::HERO_MANA_PER_LEVEL,
        damage: rules::HERO_ATTACK_DAMAGE_PER_LEVEL,
        ..NO_GROWTH
    },
    ..BARE_UNIT
};

/// A super siege creep: the same wagon hitting harder.
pub const SUPER_SIEGE_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_goodguys_siege_upgraded",
        "npc_dota_badguys_siege_upgraded",
    ),
    tier: Some(CreepTier::Super),
    base_level: crate::creep_data::GOODGUYS_SIEGE_UPGRADED
        .first("Level")
        .int() as u8,
    damage: rules::SUPER_SIEGE_ATTACK_DAMAGE,
    damage_spread: rules::SUPER_SIEGE_DAMAGE_SPREAD,
    ..SIEGE_CREEP
};

/// A mega siege creep, once every enemy barracks has fallen: the super one under another name
/// (Liquipedia, *Siege Creep*: "the same unit with a different name"; `npc_units.txt` gives
/// both the same numbers).
pub const MEGA_SIEGE_CREEP: UnitDef = UnitDef {
    template: crate::Template::Sided(
        "npc_dota_goodguys_siege_upgraded_mega",
        "npc_dota_badguys_siege_upgraded_mega",
    ),
    tier: Some(CreepTier::Mega),
    ..SUPER_SIEGE_CREEP
};

pub const BARRACKS_MELEE: UnitDef = UnitDef {
    template: crate::Template::Barracks,
    kind: UnitKind::Barracks,
    max_hp: rules::RAX_MELEE_HP,
    hp_regen: rules::RAX_MELEE_HP_REGEN,
    armor: rules::RAX_MELEE_ARMOR,
    day_vision: rules::RAX_DAY_VISION,
    night_vision: rules::RAX_NIGHT_VISION,
    collision: rules::RAX_COLLISION,
    bound: rules::RAX_BOUND,
    bounty_gold: rules::RAX_BOUNTY,
    bounty_team: rules::RAX_MELEE_TEAM_BOUNTY,
    backdoor: Some(BackdoorWatch::InBase),
    ..BARE_UNIT
};

pub const BARRACKS_RANGED: UnitDef = UnitDef {
    template: crate::Template::Barracks,
    kind: UnitKind::Barracks,
    max_hp: rules::RAX_RANGED_HP,
    armor: rules::RAX_RANGED_ARMOR,
    day_vision: rules::RAX_DAY_VISION,
    night_vision: rules::RAX_NIGHT_VISION,
    collision: rules::RAX_COLLISION,
    bound: rules::RAX_BOUND,
    bounty_gold: rules::RAX_BOUNTY,
    bounty_team: rules::RAX_RANGED_TEAM_BOUNTY,
    backdoor: Some(BackdoorWatch::InBase),
    ..BARE_UNIT
};

/// A filler statue: it pays its bounty when it falls and does nothing else.
pub const FILLER: UnitDef = UnitDef {
    template: crate::Template::Sided("npc_dota_goodguys_fillers", "npc_dota_badguys_fillers"),
    kind: UnitKind::Filler,
    max_hp: rules::FILLER_HP,
    armor: rules::FILLER_ARMOR,
    day_vision: rules::FILLER_DAY_VISION,
    night_vision: rules::FILLER_NIGHT_VISION,
    collision: rules::FILLER_COLLISION,
    bound: rules::FILLER_BOUND,
    bounty_gold: GoldRange::exactly(rules::FILLER_BOUNTY),
    backdoor: Some(BackdoorWatch::InBase),
    ..BARE_UNIT
};

pub const RADIANT_ANCIENT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_goodguys_fort"),
    kind: UnitKind::Ancient,
    max_hp: rules::ANCIENT_HP,
    hp_regen: rules::ANCIENT_HP_REGEN,
    armor: rules::ANCIENT_ARMOR,
    day_vision: rules::ANCIENT_VISION,
    night_vision: rules::ANCIENT_VISION,
    collision: rules::RADIANT_ANCIENT_COLLISION,
    bound: rules::RADIANT_ANCIENT_BOUND,
    backdoor: Some(BackdoorWatch::Base {
        radius: rules::BACKDOOR_BASE_RADIUS,
    }),
    ..BARE_UNIT
};

/// The Dire Ancient: the same building on a wider footprint.
pub const DIRE_ANCIENT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_badguys_fort"),
    collision: rules::DIRE_ANCIENT_COLLISION,
    bound: rules::DIRE_ANCIENT_BOUND,
    ..RADIANT_ANCIENT
};

/// The Ancient a side raises. The jungle raises the Radiant one.
pub fn ancient_of(team: Team) -> &'static UnitDef {
    match team {
        Team::Radiant | Team::Neutral | Team::Demo => &RADIANT_ANCIENT,
        Team::Dire => &DIRE_ANCIENT,
    }
}

/// What a fountain mends on its own side standing in it: Dota's
/// `modifier_fountain_aura`, a building's. It mends heroes, creeps and
/// couriers, the invulnerable among them, but no building and no ward.
const FOUNTAIN_AURAS: [Aura; 1] = [Aura {
    growth_clock: None,
    whom: Whom::Allies,
    reaches: Reach::Living,
    radius: rules::FOUNTAIN_HEAL_RADIUS,
    linger: rules::FOUNTAIN_HEAL_LINGER_TICKS,
    breakable: false,
    invulnerable: true,
    water: false,
    modifier: AuraModifier::Kind(ModifierKind::Fountain {
        hp_pct: rules::FOUNTAIN_HEAL_HP_PCT,
        mana_pct: rules::FOUNTAIN_HEAL_MANA_PCT,
    }),
}];

const DIRE_FOUNTAIN_AURAS: [Aura; 1] = [Aura {
    radius: rules::DIRE_FOUNTAIN_HEAL_RADIUS,
    ..FOUNTAIN_AURAS[0]
}];

pub const FOUNTAIN: UnitDef = UnitDef {
    template: crate::Template::Unit("ent_dota_fountain_good"),
    kind: UnitKind::Fountain,
    max_hp: rules::FOUNTAIN_HP,
    auras: &FOUNTAIN_AURAS,
    damage: rules::FOUNTAIN_ATTACK_DAMAGE,
    damage_spread: rules::FOUNTAIN_DAMAGE_SPREAD,
    attack_range: rules::FOUNTAIN_ATTACK_RANGE,
    acquisition: rules::FOUNTAIN_ATTACK_RANGE,
    attack_time: rules::FOUNTAIN_ATTACK_TIME,
    attack_point: rules::FOUNTAIN_ATTACK_POINT,
    attack_backswing: rules::FOUNTAIN_ATTACK_BACKSWING,
    projectile_speed: Some(rules::FOUNTAIN_PROJECTILE_SPEED),
    day_vision: rules::FOUNTAIN_VISION,
    night_vision: rules::FOUNTAIN_VISION,
    true_sight: rules::FOUNTAIN_TRUE_SIGHT,
    collision: rules::FOUNTAIN_COLLISION,
    bound: rules::FOUNTAIN_BOUND,
    invulnerable: true,
    innate: &[ModifierKind::FountainPassive],
    ..BARE_UNIT
};

pub const DIRE_FOUNTAIN: UnitDef = UnitDef {
    template: crate::Template::Unit("ent_dota_fountain_bad"),
    auras: &DIRE_FOUNTAIN_AURAS,
    ..FOUNTAIN
};

/// The fountain a side raises (Dire reaches 1400u per 7.41d+).
pub fn fountain_of(team: Team) -> &'static UnitDef {
    match team {
        Team::Dire => &DIRE_FOUNTAIN,
        Team::Radiant | Team::Neutral | Team::Demo => &FOUNTAIN,
    }
}

/// A courier (`npc_dota_courier`): it carries and does not fight. It walks
/// and levels with its owner, and flies from [`rules::COURIER_FLYING_LEVEL`]
/// on (`modifier_courier_flying`); `modifier_courier_passive_bonus` adds to
/// its pace and its bounty with every level (Liquipedia, Courier).
pub const COURIER: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_courier"),
    pit_blind: true,
    blocks_camp: false,
    ancient: true,
    kind: UnitKind::Courier,
    porter: true,
    unbounded_pace: true,
    // "Couriers are spell immune" (Liquipedia, Courier), from the start;
    // their magic resistance is 0%.
    spell_immune: true,
    // "Couriers are invulnerable while affected by the fountain's
    // Rejuvenation Aura" (Liquipedia, Courier; Fountain: "Turns couriers
    // invulnerable while affected by the buff").
    fountain_shelters: true,
    max_hp: rules::COURIER_HP,
    hit_count: Some(rules::COURIER_HITS),
    move_speed: rules::COURIER_MOVE_SPEED,
    turn_rate: rules::TURN_RATE_BRADS,
    day_vision: rules::COURIER_VISION,
    night_vision: rules::COURIER_VISION,
    collision: rules::COURIER_COLLISION,
    bound: rules::COURIER_BOUND,
    bounty_team: rules::COURIER_TEAM_BOUNTY,
    per_level: Growth {
        move_speed: rules::COURIER_MOVE_SPEED_PER_LEVEL,
        team_gold: rules::COURIER_TEAM_BOUNTY_PER_LEVEL,
        ..NO_GROWTH
    },
    ..BARE_UNIT
};

/// The slots a courier carries on its HUD, in the order they are shown.
pub const COURIER_ABILITIES: [AbilityId; 8] = [
    AbilityId::TAKE_STASH,
    AbilityId::RETURN_ITEMS,
    AbilityId::BURST,
    AbilityId::DELIVER,
    AbilityId::SHIELD,
    AbilityId::COURIER_GO_TO_SECRET_SHOP,
    AbilityId::COURIER_AUTODELIVER,
    AbilityId::COURIER_RETURN_STASH,
];

/// Hidden courier abilities kept in the courier's ability book beyond the 8 HUD slots
/// (Dota 7.42a `npc_dota_courier` `Ability9`: `courier_transfer_items_to_other_player`).
pub const COURIER_HIDDEN_ABILITIES: [AbilityId; 1] = [AbilityId::COURIER_TRANSFER_TO_OTHER];

/// An observer ward: it sees far and the other side cannot see it.
pub const OBSERVER_WARD: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_observer_wards"),
    facing_class: Some(crate::UnitFacingClass::ObserverWard),
    neutral_ward_target: true,
    kind: UnitKind::Ward,
    max_hp: rules::WARD_HP,
    hit_count: Some(rules::WARD_HITS),
    day_vision: 1600,
    night_vision: 1600,
    hides: true,
    ..BARE_UNIT
};

/// A sentry ward: it sees nothing of itself, and what it gives is true sight.
pub const SENTRY_WARD: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_sentry_wards"),
    facing_class: Some(crate::UnitFacingClass::SentryWard),
    neutral_ward_target: true,
    kind: UnitKind::Ward,
    max_hp: rules::WARD_HP,
    hit_count: Some(rules::WARD_HITS),
    day_vision: 0,
    night_vision: 0,
    true_sight: 1050,
    hides: true,
    ..BARE_UNIT
};

/// A projected, non-interactive Stone or Fire Remnant.
pub static REMNANT_UNIT: UnitDef = UnitDef {
    template: Template::Unit("npc_dota_earth_spirit_stone"),
    kind: UnitKind::WardCombat,
    max_hp: 1,
    invulnerable: true,
    forced_move_immune: true,
    ..BARE_UNIT
};

/// Ember Spirit's Fire Remnant, which looks and is handled like the Stone one.
pub static FIRE_REMNANT_UNIT: UnitDef = UnitDef {
    template: Template::Unit("npc_dota_ember_spirit_remnant"),
    ..REMNANT_UNIT
};

/// Whether a definition is one of the projected, non-interactive remnants.
#[must_use]
pub fn is_remnant(def: &UnitDef) -> bool {
    core::ptr::eq(def, &REMNANT_UNIT) || core::ptr::eq(def, &FIRE_REMNANT_UNIT)
}

/// Death Ward uses its own spell-attributed, pure-damage attacks.
pub const DEATH_WARD_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_witch_doctor_death_ward"),
    kind: UnitKind::Summon,
    ..REMNANT_UNIT
};

/// What a tower of each tier keeps its own heroes in, indexed by tier less
/// one.
const TOWER_AURAS: [[Aura; 1]; 4] = [tower_aura(0), tower_aura(1), tower_aura(2), tower_aura(3)];

/// One tier's protection: Dota's `modifier_tower_aura`, a building's.
const fn tower_aura(index: usize) -> [Aura; 1] {
    [Aura {
        growth_clock: None,
        whom: Whom::Allies,
        reaches: Reach::Heroes,
        radius: rules::TOWER_AURA_RADIUS,
        linger: rules::AURA_LINGER_TICKS,
        breakable: false,
        invulnerable: true,
        water: false,
        modifier: AuraModifier::Kind(ModifierKind::Guarded {
            armor: rules::TOWER_AURA_ARMOR[index],
            hp_per_second: rules::TOWER_AURA_REGEN[index],
        }),
    }]
}

/// A lane tower, by tier less one.
const fn tower_of(index: usize) -> UnitDef {
    UnitDef {
        template: Template::Tower,
        kind: UnitKind::Tower,
        auras: &TOWER_AURAS[index],
        true_sight: rules::TOWER_TRUE_SIGHT,
        max_hp: rules::TOWER_TIER_HP[index],
        damage: rules::TOWER_TIER_DAMAGE[index],
        damage_spread: rules::TOWER_DAMAGE_SPREAD,
        attack_range: rules::TOWER_ATTACK_RANGE,
        acquisition: rules::TOWER_ATTACK_RANGE,
        attack_time: rules::TOWER_ATTACK_TIME,
        attack_speed: rules::TOWER_ATTACK_SPEED,
        attack_point: rules::TOWER_ATTACK_POINT,
        attack_backswing: rules::TOWER_ATTACK_BACKSWING,
        projectile_speed: Some(rules::TOWER_PROJECTILE_SPEED),
        armor: rules::TOWER_TIER_ARMOR[index],
        turn_rate: rules::TOWER_TURN_RATE_BRADS,
        day_vision: rules::TOWER_DAY_VISION,
        night_vision: rules::TOWER_NIGHT_VISION[index],
        collision: rules::TOWER_COLLISION,
        bound: rules::TOWER_BOUND,
        bounty_gold: rules::TOWER_TIER_BOUNTY[index],
        bounty_team: rules::TOWER_TIER_TEAM_BOUNTY[index],
        backdoor: match index {
            0 => None,
            1 => Some(BackdoorWatch::Own {
                radius: rules::BACKDOOR_TOWER_RADIUS,
            }),
            _ => Some(BackdoorWatch::InBase),
        },
        ..BARE_UNIT
    }
}

// The buildings' numbers are the game's `npc_units.txt` (client 6957,
// 2026-10-09) where it holds them; the bounties and the Ancient's collision
// are Liquipedia's *Tower (Tier 1)* to *(Tier 4)*, *Melee Barracks* and
// *Ancient* (read 2026-10-18).

/// Lane towers, indexed by tier less one.
pub const TOWERS: [UnitDef; 4] = [tower_of(0), tower_of(1), tower_of(2), tower_of(3)];

/// The farthest any unit of the game sees, by day or by night, in world units: the most of every
/// kind of unit there is. The server asserts each unit it works out sight for is within it, so a
/// kind left out of [`max_vision`] fails a test the day it sees farther; a client works out sight
/// within it, whatever a view tells.
pub const MAX_VISION: i32 = max_vision();

/// The kinds of unit that stand on their own, not one of a table's rows: with the heroes, the
/// neutrals and the wards the items stand, every kind of unit there is. Listed by hand: a new
/// kind goes here too, or the server's sight pass asserts once one of it sees farther.
pub const FIXED_UNIT_DEFS: [&UnitDef; 32] = [
    &BARE_UNIT,
    &MELEE_CREEP,
    &FLAGBEARER_CREEP,
    &SUPER_FLAGBEARER_CREEP,
    &MEGA_FLAGBEARER_CREEP,
    &RANGED_CREEP,
    &SUPER_MELEE_CREEP,
    &MEGA_MELEE_CREEP,
    &SUPER_RANGED_CREEP,
    &MEGA_RANGED_CREEP,
    &SIEGE_CREEP,
    &SUPER_SIEGE_CREEP,
    &HERO,
    &BARRACKS_MELEE,
    &BARRACKS_RANGED,
    &FILLER,
    &RADIANT_ANCIENT,
    &DIRE_ANCIENT,
    &FOUNTAIN,
    &COURIER,
    &OBSERVER_WARD,
    &SENTRY_WARD,
    &TOWERS[0],
    &TOWERS[1],
    &TOWERS[2],
    &TOWERS[3],
    &crate::LOTUS_POOL,
    &crate::OUTPOST,
    &crate::WATCHER,
    &crate::SHRINE,
    &crate::ROSHAN,
    &MEGA_SIEGE_CREEP,
];

const fn max_vision() -> i32 {
    const fn sight(most: i32, def: &UnitDef) -> i32 {
        let farther = if def.day_vision > def.night_vision {
            def.day_vision
        } else {
            def.night_vision
        };
        if farther > most { farther } else { most }
    }
    let mut most = 0;
    let mut at = 0;
    while at < FIXED_UNIT_DEFS.len() {
        most = sight(most, FIXED_UNIT_DEFS[at]);
        at += 1;
    }
    let mut at = 0;
    while at < crate::HEROES.len() {
        most = sight(most, crate::HEROES[at].unit);
        at += 1;
    }
    let mut at = 0;
    while at < crate::NEUTRALS.len() {
        most = sight(most, &crate::NEUTRALS[at].def);
        at += 1;
    }
    let mut at = 0;
    while at < crate::ITEMS.len() {
        if let crate::UseSpec::Ward { units, .. } = crate::ITEMS[at].effect {
            let mut level = 0;
            while level < units.len() {
                most = sight(most, units[level].unit());
                level += 1;
            }
        }
        at += 1;
    }
    // Take Aim active grants up to +1250 bonus vision on top of Sniper's 1800 day vision.
    let sniper_take_aim = crate::SNIPER.day_vision + crate::rules::TAKE_AIM_BONUS_VISION[3];
    if sniper_take_aim > most {
        most = sniper_take_aim;
    }
    most
}

/// The plain form of a tower of this tier, counted from one.
#[inline]
pub fn tower_def(tier: u8) -> &'static UnitDef {
    &TOWERS[usize::from(tier.clamp(1, 4)) - 1]
}

/// The definition of a lane creep kind. Absent for every other kind.
#[inline]
pub const fn lane_creep_def(kind: UnitKind) -> Option<&'static UnitDef> {
    match kind {
        UnitKind::CreepMelee => Some(&MELEE_CREEP),
        UnitKind::CreepFlagbearer => Some(&FLAGBEARER_CREEP),
        UnitKind::CreepRanged => Some(&RANGED_CREEP),
        UnitKind::CreepSiege => Some(&SIEGE_CREEP),
        _ => None,
    }
}

/// A destroyable ground item: one attack, unaffected by spells or damage amount.
pub const GROUND_ITEM: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    max_hp: 1,
    hit_count: Some(crate::HitCount::hits(1, 1, 1)),
    ..BARE_UNIT
};
pub const UNBREAKABLE_ITEM: UnitDef = UnitDef {
    invulnerable: true,
    ..GROUND_ITEM
};

/// The Radigull's one-pip egg. An illusion attack spends a quarter-pip.
pub const RADIGULL_EGG: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_radigull_egg"),
    max_hp: crate::QUARTERS_A_PIP,
    hit_count: Some(HitCount::pips(false)),
    ..GROUND_ITEM
};

// Book of the Dead's summons (`item_demonicon`): the level 3 Necronomicon bodies of the game's
// `npc_units.txt` (client 7029), at the doubled health (2 * StatusHealth: 1600 for the Warrior,
// 1300 for the Archer) and mean attack damage its shipped tooltip gives them
// (`DOTA_Tooltip_Ability_item_demonicon_Note0`/`Note1`: 134 for the Warrior, 131 for the Archer).
// Warrior carries Mana Break, Last Will, and True Sight; Archer carries active Purge and the
// attack/move speed aura.

/// A Demonic Warrior (`npc_dota_necronomicon_warrior_3`).
pub const NECRONOMICON_WARRIOR: UnitDef = {
    let row = crate::unit_data::NECRONOMICON_WARRIOR_3_UNIT;
    UnitDef {
        template: crate::Template::Unit(row.key),
        kind: UnitKind::CreepNeutral,
        max_hp: row.first("StatusHealth").int() * 2,
        hp_regen: crate::hero_data::per_tick_of(row.first("StatusHealthRegen")),
        damage: 127,
        damage_spread: row.first("AttackDamageMax").int() - row.first("AttackDamageMin").int(),
        attack_range: row.first("AttackRange").int(),
        acquisition: row.first("AttackAcquisitionRange").int(),
        attack_time: row.first("AttackRate").0 as u32,
        attack_speed: row.first("BaseAttackSpeed").int(),
        attack_point: row.first("AttackAnimationPoint").0 as u32,
        attack_backswing: 300,
        armor: row.first("ArmorPhysical").int(),
        magic_resist_pct: row.first("MagicalResistance").int(),
        move_speed: row.first("MovementSpeed").int(),
        turn_rate: rules::TURN_RATE_BRADS,
        day_vision: row.first("VisionDaytimeRange").int(),
        night_vision: row.first("VisionNighttimeRange").int(),
        true_sight: 1000,
        collision: rules::MELEE_CREEP_COLLISION,
        bound: rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange::new(
            row.first("BountyGoldMin").int(),
            row.first("BountyGoldMax").int(),
        ),
        bounty_xp: row.first("BountyXP").int(),
        ..BARE_UNIT
    }
};

/// Attack and movement bonuses of `necronomicon_archer_aoe` by trained rank.
pub const fn necronomicon_archer_aura(rank: u8) -> crate::StatDelta {
    let (move_speed_pct, attack_speed) = match rank {
        0 => (0, 0),
        1 => (5, 10),
        2 => (7, 15),
        _ => (9, 20),
    };
    crate::StatDelta {
        move_speed_pct,
        attack_speed,
        ..crate::StatDelta::ZERO
    }
}

/// Build 6997 `necronomicon_archer_aoe` carries the rank-three values on the Demonic Archer.
const DEMONIC_ARCHER_AURAS: [Aura; 1] = [Aura {
    growth_clock: None,
    whom: Whom::Allies,
    reaches: Reach::Living,
    radius: 1200,
    linger: rules::AURA_LINGER_TICKS,
    breakable: true,
    invulnerable: false,
    water: false,
    modifier: AuraModifier::StatMod {
        effect: dotaoss_proto::EffectId::NECRONOMICON_ARCHER_AURA,
        delta: necronomicon_archer_aura(3),
        flags: crate::ModFlags::NONE,
    },
}];

/// A Demonic Archer (`npc_dota_necronomicon_archer_3`).
pub const NECRONOMICON_ARCHER: UnitDef = {
    let row = crate::unit_data::NECRONOMICON_ARCHER_3_UNIT;
    UnitDef {
        template: crate::Template::Unit(row.key),
        auras: &DEMONIC_ARCHER_AURAS,
        kind: UnitKind::CreepNeutral,
        max_hp: row.first("StatusHealth").int() * 2,
        hp_regen: crate::hero_data::per_tick_of(row.first("StatusHealthRegen")),
        damage: 126,
        damage_spread: row.first("AttackDamageMax").int() - row.first("AttackDamageMin").int(),
        attack_range: row.first("AttackRange").int(),
        acquisition: row.first("AttackAcquisitionRange").int(),
        attack_time: row.first("AttackRate").0 as u32,
        attack_speed: row.first("BaseAttackSpeed").int(),
        attack_point: row.first("AttackAnimationPoint").0 as u32,
        attack_backswing: 300,
        projectile_speed: Some(row.first("ProjectileSpeed").int()),
        armor: row.first("ArmorPhysical").int(),
        magic_resist_pct: row.first("MagicalResistance").int(),
        move_speed: row.first("MovementSpeed").int(),
        turn_rate: rules::TURN_RATE_BRADS,
        day_vision: row.first("VisionDaytimeRange").int(),
        night_vision: row.first("VisionNighttimeRange").int(),
        collision: rules::RANGED_CREEP_COLLISION,
        bound: rules::RANGED_CREEP_BOUND,
        bounty_gold: GoldRange::new(
            row.first("BountyGoldMin").int(),
            row.first("BountyGoldMax").int(),
        ),
        bounty_xp: row.first("BountyXP").int(),
        ..BARE_UNIT
    }
};

/// Hero Demo's target dummy (7.42a, build 6997 hero NPC data and inherited base fields).
pub const TARGET_DUMMY: UnitDef = UnitDef {
    kind: UnitKind::TargetDummy,
    attributes: Attributes {
        strength: Fixed::from_int(31),
        agility: Fixed::ZERO,
        intelligence: Fixed::ZERO,
    },
    primary: Some(Attribute::Agility),
    max_hp: 5000,
    max_mana: 5000,
    hp_regen: crate::per_tick_of(crate::Dec::of("0.25")),
    mana_regen: crate::per_tick_of(crate::Dec::of("100")),
    damage: 0,
    damage_spread: 0,
    acquisition: 0,
    attack_range: 700,
    attack_time: 1700,
    attack_point: 500,
    projectile_speed: Some(900),
    armor: 0,
    magic_resist_pct: 25,
    move_speed: 270,
    day_vision: 1,
    night_vision: 1,
    per_level: NO_GROWTH,
    ..HERO
};
