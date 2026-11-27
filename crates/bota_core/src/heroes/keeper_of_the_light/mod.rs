//! Keeper of the Light (`npc_dota_hero_keeper_of_the_light`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HitCount, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const KEEPER_OF_THE_LIGHT: UnitDef =
    unit_from_hero_data(&data::NPC_DOTA_HERO_KEEPER_OF_THE_LIGHT, 850);

/// Destroyable Ignis Fatuus beacon summoned by Aghanim's Scepter Will-O-Wisp.
pub const WILL_O_WISP_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    max_hp: 8,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 0,
    attack_speed: 0,
    attack_point: 0,
    attack_backswing: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 1800,
    night_vision: 800,
    collision: crate::rules::HERO_COLLISION,
    bound: crate::rules::HERO_BOUND,
    bounty_gold: GoldRange::exactly(100),
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

pub const ILLUMINATE: AbilityDef =
    ability_from_data(AbilityId::ILLUMINATE, &data::KEEPER_OF_THE_LIGHT_ILLUMINATE);

pub const BLINDING_LIGHT: AbilityDef = ability_from_data(
    AbilityId::BLINDING_LIGHT,
    &data::KEEPER_OF_THE_LIGHT_BLINDING_LIGHT,
)
.with_cast_range(CastRange::Levels(
    data::KEEPER_OF_THE_LIGHT_BLINDING_LIGHT.cast_range,
));

pub const CHAKRA_MAGIC: AbilityDef = ability_from_data(
    AbilityId::CHAKRA_MAGIC,
    &data::KEEPER_OF_THE_LIGHT_CHAKRA_MAGIC,
);

pub const SOLAR_BIND: AbilityDef = ability_from_data(
    AbilityId::SOLAR_BIND,
    &data::KEEPER_OF_THE_LIGHT_RADIANT_BIND,
)
.with_hidden(false)
.with_block(BlockTiming::Cast);

pub const WILL_O_WISP: AbilityDef = ability_from_data(
    AbilityId::WILL_O_WISP,
    &data::KEEPER_OF_THE_LIGHT_WILL_O_WISP,
)
.with_scepter(true)
.with_hidden(false);

pub const SPIRIT_FORM: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_FORM,
    &data::KEEPER_OF_THE_LIGHT_SPIRIT_FORM,
);

pub const ILLUMINATE_END: AbilityDef = ability_from_data(
    AbilityId::ILLUMINATE_END,
    &data::KEEPER_OF_THE_LIGHT_ILLUMINATE_END,
)
.with_hidden(false)
.with_immediate(true)
.with_ignores_channel(true);

pub const BRIGHT_SPEED: AbilityDef = ability_from_data(
    AbilityId::BRIGHT_SPEED,
    &data::KEEPER_OF_THE_LIGHT_BRIGHT_SPEED,
)
.with_granted_at(1);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::KEEPER_OF_THE_LIGHT,
    key: data::NPC_DOTA_HERO_KEEPER_OF_THE_LIGHT.key,
    unit: &KEEPER_OF_THE_LIGHT,
    abilities: &[
        AbilityId::ILLUMINATE,
        AbilityId::BLINDING_LIGHT,
        AbilityId::CHAKRA_MAGIC,
        AbilityId::SOLAR_BIND,
        AbilityId::WILL_O_WISP,
        AbilityId::SPIRIT_FORM,
        AbilityId::ILLUMINATE_END,
        AbilityId::BRIGHT_SPEED,
    ],
    innate: Some(AbilityId::BRIGHT_SPEED),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::BLINDING_LIGHT.0,
        "modifier_keeper_of_the_light_blinding_light",
    ),
    dispellable_debuff(
        EffectId::SOLAR_BIND.0,
        "modifier_keeper_of_the_light_radiant_bind",
    ),
    buff(
        EffectId::SPIRIT_FORM.0,
        "modifier_keeper_of_the_light_spirit_form",
    ),
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::WILL_O_WISP.0,
            "modifier_keeper_of_the_light_will_o_wisp",
        )
    },
    buff(
        EffectId::WILL_O_WISP_BEACON.0,
        "modifier_keeper_of_the_light_will_o_wisp_beacon",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ILLUMINATE,
        BLINDING_LIGHT,
        CHAKRA_MAGIC,
        SOLAR_BIND,
        WILL_O_WISP,
        SPIRIT_FORM,
        ILLUMINATE_END,
        BRIGHT_SPEED,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_KEEPER_OF_THE_LIGHT,
    ability_data: data::ABILITY_ROWS,
};
