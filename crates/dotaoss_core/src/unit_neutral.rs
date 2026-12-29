//! Every kind of neutral creep: one entry each, its numbers and what it
//! can do.
//!
//! The numbers are the game's own, read from `scripts/npc/npc_units.txt` by `tools/import_items`
//! into [`neutral_data`](crate::neutral_data) (health and its regeneration, mana and its
//! regeneration, damage range, attack range, acquisition range, base attack time, base attack
//! speed, attack point, missile speed, armor, magic resistance, move speed, turn rate, day and
//! night vision, whether it is ancient, bounty) with the abilities each carries; what that file
//! does not hold is kept, with its source, in the importer's `neutral_overrides.rs`. The hull is
//! the game's: a unit that names none has the hero's, as the template they inherit does. What an
//! ability does is [`NeutralAbility`]'s; the camp a kind belongs to and what a camp draws are
//! [`ROSTERS`](crate::ROSTERS)'.
//!
//! The npc files carry no backswing, so `attack_backswing` is Liquipedia's *Attack Animation*
//! table (see the importer's overrides). `Level` is populated onto [`UnitDef::base_level`].
//!
//! To add a kind, append its wire ID to the protocol registry and run the importer. The build
//! generates [`NeutralKind`] and the [`NEUTRALS`] slots from these two inputs.

use dotaoss_proto::{NeutralId, UnitKind};

use crate::neutral_data as script;
use crate::unit::{BARE_UNIT, NO_GROWTH};
use crate::{GoldRange, Growth, NeutralAbility, UnitDef, rules, turn_rate_brads};
pub use dotaoss_data::{NeutralUnitData, UnitAttack, UnitHull, UnitMovement};

use NeutralAbility as A;
use NeutralKind as K;

/// A neutral kind in wire ID order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NeutralKind {
    ///npc_dota_neutral_kobold
    Kobold,
    ///npc_dota_neutral_kobold_tunneler
    KoboldTunneler,
    ///npc_dota_neutral_kobold_taskmaster
    KoboldTaskmaster,
    ///npc_dota_neutral_forest_troll_berserker
    ForestTrollBerserker,
    ///npc_dota_neutral_forest_troll_high_priest
    ForestTrollHighPriest,
    ///npc_dota_neutral_gnoll_assassin
    GnollAssassin,
    ///npc_dota_neutral_fel_beast
    FelBeast,
    ///npc_dota_neutral_ghost
    Ghost,
    ///npc_dota_neutral_harpy_scout
    HarpyScout,
    ///npc_dota_neutral_harpy_storm
    HarpyStorm,
    ///npc_dota_neutral_centaur_outrunner
    CentaurOutrunner,
    ///npc_dota_neutral_centaur_khan
    CentaurKhan,
    ///npc_dota_neutral_giant_wolf
    GiantWolf,
    ///npc_dota_neutral_alpha_wolf
    AlphaWolf,
    ///npc_dota_neutral_satyr_trickster
    SatyrTrickster,
    ///npc_dota_neutral_satyr_soulstealer
    SatyrSoulstealer,
    ///npc_dota_neutral_satyr_hellcaller
    SatyrHellcaller,
    ///npc_dota_neutral_ogre_mauler
    OgreMauler,
    ///npc_dota_neutral_ogre_magi
    OgreMagi,
    ///npc_dota_neutral_mud_golem
    MudGolem,
    ///npc_dota_neutral_mud_golem_split
    MudGolemSplit,
    ///npc_dota_neutral_polar_furbolg_champion
    PolarFurbolgChampion,
    ///npc_dota_neutral_polar_furbolg_ursa_warrior
    PolarFurbolgUrsaWarrior,
    ///npc_dota_neutral_wildkin
    Wildkin,
    ///npc_dota_neutral_enraged_wildkin
    EnragedWildkin,
    ///npc_dota_neutral_dark_troll
    DarkTroll,
    ///npc_dota_neutral_dark_troll_warlord
    DarkTrollWarlord,
    ///npc_dota_neutral_warpine_raider
    WarpineRaider,
    ///npc_dota_neutral_black_drake
    BlackDrake,
    ///npc_dota_neutral_black_dragon
    BlackDragon,
    ///npc_dota_neutral_rock_golem
    RockGolem,
    ///npc_dota_neutral_granite_golem
    GraniteGolem,
    ///npc_dota_neutral_small_thunder_lizard
    SmallThunderLizard,
    ///npc_dota_neutral_big_thunder_lizard
    BigThunderLizard,
    ///npc_dota_neutral_frostbitten_golem
    FrostbittenGolem,
    ///npc_dota_neutral_ice_shaman
    IceShaman,
    ///npc_dota_neutral_prowler_acolyte
    ProwlerAcolyte,
    ///npc_dota_neutral_prowler_shaman
    ProwlerShaman,
    ///npc_dota_neutral_tadpole
    Tadpole,
    ///npc_dota_neutral_froglet
    Froglet,
    ///npc_dota_neutral_grown_frog
    GrownFrog,
    ///npc_dota_neutral_ancient_frog
    AncientFrog,
    ///npc_dota_neutral_froglet_mage
    FrogletMage,
    ///npc_dota_neutral_grown_frog_mage
    GrownFrogMage,
    ///npc_dota_neutral_ancient_frog_mage
    AncientFrogMage,
    ///npc_dota_dark_troll_warlord_skeleton_warrior
    SkeletonWarrior,
    ///npc_dota_enraged_wildkin_tornado
    WildkinTornado,
    ///npc_dota_roshan
    Roshan,
    ///npc_dota_neutral_radigull
    Radigull,
    ///npc_dota_neutral_odobenus_footman
    OdobenusFootman,
    ///npc_dota_neutral_odobenus_frostmage
    OdobenusFrostmage,
    ///npc_dota_neutral_eimermole
    Eimermole,
    ///npc_dota_neutral_eimermole_foreman
    EimermoleForeman,
    ///npc_dota_neutral_ogre_seal
    OgreSeal,
    ///npc_dota_neutral_ogre_seal_pup
    OgreSealPup,
    ///npc_dota_neutral_kobold_tunneler_gold
    KoboldTunnelerGold,
    ///npc_dota_neutral_gnoll_assassin_gold
    GnollAssassinGold,
    ///npc_dota_neutral_alpha_wolf_gold
    AlphaWolfGold,
    ///npc_dota_neutral_mud_golem_gold
    MudGolemGold,
    ///npc_dota_neutral_enraged_wildkin_gold
    EnragedWildkinGold,
    ///npc_dota_neutral_polar_furbolg_champion_gold
    PolarFurbolgChampionGold,
}

impl NeutralKind {
    /// The kind of a wire id, if there is one.
    pub fn of(id: NeutralId) -> Option<NeutralKind> {
        NEUTRALS.get(usize::from(id.0)).map(|neutral| neutral.kind)
    }

    /// Its id on the wire.
    pub const fn id(self) -> NeutralId {
        NeutralId(self as u16)
    }

    /// Its entry.
    pub const fn neutral(self) -> &'static NeutralDef {
        &NEUTRALS[self as usize]
    }

    /// The plain form this kind spawns with.
    pub const fn def(self) -> &'static UnitDef {
        &self.neutral().def
    }
}

/// One kind of neutral creep: what it is called, its numbers, and its
/// abilities in slot order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NeutralDef {
    /// The kind the entry is for: its place in [`NEUTRALS`].
    pub kind: NeutralKind,
    /// Dota's internal name of the unit, its line of the id registry: what
    /// its model, its art and every data file know it by.
    pub unit: &'static str,
    /// The unit's Dota level, used by ability target limits.
    pub creep_level: u8,
    /// What it can do, in slot order.
    pub abilities: &'static [NeutralAbility],
    /// Its permanent self growth: the source ability and the clock that raises
    /// stats and bounty. Absent for a neutral that does not grow.
    pub growth: Option<crate::NeutralGrowth>,
    /// Whether camps may put it out: false for a kind the registry retired.
    pub offered: bool,
    /// The plain form it spawns with.
    pub def: UnitDef,
    /// Its wake and leash policy.
    pub home: &'static HomeDef,
}

/// How a neutral holds the ground it stands guard on, as Liquipedia's
/// *Neutral Creeps* ("Behavior") gives it: what draws it, how far it is led
/// before it gives up and walks back, and whether it sleeps at night.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HomeDef {
    /// Whether this autonomous neutral may acquire couriers.
    pub attacks_couriers: bool,
    /// Prefer designated wards in attack reach over chasing other targets.
    pub wards_first: bool,
    /// A hostile unit this close wakes it.
    pub aggro_range: i32,
    /// A blow struck from within this range wakes it.
    pub damage_aggro_range: i32,
    /// How far around it a blow on it wakes the others of a camp.
    pub aggro_spread: i32,
    /// How far from its spot it may stand before its aggro window starts
    /// running down: the guard distance (also the radius within which a
    /// stationary unheld returning creep settles when its exact spot is blocked).
    pub guard: i32,
    /// Ticks it may spend beyond its guard distance before it walks home.
    pub window: u32,
    /// The window of one struck back from its walk home.
    pub short_window: u32,
    /// Ticks after a leash break in which nothing wakes it.
    pub reaggro_block: u32,
    /// Distance within which a fleeing creep turns back toward home.
    pub back: i32,
    /// Whether it sleeps by night: nothing coming near wakes it then
    /// (Liquipedia, *Time of Day*: a neutral's aggro range is 0 by night).
    pub sleeps: bool,
}

/// How the jungle's creeps hold their camps.
pub const JUNGLE_HOME: HomeDef = HomeDef {
    attacks_couriers: false,
    wards_first: false,
    aggro_range: rules::NEUTRAL_AGGRO_RANGE,
    damage_aggro_range: rules::NEUTRAL_DAMAGE_AGGRO_RANGE,
    aggro_spread: rules::NEUTRAL_AGGRO_SPREAD,
    guard: rules::NEUTRAL_GUARD_DISTANCE,
    window: rules::NEUTRAL_AGGRO_WINDOW,
    short_window: rules::NEUTRAL_SHORT_WINDOW,
    reaggro_block: rules::NEUTRAL_REAGGRO_BLOCK,
    back: rules::NEUTRAL_RETURN,
    sleeps: true,
};

/// The most abilities a neutral carries.
pub const MAX_NEUTRAL_ABILITIES: usize = 7;

const _: () = {
    let mut at = 0;
    while at < NEUTRALS.len() {
        let neutral = &NEUTRALS[at];
        assert!(neutral.abilities.len() <= MAX_NEUTRAL_ABILITIES);
        let mut slot = 0;
        let mut hidden = false;
        while slot < neutral.abilities.len() {
            let def = &neutral.abilities[slot].entry().def;
            assert!(
                !hidden || def.hidden,
                "visible neutral ability after hidden slot"
            );
            hidden |= def.hidden;
            slot += 1;
        }
        assert!(crate::kind_def(neutral.def.kind).neutral);
        at += 1;
    }
};

// The kinds are the script rows, in the registry's order (Roshan, whose rows are his own, aside),
// and each carries the abilities its script lists in slot order: a patch that changes a unit's
// slots fails the build, naming nothing to guess at.
const _: () = {
    use crate::item_data::str_eq;
    assert!(
        script::UNIT_ROWS.len() + 1 == NEUTRALS.len(),
        "the script rows and the kinds differ in number"
    );
    let mut at = 0;
    let mut row = 0;
    while at < NEUTRALS.len() {
        let neutral = &NEUTRALS[at];
        at += 1;
        if neutral.kind as u8 == NeutralKind::Roshan as u8 {
            continue;
        }
        let data = script::UNIT_ROWS[row];
        row += 1;
        assert!(
            str_eq(neutral.unit, data.key),
            "the neutral kinds are not the script rows in the registry's order"
        );
        let mut slot = 0;
        while slot < data.abilities.len() {
            assert!(
                slot < neutral.abilities.len(),
                "a slot of a neutral's script is no ability of its kind"
            );
            assert!(
                str_eq(
                    neutral.abilities[slot].entry().def.key,
                    data.abilities[slot]
                ),
                "a neutral kind's abilities are not its script's slots in order"
            );
            slot += 1;
        }
        assert!(
            data.abilities.len() == neutral.abilities.len(),
            "a neutral kind carries an ability its script does not list"
        );
    }
};

/// What one upgrade interval adds to any neutral: Dota's `neutral_upgrade`.
const NEUTRAL_GROWTH: Growth = Growth {
    hp: rules::NEUTRAL_UPGRADE_HP,
    damage: rules::NEUTRAL_UPGRADE_DAMAGE,
    armor_halves: rules::NEUTRAL_UPGRADE_ARMOR_HALVES,
    attack_speed: rules::NEUTRAL_UPGRADE_ATTACK_SPEED,
    gold_halves: 2 * rules::NEUTRAL_UPGRADE_GOLD,
    gold_alternates: true,
    xp: rules::NEUTRAL_UPGRADE_XP,
    ..NO_GROWTH
};

/// What every neutral shares, so an entry names only its own numbers.
const NEUTRAL_BASE: UnitDef = BARE_UNIT
    .with_kind(UnitKind::CreepNeutral)
    .with_per_upgrade(NEUTRAL_GROWTH);

/// The definition a unit's script gives: a unit that does not attack has no attack numbers.
const fn unit_def(data: &NeutralUnitData) -> UnitDef {
    let attacks = !matches!(data.attack, UnitAttack::None);
    let flies = matches!(data.movement, UnitMovement::Fly);
    let (collision, bound) = if flies {
        // A flier has no body on the ground.
        (0, 0)
    } else {
        match data.hull {
            None | Some(UnitHull::Hero) => (rules::NEUTRAL_COLLISION, rules::NEUTRAL_BOUND),
            Some(UnitHull::Small) => (rules::RANGED_CREEP_COLLISION, rules::RANGED_CREEP_BOUND),
            Some(UnitHull::Regular) => panic!("no collision size is known for a regular hull"),
        }
    };
    let (damage, damage_spread) = if attacks {
        (data.damage.0, data.damage.1 - data.damage.0)
    } else {
        (0, 0)
    };
    UnitDef {
        template: crate::Template::Unit(data.key),
        base_level: data.creep_level,
        max_hp: data.health,
        hp_regen: data.health_regen.per_tick().fixed(),
        max_mana: data.mana,
        mana_regen: data.mana_regen.per_tick().fixed(),
        damage,
        damage_spread,
        attack_range: if attacks { data.attack_range } else { 0 },
        acquisition: if attacks { data.acquisition } else { 0 },
        attack_time: if attacks {
            data.attack_rate.0 as u32
        } else {
            0
        },
        attack_speed: data.base_attack_speed,
        attack_point: if attacks {
            data.attack_point.0 as u32
        } else {
            0
        },
        attack_backswing: if attacks {
            data.attack_backswing.0 as u32
        } else {
            0
        },
        projectile_speed: if matches!(data.attack, UnitAttack::Ranged) {
            data.projectile_speed
        } else {
            None
        },
        armor: data.armor,
        magic_resist_pct: data.magic_resist,
        move_speed: data.move_speed,
        turn_rate: turn_rate_brads(data.turn_rate),
        day_vision: data.day_vision,
        night_vision: data.night_vision,
        flies,
        collision,
        bound,
        ancient: data.ancient,
        bounty_gold: GoldRange::new(data.bounty_gold.0, data.bounty_gold.1),
        bounty_xp: data.bounty_xp,
        ..NEUTRAL_BASE
    }
}

/// An entry, its kind given by its place and its numbers by its script.
const fn neutral(
    kind: NeutralKind,
    data: &'static NeutralUnitData,
    abilities: &'static [NeutralAbility],
) -> NeutralDef {
    let unit = data.key;
    let def = unit_def(data);
    NeutralDef {
        kind,

        unit,
        creep_level: data.creep_level,
        abilities,
        growth: Some(crate::NeutralGrowth {
            ability: NeutralAbility::NeutralUpgrade,
            clock: crate::GrowthClock {
                first_after_horn: rules::NEUTRAL_UPGRADE_PERIOD_TICKS,
                period: rules::NEUTRAL_UPGRADE_PERIOD_TICKS,
                cap: rules::NEUTRAL_UPGRADE_CAP as u32,
            },
        }),
        home: &JUNGLE_HOME,
        offered: data.offered,
        def,
    }
}

const ROSHAN_DEF: NeutralDef = NeutralDef {
    kind: K::Roshan,
    unit: "npc_dota_roshan",
    creep_level: 30,
    abilities: &[
        A::RevengeRoar,
        A::RoshanSlam,
        A::Bash,
        A::SpellBlock,
        A::GrabAndThrow,
        A::StrengthOfTheImmortal,
        A::Devotion,
    ],
    growth: Some(crate::NeutralGrowth {
        ability: NeutralAbility::StrengthOfTheImmortal,
        clock: crate::GrowthClock::per_minute(dotaoss_proto::TickRate::DOTA),
    }),
    home: &crate::ROSHAN_HOME,
    offered: true,
    def: crate::ROSHAN,
};

/// Every neutral kind and its imported ability slots, in registry order.
const NEUTRAL_SPECS: &[(NeutralKind, &[NeutralAbility])] = &[
    (K::Kobold, &[A::ProspectingAura, A::NeutralUpgrade]),
    (K::KoboldTunneler, &[A::StealWeaponCast, A::NeutralUpgrade]),
    (K::KoboldTaskmaster, &[A::SpeedAura, A::NeutralUpgrade]),
    (K::ForestTrollBerserker, &[A::Piercing, A::NeutralUpgrade]),
    (
        K::ForestTrollHighPriest,
        &[
            A::Heal,
            A::HealAmplificationAura,
            A::Piercing,
            A::NeutralUpgrade,
        ],
    ),
    (
        K::GnollAssassin,
        &[A::EnvenomedWeapon, A::Piercing, A::NeutralUpgrade],
    ),
    (K::FelBeast, &[A::Vex, A::NeutralUpgrade]),
    (K::Ghost, &[A::FrostAttack, A::Piercing, A::NeutralUpgrade]),
    (K::HarpyScout, &[A::TakeOff, A::Piercing, A::NeutralUpgrade]),
    (
        K::HarpyStorm,
        &[A::ChainLightning, A::Piercing, A::NeutralUpgrade],
    ),
    (K::CentaurOutrunner, &[A::CloakAura, A::NeutralUpgrade]),
    (K::CentaurKhan, &[A::WarStomp, A::NeutralUpgrade]),
    (K::GiantWolf, &[A::Intimidate, A::NeutralUpgrade]),
    (
        K::AlphaWolf,
        &[A::CriticalStrike, A::PackleadersAura, A::NeutralUpgrade],
    ),
    (K::SatyrTrickster, &[A::Purge, A::NeutralUpgrade]),
    (
        K::SatyrSoulstealer,
        &[A::ManaBurn, A::ManaAura, A::NeutralUpgrade],
    ),
    (
        K::SatyrHellcaller,
        &[A::Shockwave, A::UnholyAura, A::NeutralUpgrade],
    ),
    (K::OgreMauler, &[A::OgreSmash, A::NeutralUpgrade]),
    (K::OgreMagi, &[A::IceArmor, A::NeutralUpgrade]),
    (
        K::MudGolem,
        &[A::HurlBigBoulder, A::ShardSplit, A::NeutralUpgrade],
    ),
    (K::MudGolemSplit, &[A::HurlBoulder, A::NeutralUpgrade]),
    (
        K::PolarFurbolgChampion,
        &[A::SwiftnessAura, A::DeathThroeRush, A::NeutralUpgrade],
    ),
    (
        K::PolarFurbolgUrsaWarrior,
        &[A::ThunderClap, A::DeathThroePower, A::NeutralUpgrade],
    ),
    (K::Wildkin, &[A::Tornado, A::NeutralUpgrade]),
    (
        K::EnragedWildkin,
        &[A::Hurricane, A::ToughnessAura, A::NeutralUpgrade],
    ),
    (K::DarkTroll, &[A::Ensnare, A::Piercing, A::NeutralUpgrade]),
    (K::DarkTrollWarlord, &[A::RaiseDead, A::NeutralUpgrade]),
    (K::WarpineRaider, &[A::SnowballShot, A::NeutralUpgrade]),
    (
        K::BlackDrake,
        &[A::MagicAmplificationAura, A::NeutralUpgrade],
    ),
    (
        K::BlackDragon,
        &[
            A::SearingSwoop,
            A::SplashAttack,
            A::DragonhideAura,
            A::NeutralUpgrade,
        ],
    ),
    (K::RockGolem, &[A::WeakeningAura, A::NeutralUpgrade]),
    (K::GraniteGolem, &[A::GraniteAura, A::NeutralUpgrade]),
    (K::SmallThunderLizard, &[A::WarDrumsAura, A::NeutralUpgrade]),
    (
        K::BigThunderLizard,
        &[A::Slam, A::Frenzy, A::NeutralUpgrade],
    ),
    (K::FrostbittenGolem, &[A::TimeWarpAura, A::NeutralUpgrade]),
    (K::IceShaman, &[A::IcefireBomb, A::NeutralUpgrade]),
    (K::ProwlerAcolyte, &[A::ProwlerAura, A::NeutralUpgrade]),
    (
        K::ProwlerShaman,
        &[A::Desecrate, A::Petrify, A::NeutralUpgrade],
    ),
    (K::Tadpole, &[A::RiverbornAura, A::NeutralUpgrade]),
    (
        K::Froglet,
        &[A::ArmOfTheDeep, A::RiverbornAura, A::NeutralUpgrade],
    ),
    (
        K::GrownFrog,
        &[A::TendrilsOfTheDeep, A::RiverbornAura, A::NeutralUpgrade],
    ),
    (
        K::AncientFrog,
        &[
            A::CongregationsOfTheDeep,
            A::RiverbornAura,
            A::NeutralUpgrade,
        ],
    ),
    (
        K::FrogletMage,
        &[A::WaterBubbleSmall, A::RiverbornAura, A::NeutralUpgrade],
    ),
    (
        K::GrownFrogMage,
        &[A::WaterBubbleMedium, A::RiverbornAura, A::NeutralUpgrade],
    ),
    (
        K::AncientFrogMage,
        &[A::WaterBubbleLarge, A::RiverbornAura, A::NeutralUpgrade],
    ),
    (K::SkeletonWarrior, &[A::Rally, A::NeutralUpgrade]),
    (K::WildkinTornado, &[A::Tempest]),
    (K::Roshan, ROSHAN_DEF.abilities),
    (K::Radigull, &[A::Eggstremism, A::NeutralUpgrade]),
    (K::OdobenusFootman, &[A::OdobenusBlight, A::NeutralUpgrade]),
    (K::OdobenusFrostmage, &[A::SnowballShot, A::NeutralUpgrade]),
    (K::Eimermole, &[A::MinersAura, A::NeutralUpgrade]),
    (K::EimermoleForeman, &[A::MinersSlam, A::NeutralUpgrade]),
    (K::OgreSeal, &[A::SealFlop, A::NeutralUpgrade]),
    (K::OgreSealPup, &[A::SealDisapprovalAura, A::NeutralUpgrade]),
    (
        K::KoboldTunnelerGold,
        &[A::StealWeaponCast, A::NeutralUpgrade, A::GoldUpgrade],
    ),
    (
        K::GnollAssassinGold,
        &[
            A::EnvenomedWeapon,
            A::Piercing,
            A::NeutralUpgrade,
            A::GoldUpgrade,
        ],
    ),
    (
        K::AlphaWolfGold,
        &[
            A::CriticalStrike,
            A::PackleadersAura,
            A::NeutralUpgrade,
            A::GoldUpgrade,
        ],
    ),
    (
        K::MudGolemGold,
        &[
            A::HurlBigBoulder,
            A::ShardSplit,
            A::NeutralUpgrade,
            A::GoldUpgrade,
        ],
    ),
    (
        K::EnragedWildkinGold,
        &[
            A::Hurricane,
            A::ToughnessAura,
            A::NeutralUpgrade,
            A::GoldUpgrade,
        ],
    ),
    (
        K::PolarFurbolgChampionGold,
        &[
            A::SwiftnessAura,
            A::DeathThroeRush,
            A::NeutralUpgrade,
            A::GoldUpgrade,
        ],
    ),
];

/// How many neutral ids the protocol has ever handed out.
pub const NEUTRAL_COUNT: usize = NEUTRAL_SPECS.len();

/// Every kind, indexed by [`NeutralKind`]: its [`NeutralId`].
pub static NEUTRALS: [NeutralDef; NEUTRAL_COUNT] = {
    let mut table = [ROSHAN_DEF; NEUTRAL_COUNT];
    let mut at = 0;
    let mut row = 0;
    while at < NEUTRAL_COUNT {
        let (kind, abilities) = NEUTRAL_SPECS[at];
        assert!(kind as usize == at, "neutral specs must stay in wire order");
        table[at] = if kind as u8 == K::Roshan as u8 {
            ROSHAN_DEF
        } else {
            let mut def = neutral(kind, script::UNIT_ROWS[row], abilities);
            if kind as u8 == K::WildkinTornado as u8 {
                def.growth = None;
            }
            row += 1;
            def
        };
        at += 1;
    }
    table
};
