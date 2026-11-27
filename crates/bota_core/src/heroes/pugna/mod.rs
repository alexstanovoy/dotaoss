//! Pugna (`npc_dota_hero_pugna`) — Dota 7.42 hero definition.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::CastRange;
use crate::effect::{buff, debuff, dispellable_debuff};
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, HeroEntry, HitCount, TargetFilter,
    UnitDef, ability_from_data, unit_from_hero_data,
};

pub const PUGNA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_PUGNA, 500);

/// Immobile Nether Ward summoned by `pugna_nether_ward`.
pub const NETHER_WARD_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    max_hp: 3,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 1000,
    attack_speed: 100,
    attack_point: 0,
    attack_backswing: 0,
    projectile_speed: None,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 600,
    night_vision: 600,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 20, max: 20 },
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

pub const NETHER_BLAST: AbilityDef =
    ability_from_data(AbilityId::NETHER_BLAST, &data::PUGNA_NETHER_BLAST);

pub const DECREPIFY: AbilityDef = AbilityDef {
    targets: TargetFilter::HEROES_AND_BASIC,
    at_an_enemy: false,
    ..ability_from_data(AbilityId::DECREPIFY, &data::PUGNA_DECREPIFY).with_block(BlockTiming::Cast)
}
.with_cast_range(CastRange::Levels(data::PUGNA_DECREPIFY.cast_range));

pub const NETHER_WARD: AbilityDef =
    ability_from_data(AbilityId::NETHER_WARD, &data::PUGNA_NETHER_WARD).with_cast_range(
        CastRange::Value(&data::PUGNA_NETHER_WARD_V.ability_cast_range),
    );

pub const OBLIVION_SAVANT: AbilityDef =
    ability_from_data(AbilityId::OBLIVION_SAVANT, &data::PUGNA_OBLIVION_SAVANT);

pub const LIFE_DRAIN: AbilityDef = AbilityDef {
    targets: TargetFilter::HEROES_AND_BASIC,
    at_an_enemy: false,
    duration: data::PUGNA_LIFE_DRAIN
        .value("AbilityDuration")
        .at(0)
        .secs()
        .ticks(),
    ..ability_from_data(AbilityId::LIFE_DRAIN, &data::PUGNA_LIFE_DRAIN)
        .with_block(BlockTiming::Cast)
};

pub const ABILITIES: &[AbilityDef] = &[
    NETHER_BLAST,
    DECREPIFY,
    NETHER_WARD,
    LIFE_DRAIN,
    OBLIVION_SAVANT,
];

pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::PUGNA_DECREPIFY.0, "modifier_pugna_decrepify"),
    buff(EffectId::PUGNA_NETHER_WARD.0, "modifier_pugna_nether_ward"),
    debuff(
        EffectId::PUGNA_NETHER_WARD_AURA.0,
        "modifier_pugna_nether_ward_aura",
    ),
    buff(
        EffectId::PUGNA_LIFE_DRAIN_CASTER.0,
        "modifier_pugna_life_drain_caster",
    ),
    EffectDef {
        per_source: true,
        ..debuff(EffectId::PUGNA_LIFE_DRAIN.0, "modifier_pugna_life_drain")
    },
    EffectDef {
        dispellable: true,
        ..buff(
            EffectId::PUGNA_DECREPIFY_ALLY.0,
            "modifier_pugna_decrepify_ally",
        )
    },
];

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PUGNA,
    key: data::NPC_DOTA_HERO_PUGNA.key,
    unit: &PUGNA,
    abilities: &[
        AbilityId::NETHER_BLAST,
        AbilityId::DECREPIFY,
        AbilityId::NETHER_WARD,
        AbilityId::LIFE_DRAIN,
        AbilityId::OBLIVION_SAVANT,
    ],
    innate: Some(AbilityId::OBLIVION_SAVANT),
    talents: None,
};

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_PUGNA,
    ability_data: data::ABILITY_ROWS,
};
