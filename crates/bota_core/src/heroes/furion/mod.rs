//! Nature's Prophet (`npc_dota_hero_furion`) at Dota 7.42a's numbers.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, dispellable_debuff};
use crate::hero_data::{ability_from_data, unit_from_hero_data};
use crate::heroes::HeroEntry;
use crate::unit::BARE_UNIT;
use crate::{AbilityDef, EffectDef, GoldRange, HeroDef, UnitDef};

pub const FURION: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_FURION, 600);

/// Base Treant summoned by Nature's Call (`npc_dota_furion_treant`).
/// Level-scaled HP, damage, armor, and move speed are applied via `StatBonus` / `StatMod` on spawn.
pub const TREANT_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    max_hp: 550,
    hp_regen: crate::hero_data::per_tick_of(crate::Dec::of("2.5")),
    damage: 15,
    damage_spread: 3,
    attack_range: 125,
    acquisition: 500,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 467,
    attack_backswing: 533,
    armor: 0,
    magic_resist_pct: 25,
    tree_walking: true,
    move_speed: 300,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 500,
    night_vision: 500,
    collision: 16,
    bound: 16,
    bounty_gold: GoldRange {
        min: data::FURION_FORCE_OF_NATURE_V
            .treant_gold_bounty_min
            .at(0)
            .int(),
        max: data::FURION_FORCE_OF_NATURE_V
            .treant_gold_bounty_max
            .at(0)
            .int(),
    },
    bounty_xp: data::FURION_FORCE_OF_NATURE_V.treant_xp_bounty.at(0).int(),
    ..BARE_UNIT
};

pub const SPROUT: AbilityDef = ability_from_data(AbilityId::SPROUT, &data::FURION_SPROUT)
    .with_cast_range(CastRange::Levels(data::FURION_SPROUT.cast_range));

pub const TELEPORTATION: AbilityDef =
    ability_from_data(AbilityId::TELEPORTATION, &data::FURION_TELEPORTATION);

pub const FORCE_OF_NATURE: AbilityDef =
    ability_from_data(AbilityId::FORCE_OF_NATURE, &data::FURION_FORCE_OF_NATURE);

pub const CURSE_OF_THE_FOREST: AbilityDef = ability_from_data(
    AbilityId::CURSE_OF_THE_FOREST,
    &data::FURION_CURSE_OF_THE_FOREST,
)
.with_shard(true)
.with_hidden(false);

pub const WRATH_OF_NATURE: AbilityDef =
    ability_from_data(AbilityId::WRATH_OF_NATURE, &data::FURION_WRATH_OF_NATURE);

pub const SPIRIT_OF_THE_FOREST: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_OF_THE_FOREST,
    &data::FURION_SPIRIT_OF_THE_FOREST,
);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::FURION,
    key: "npc_dota_hero_furion",
    unit: &FURION,
    // Hidden innate `SPIRIT_OF_THE_FOREST` is placed at the tail after all shown abilities.
    abilities: &[
        AbilityId::SPROUT,
        AbilityId::TELEPORTATION,
        AbilityId::FORCE_OF_NATURE,
        AbilityId::CURSE_OF_THE_FOREST,
        AbilityId::WRATH_OF_NATURE,
        AbilityId::SPIRIT_OF_THE_FOREST,
    ],
    innate: Some(AbilityId::SPIRIT_OF_THE_FOREST),
    talents: None,
};

const ABILITIES: &[AbilityDef] = &[
    SPROUT,
    TELEPORTATION,
    FORCE_OF_NATURE,
    CURSE_OF_THE_FOREST,
    WRATH_OF_NATURE,
    SPIRIT_OF_THE_FOREST,
];

const EFFECTS: &[EffectDef] = &[
    buff(
        EffectId::TELEPORTATION_SHIELD.0,
        "modifier_furion_teleport_shield",
    ),
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::CURSE_OF_THE_FOREST.0,
            "modifier_furion_curse_of_the_forest",
        )
    },
    dispellable_debuff(
        EffectId::WRATH_OF_NATURE_ENTANGLE.0,
        "modifier_furion_sprout_entangle",
    ),
    buff(
        EffectId::WRATH_OF_NATURE_BUFF.0,
        "modifier_furion_wrathofnature_buff_counter",
    ),
    buff(
        EffectId::SPIRIT_OF_THE_FOREST.0,
        "modifier_furion_spirit_of_the_forest",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_FURION,
    ability_data: data::ABILITY_ROWS,
};
