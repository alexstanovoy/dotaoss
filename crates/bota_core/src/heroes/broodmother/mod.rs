//! Broodmother (`npc_dota_hero_broodmother`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, Aim, EffectId, Fixed, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data, rules,
    unit_from_hero_data,
};

pub const BROODMOTHER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_BROODMOTHER, 500);

const fn regen_per_tick(tenths_per_sec: i32) -> Fixed {
    Fixed {
        raw: (tenths_per_sec * Fixed::from_int(1).raw) / (10 * rules::TICKS_PER_SECOND as i32),
    }
}

const fn spiderling_unit(level: usize) -> UnitDef {
    let base_hp = data::BROODMOTHER_SPAWN_SPIDERLINGS
        .value("tooltip_spiderling_hp")
        .at(0)
        .int();
    let dmg_bonus = data::BROODMOTHER_SPAWN_SPIDERLINGS
        .value("damage_bonus")
        .at(level)
        .int();
    UnitDef {
        kind: UnitKind::CreepNeutral,
        max_hp: base_hp,
        hp_regen: regen_per_tick(20),
        max_mana: 0,
        damage: 17 + dmg_bonus,
        damage_spread: 3,
        attack_range: 100,
        acquisition: 500,
        attack_time: 1600,
        attack_speed: 100,
        attack_point: 500,
        attack_backswing: 500,
        armor: 0,
        magic_resist_pct: 25,
        move_speed: 350,
        turn_rate: rules::TURN_RATE_BRADS,
        day_vision: 400,
        night_vision: 400,
        collision: rules::MELEE_CREEP_COLLISION,
        bound: rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange::exactly(9),
        bounty_xp: 9,
        ..crate::unit::BARE_UNIT
    }
}

pub const SPIDERLING_UNITS: [UnitDef; 3] =
    [spiderling_unit(0), spiderling_unit(1), spiderling_unit(2)];

pub const SPIDERITE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    max_hp: 120,
    hp_regen: regen_per_tick(20),
    max_mana: 0,
    damage: 12,
    damage_spread: 1,
    attack_range: 100,
    acquisition: 500,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 500,
    attack_backswing: 500,
    armor: 0,
    magic_resist_pct: 25,
    move_speed: 350,
    turn_rate: rules::TURN_RATE_BRADS,
    day_vision: 400,
    night_vision: 400,
    collision: rules::MELEE_CREEP_COLLISION,
    bound: rules::MELEE_CREEP_BOUND,
    bounty_gold: GoldRange::exactly(3),
    bounty_xp: 3,
    ..crate::unit::BARE_UNIT
};

pub const INSATIABLE_HUNGER: AbilityDef = ability_from_data(
    AbilityId::INSATIABLE_HUNGER,
    &data::BROODMOTHER_INSATIABLE_HUNGER,
);

pub const WEB_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 1,
    invulnerable: true,
    ..crate::unit::BARE_UNIT
};

const DESTROY_SPIN_WEB: AbilityDef = AbilityDef {
    id: AbilityId::DESTROY_SPIN_WEB,
    key: "broodmother_spin_web_destroy",
    passive: false,
    max_level: 1,
    immediate: true,
    granted_at: Some(1),
    ..crate::ability::BARE_ABILITY
};

pub const SPIN_WEB: AbilityDef =
    ability_from_data(AbilityId::SPIN_WEB, &data::BROODMOTHER_SPIN_WEB);

pub const INCAPACITATING_BITE: AbilityDef = ability_from_data(
    AbilityId::INCAPACITATING_BITE,
    &data::BROODMOTHER_INCAPACITATING_BITE,
);

pub const STICKY_SNARE: AbilityDef =
    ability_from_data(AbilityId::STICKY_SNARE, &data::BROODMOTHER_STICKY_SNARE)
        .with_aim(Aim::Vector)
        .with_scepter(true)
        .with_hidden(false);

pub const SPIDERS_MILK: AbilityDef =
    ability_from_data(AbilityId::SPIDERS_MILK, &data::BROODMOTHER_SPIDERS_MILK).with_granted_at(1);

pub const SPAWN_SPIDERLINGS: AbilityDef = ability_from_data(
    AbilityId::SPAWN_SPIDERLINGS,
    &data::BROODMOTHER_SPAWN_SPIDERLINGS,
)
.with_block(BlockTiming::Cast);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BROODMOTHER,
    key: data::NPC_DOTA_HERO_BROODMOTHER.key,
    unit: &BROODMOTHER,
    abilities: &[
        AbilityId::INSATIABLE_HUNGER,
        AbilityId::SPIN_WEB,
        AbilityId::INCAPACITATING_BITE,
        AbilityId::STICKY_SNARE,
        AbilityId::SPAWN_SPIDERLINGS,
        AbilityId::SPIDERS_MILK,
    ],
    innate: Some(AbilityId::SPIDERS_MILK),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    buff(
        EffectId::INSATIABLE_HUNGER.0,
        "modifier_broodmother_insatiable_hunger",
    ),
    buff(EffectId::SPIN_WEB.0, "modifier_broodmother_spin_web"),
    dispellable_debuff(
        EffectId::INCAPACITATING_BITE.0,
        "modifier_broodmother_incapacitating_bite_orb",
    ),
    dispellable_debuff(
        EffectId::STICKY_SNARE_ROOT.0,
        "modifier_broodmother_sticky_snare_root",
    ),
    buff(
        EffectId::SPIDERS_MILK_HEAL.0,
        "modifier_broodmother_spiders_milk_heal",
    ),
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::SPAWN_SPIDERLINGS.0,
            "modifier_broodmother_spawn_spiderlings",
        )
    },
    dispellable_debuff(
        EffectId::SPAWN_SPIDERLINGS_SLOW.0,
        "modifier_broodmother_spawn_spiderlings_slow",
    ),
    dispellable_debuff(
        EffectId::SPIDERLING_POISON_STING.0,
        "modifier_broodmother_poison_sting_debuff",
    ),
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::SPAWN_SPIDERITE_DEBUFF.0,
            "modifier_broodmother_spawn_spiderite_debuff",
        )
    },
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        INSATIABLE_HUNGER,
        SPIN_WEB,
        INCAPACITATING_BITE,
        STICKY_SNARE,
        SPAWN_SPIDERLINGS,
        SPIDERS_MILK,
        DESTROY_SPIN_WEB,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BROODMOTHER,
    ability_data: data::ABILITY_ROWS,
};
