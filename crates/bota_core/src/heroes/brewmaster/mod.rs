//! Brewmaster (`npc_dota_hero_brewmaster`), Dota 7.42a.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, Dec as D, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data,
    per_tick_of, unit_from_hero_data,
};

pub const BREWMASTER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_BREWMASTER, 650);

pub const THUNDER_CLAP: AbilityDef =
    ability_from_data(AbilityId::THUNDER_CLAP, &data::BREWMASTER_THUNDER_CLAP);

pub const CINDER_BREW: AbilityDef =
    ability_from_data(AbilityId::CINDER_BREW, &data::BREWMASTER_CINDER_BREW);

pub const DRUNKEN_BRAWLER: AbilityDef = ability_from_data(
    AbilityId::DRUNKEN_BRAWLER,
    &data::BREWMASTER_DRUNKEN_BRAWLER,
);

pub const LIQUID_COURAGE: AbilityDef =
    ability_from_data(AbilityId::LIQUID_COURAGE, &data::BREWMASTER_LIQUID_COURAGE)
        .with_granted_at(1);

pub const PRIMAL_SPLIT: AbilityDef =
    ability_from_data(AbilityId::PRIMAL_SPLIT, &data::BREWMASTER_PRIMAL_SPLIT);

pub const HURL_BOULDER: AbilityDef = ability_from_data(
    AbilityId::HURL_BOULDER,
    &data::BREWMASTER_EARTH_HURL_BOULDER,
)
.with_block(BlockTiming::Impact);

pub const DEMOLISH: AbilityDef =
    ability_from_data(AbilityId::DEMOLISH, &data::BREWMASTER_EARTH_PULVERIZE);

pub const EARTH_ELEMENT: AbilityDef = ability_from_data(
    AbilityId::EARTH_ELEMENT,
    &data::BREWMASTER_EARTH_SPELL_IMMUNITY,
);

pub const DISPEL_MAGIC: AbilityDef = ability_from_data(
    AbilityId::DISPEL_MAGIC,
    &data::BREWMASTER_STORM_DISPEL_MAGIC,
);

pub const STORM_CYCLONE: AbilityDef =
    ability_from_data(AbilityId::STORM_CYCLONE, &data::BREWMASTER_STORM_CYCLONE)
        .with_block(BlockTiming::Cast);

pub const WIND_WALK: AbilityDef =
    ability_from_data(AbilityId::WIND_WALK, &data::BREWMASTER_STORM_WIND_WALK);

/// Dota aims it as a vector; bota drags the target toward the Fire Brewling.
pub const CINDER_DASH: AbilityDef =
    ability_from_data(AbilityId::CINDER_DASH, &data::BREWMASTER_FIRE_PULL)
        .with_aim(bota_proto::Aim::Unit);

pub const PERMANENT_IMMOLATION: AbilityDef = ability_from_data(
    AbilityId::PERMANENT_IMMOLATION,
    &data::BREWMASTER_FIRE_PERMANENT_IMMOLATION,
);

pub const PERMANENT_PHASE: AbilityDef =
    ability_from_data(AbilityId::PERMANENT_PHASE, &data::BREWMASTER_FIRE_PHASE);

/// Each Brewling's slot five: hidden and refused until a Scepter enables it.
pub const PRIMAL_SPLIT_CANCEL: AbilityDef = ability_from_data(
    AbilityId::PRIMAL_SPLIT_CANCEL,
    &data::BREWMASTER_PRIMAL_SPLIT_CANCEL,
);

/// One Brewling at one level, as `npc_units.txt` writes it for build 6997.
struct Brewling {
    hp: i32,
    regen: &'static str,
    mana: i32,
    mana_regen: &'static str,
    damage: (i32, i32),
    attack_time: u32,
    attack_point: u32,
    range: i32,
    projectile: Option<i32>,
    armor: i32,
    magic_resist_pct: i32,
    move_speed: i32,
    base_level: u8,
}

/// The `Level` `npc_units.txt` gives the Brewlings of each Primal Split rank: 7 at the first,
/// 8 at the others (`npc_dota_brewmaster_earth_2` to `_4`, and so for Storm and Fire).
pub const BREWLING_LEVELS: [u8; 4] = [7, 8, 8, 8];

const fn brewling_unit(b: Brewling) -> UnitDef {
    UnitDef {
        kind: UnitKind::CreepNeutral,
        creep_hero: true,
        max_hp: b.hp,
        hp_regen: per_tick_of(D::of(b.regen)),
        max_mana: b.mana,
        mana_regen: per_tick_of(D::of(b.mana_regen)),
        damage: b.damage.0,
        damage_spread: b.damage.1 - b.damage.0,
        attack_range: b.range,
        acquisition: 600,
        attack_time: b.attack_time,
        attack_speed: 100,
        attack_point: b.attack_point,
        attack_backswing: 500,
        projectile_speed: b.projectile,
        armor: b.armor,
        magic_resist_pct: b.magic_resist_pct,
        move_speed: b.move_speed,
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: 1800,
        night_vision: 800,
        collision: crate::rules::MELEE_CREEP_COLLISION,
        bound: crate::rules::MELEE_CREEP_BOUND,
        ancient: true,
        base_level: b.base_level,
        bounty_gold: GoldRange::ZERO,
        bounty_xp: 0,
        ..crate::unit::BARE_UNIT
    }
}

const fn earth(level: usize) -> UnitDef {
    let hp = [1400, 2200, 3000, 3800];
    let regen = ["2", "4", "6", "8"];
    let damage = [(30, 40), (65, 75), (100, 110), (135, 145)];
    let armor = [3, 5, 7, 9];
    let speed = [330, 355, 380, 380];
    brewling_unit(Brewling {
        hp: hp[level],
        regen: regen[level],
        mana: 400,
        mana_regen: "2",
        damage: damage[level],
        attack_time: 1250,
        attack_point: 300,
        range: 150,
        projectile: None,
        armor: armor[level],
        magic_resist_pct: 0,
        move_speed: speed[level],
        base_level: BREWLING_LEVELS[level],
    })
}

const fn storm(level: usize) -> UnitDef {
    let hp = [1000, 1500, 2000, 2500];
    let regen = ["2", "4", "6", "8"];
    let damage = [(25, 35), (45, 55), (65, 75), (85, 95)];
    brewling_unit(Brewling {
        hp: hp[level],
        regen: regen[level],
        mana: 900,
        mana_regen: "1.5",
        damage: damage[level],
        attack_time: 1500,
        attack_point: 400,
        range: 600,
        projectile: Some(1200),
        armor: 2,
        magic_resist_pct: 25,
        move_speed: 350,
        base_level: BREWLING_LEVELS[level],
    })
}

const fn fire(level: usize) -> UnitDef {
    let hp = [1300, 1450, 1600, 1750];
    let regen = ["2", "4", "6", "8"];
    let damage = [(65, 75), (110, 120), (155, 165), (200, 210)];
    let armor = [0, 8, 16, 24];
    brewling_unit(Brewling {
        hp: hp[level],
        regen: regen[level],
        mana: 750,
        mana_regen: "1.5",
        damage: damage[level],
        attack_time: 1350,
        attack_point: 300,
        range: 150,
        projectile: None,
        armor: armor[level],
        magic_resist_pct: 0,
        move_speed: 550,
        base_level: BREWLING_LEVELS[level],
    })
}

/// The Earth, Storm and Fire Brewlings in their return priority, each at Primal Split's
/// levels one to three and the Scepter's fourth.
pub const BREWLING_UNITS: [[UnitDef; 4]; 3] = [
    [earth(0), earth(1), earth(2), earth(3)],
    [storm(0), storm(1), storm(2), storm(3)],
    [fire(0), fire(1), fire(2), fire(3)],
];

/// Each Brewling's three spells, in its HUD slots zero to two.
pub const BREWLING_KITS: [[AbilityId; 3]; 3] = [
    [
        AbilityId::HURL_BOULDER,
        AbilityId::DEMOLISH,
        AbilityId::EARTH_ELEMENT,
    ],
    [
        AbilityId::DISPEL_MAGIC,
        AbilityId::STORM_CYCLONE,
        AbilityId::WIND_WALK,
    ],
    [
        AbilityId::CINDER_DASH,
        AbilityId::PERMANENT_IMMOLATION,
        AbilityId::PERMANENT_PHASE,
    ],
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BREWMASTER,
    key: data::NPC_DOTA_HERO_BREWMASTER.key,
    unit: &BREWMASTER,
    abilities: &[
        AbilityId::THUNDER_CLAP,
        AbilityId::CINDER_BREW,
        AbilityId::DRUNKEN_BRAWLER,
        AbilityId::LIQUID_COURAGE,
        AbilityId::PRIMAL_SPLIT,
    ],
    innate: Some(AbilityId::LIQUID_COURAGE),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::THUNDER_CLAP.0, "modifier_brewmaster_thunder_clap"),
    dispellable_debuff(EffectId::CINDER_BREW.0, "modifier_brewmaster_cinder_brew"),
    dispellable_debuff(
        EffectId::CINDER_BREW_IGNITE.0,
        "modifier_brewmaster_cinder_brew_ignite",
    ),
    buff(
        EffectId::DRUNKEN_BRAWLER.0,
        "modifier_brewmaster_drunken_brawler",
    ),
    buff(
        EffectId::BREWED_UP.0,
        "modifier_brewmaster_drunken_brawler_brewed_up",
    ),
    buff(
        EffectId::LIQUID_COURAGE.0,
        "modifier_brewmaster_liquid_courage",
    ),
    buff(
        EffectId::EARTH_ELEMENT.0,
        "modifier_brewmaster_earth_spell_immunity",
    ),
    dispellable_debuff(
        EffectId::STORM_CYCLONE.0,
        "modifier_brewmaster_storm_cyclone",
    ),
    buff(EffectId::WIND_WALK.0, "modifier_brewmaster_storm_wind_walk"),
    buff(
        EffectId::PERMANENT_PHASE.0,
        "modifier_brewmaster_fire_phase",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        THUNDER_CLAP,
        CINDER_BREW,
        DRUNKEN_BRAWLER,
        LIQUID_COURAGE,
        PRIMAL_SPLIT,
        HURL_BOULDER,
        DEMOLISH,
        EARTH_ELEMENT,
        DISPEL_MAGIC,
        STORM_CYCLONE,
        WIND_WALK,
        CINDER_DASH,
        PERMANENT_IMMOLATION,
        PERMANENT_PHASE,
        PRIMAL_SPLIT_CANCEL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BREWMASTER,
    ability_data: data::ABILITY_ROWS,
};
