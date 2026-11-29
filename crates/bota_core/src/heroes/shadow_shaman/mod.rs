//! Shadow Shaman (`npc_dota_hero_shadow_shaman`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityData, AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, UnitDef,
    ability_from_data, unit_from_hero_data,
};

pub const ETHER_SHOCK_DATA: &AbilityData = &data::SHADOW_SHAMAN_ETHER_SHOCK;
pub const VOODOO_DATA: &AbilityData = &data::SHADOW_SHAMAN_VOODOO;
pub const SHACKLES_DATA: &AbilityData = &data::SHADOW_SHAMAN_SHACKLES;
pub const FOWL_PLAY_DATA: &AbilityData = &data::SHADOW_SHAMAN_FOWL_PLAY;
pub const URNACONDA_DATA: &AbilityData = &data::SHADOW_SHAMAN_URNACONDA;
pub const MASS_SERPENT_WARD_DATA: &AbilityData = &data::SHADOW_SHAMAN_MASS_SERPENT_WARD;

pub const SHADOW_SHAMAN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SHADOW_SHAMAN, 500);

/// Immobile Serpent Ward summoned by Mass Serpent Ward (and scaled 4x by Urnaconda).
pub const SERPENT_WARD_UNIT: UnitDef = UnitDef {
    facing_class: Some(crate::UnitFacingClass::SerpentWard),
    kind: UnitKind::Ward,
    max_hp: 8,
    max_mana: 0,
    damage: 50,
    damage_spread: 0,
    attack_range: 650,
    acquisition: 650,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 500,
    projectile_speed: Some(900),
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 1200,
    night_vision: 800,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 20, max: 26 },
    bounty_xp: 31,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

pub const ETHER_SHOCK: AbilityDef =
    ability_from_data(AbilityId::ETHER_SHOCK, &data::SHADOW_SHAMAN_ETHER_SHOCK)
        .with_block(BlockTiming::Cast);

pub const SHADOW_SHAMAN_VOODOO: AbilityDef =
    ability_from_data(AbilityId::SHADOW_SHAMAN_VOODOO, &data::SHADOW_SHAMAN_VOODOO)
        .with_block(BlockTiming::Cast);

pub const SHACKLES: AbilityDef = AbilityDef {
    resisted_channel: true,
    ..ability_from_data(AbilityId::SHACKLES, &data::SHADOW_SHAMAN_SHACKLES)
        .with_block(BlockTiming::Cast)
}
.with_cast_range(CastRange::Value(
    &data::SHADOW_SHAMAN_SHACKLES_V.ability_cast_range,
));

pub const FOWL_PLAY: AbilityDef =
    ability_from_data(AbilityId::FOWL_PLAY, &data::SHADOW_SHAMAN_FOWL_PLAY);

pub const URNACONDA: AbilityDef =
    ability_from_data(AbilityId::URNACONDA, &data::SHADOW_SHAMAN_URNACONDA).with_shard(true);

pub const MASS_SERPENT_WARD: AbilityDef = ability_from_data(
    AbilityId::MASS_SERPENT_WARD,
    &data::SHADOW_SHAMAN_MASS_SERPENT_WARD,
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::ETHER_SHOCK,
    AbilityId::SHADOW_SHAMAN_VOODOO,
    AbilityId::SHACKLES,
    AbilityId::FOWL_PLAY,
    AbilityId::URNACONDA,
    AbilityId::MASS_SERPENT_WARD,
];

const ABILITIES: &[AbilityDef] = &[
    ETHER_SHOCK,
    SHADOW_SHAMAN_VOODOO,
    SHACKLES,
    FOWL_PLAY,
    URNACONDA,
    MASS_SERPENT_WARD,
];

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::SHADOW_SHAMAN_VOODOO.0,
            "modifier_shadow_shaman_voodoo",
        )
    },
    EffectDef {
        strong_dispellable: true,
        ..debuff(
            EffectId::SHADOW_SHAMAN_SHACKLES.0,
            "modifier_shadow_shaman_shackles",
        )
    },
    buff(
        EffectId::FOWL_PLAY_CHICKEN.0,
        "modifier_shadow_shaman_chicken_speed",
    ),
    buff(
        EffectId::FOWL_PLAY_DAMAGE_REDUCTION.0,
        "modifier_shadow_shaman_fowl_play_damage_reduction",
    ),
    buff(
        EffectId::FOWL_PLAY_INVULN.0,
        "modifier_shadow_shaman_fowl_play_invuln",
    ),
    buff(
        EffectId::SERPENT_WARD.0,
        "modifier_shadow_shaman_serpent_ward",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::SHADOW_SHAMAN,
        key: data::NPC_DOTA_HERO_SHADOW_SHAMAN.key,
        unit: &SHADOW_SHAMAN,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::FOWL_PLAY),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SHADOW_SHAMAN,
    ability_data: data::ABILITY_ROWS,
};
