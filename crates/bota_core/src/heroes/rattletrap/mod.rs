//! Clockwerk (`npc_dota_hero_rattletrap`) at Dota 7.42a's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff, fleeting, gathered};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, HitCount, UnitDef};

pub const RATTLETRAP: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_RATTLETRAP, 560);

/// Immobile Power Cog summoned in a ring around Clockwerk.
pub static POWER_COG_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    max_hp: 8,
    max_mana: 0,
    day_vision: 800,
    night_vision: 400,
    collision: 40,
    bound: 40,
    bounty_gold: GoldRange::new(16, 20),
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

pub const BATTERY_ASSAULT: AbilityDef = ability_from_data(
    AbilityId::BATTERY_ASSAULT,
    &data::RATTLETRAP_BATTERY_ASSAULT,
);
pub const POWER_COGS: AbilityDef =
    ability_from_data(AbilityId::POWER_COGS, &data::RATTLETRAP_POWER_COGS);
pub const ROCKET_FLARE: AbilityDef =
    ability_from_data(AbilityId::ROCKET_FLARE, &data::RATTLETRAP_ROCKET_FLARE);
pub const OVERCLOCKING: AbilityDef =
    ability_from_data(AbilityId::OVERCLOCKING, &data::RATTLETRAP_OVERCLOCKING)
        .with_scepter(true)
        .with_hidden(false);
pub const JETPACK: AbilityDef = ability_from_data(AbilityId::JETPACK, &data::RATTLETRAP_JETPACK)
    .with_shard(true)
    .with_hidden(false);
pub const HOOKSHOT: AbilityDef = ability_from_data(AbilityId::HOOKSHOT, &data::RATTLETRAP_HOOKSHOT)
    .with_cast_range(CastRange::Levels(data::RATTLETRAP_HOOKSHOT.cast_range));
pub const ARMOR_POWER: AbilityDef =
    ability_from_data(AbilityId::ARMOR_POWER, &data::RATTLETRAP_ARMOR_POWER);
pub const JETPACK_TOGGLE: AbilityDef =
    ability_from_data(AbilityId::JETPACK_TOGGLE, &data::RATTLETRAP_JETPACK_TOGGLE)
        .with_hidden(false);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::RATTLETRAP,
    key: "npc_dota_hero_rattletrap",
    unit: &RATTLETRAP,
    abilities: &[
        AbilityId::BATTERY_ASSAULT,
        AbilityId::POWER_COGS,
        AbilityId::ROCKET_FLARE,
        AbilityId::OVERCLOCKING,
        AbilityId::JETPACK,
        AbilityId::HOOKSHOT,
        AbilityId::ARMOR_POWER,
        AbilityId::JETPACK_TOGGLE,
    ],
    innate: Some(AbilityId::ARMOR_POWER),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    buff(
        EffectId::BATTERY_ASSAULT.0,
        "modifier_rattletrap_battery_assault",
    ),
    buff(EffectId::POWER_COG.0, "modifier_rattletrap_cog"),
    EffectDef {
        strong_dispellable: true,
        ..debuff(EffectId::POWER_COG_PUSH.0, "modifier_rattletrap_cog_push")
    },
    dispellable_debuff(
        EffectId::ROCKET_FLARE_SLOW.0,
        "modifier_rattletrap_rocket_flare_slow",
    ),
    buff(EffectId::OVERCLOCKING.0, "modifier_rattletrap_overclocking"),
    debuff(
        EffectId::OVERCLOCKING_DEBUFF.0,
        "modifier_rattletrap_overclocking_debuff",
    ),
    fleeting(EffectId::JETPACK.0, "modifier_rattletrap_jetpack"),
    buff(EffectId::HOOKSHOT.0, "modifier_rattletrap_hookshot"),
    gathered(
        EffectId::ARMOR_POWER_CHAINMAIL.0,
        "modifier_rattletrap_armor_power_chainmail",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        BATTERY_ASSAULT,
        POWER_COGS,
        ROCKET_FLARE,
        OVERCLOCKING,
        JETPACK,
        HOOKSHOT,
        ARMOR_POWER,
        JETPACK_TOGGLE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_RATTLETRAP,
    ability_data: data::ABILITY_ROWS,
};

/// Armor Power damage amplification in hundred-thousandths of a percent per armor point.
pub const ARMOR_POWER_PER_ARMOR: i64 = 55_845;
