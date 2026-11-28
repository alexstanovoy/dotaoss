//! Beastmaster (`npc_dota_hero_beastmaster`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, EffectId, Fixed, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff, gathered};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data, rules,
    unit_from_hero_data,
};

pub const BEASTMASTER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_BEASTMASTER, 700);

const fn regen_per_tick(tenths_per_sec: i32) -> Fixed {
    Fixed {
        raw: (tenths_per_sec * Fixed::from_int(1).raw) / (10 * rules::TICKS_PER_SECOND as i32),
    }
}

const fn razorback_unit(level: usize) -> UnitDef {
    let hp = data::BEASTMASTER_SUMMON_RAZORBACK
        .value("boar_base_max_health")
        .at(level)
        .int();
    let dmg = data::BEASTMASTER_SUMMON_RAZORBACK
        .value("boar_base_damage")
        .at(level)
        .int();
    let ms = data::BEASTMASTER_SUMMON_RAZORBACK
        .value("boar_base_movespeed")
        .at(level)
        .int();
    let xp = data::BEASTMASTER_SUMMON_RAZORBACK
        .value("boar_base_xp_bounty")
        .at(level)
        .int();
    UnitDef {
        kind: UnitKind::CreepNeutral,
        max_hp: hp,
        hp_regen: regen_per_tick(15),
        max_mana: 0,
        damage: dmg,
        damage_spread: 0,
        attack_range: 550,
        acquisition: 600,
        attack_time: 1350,
        attack_speed: 100,
        attack_point: 500,
        attack_backswing: 500,
        projectile_speed: Some(1500),
        armor: 1,
        magic_resist_pct: 0,
        move_speed: ms,
        turn_rate: rules::TURN_RATE_BRADS,
        day_vision: 1400,
        night_vision: 800,
        collision: rules::MELEE_CREEP_COLLISION,
        bound: rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange { min: 26, max: 38 },
        bounty_xp: xp,
        ..crate::unit::BARE_UNIT
    }
}

pub const RAZORBACK_UNITS: [UnitDef; 4] = [
    razorback_unit(0),
    razorback_unit(1),
    razorback_unit(2),
    razorback_unit(3),
];

const fn raptor_unit(level: usize) -> UnitDef {
    let hp = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_max_health")
        .at(level)
        .int();
    let gold = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_gold_bounty")
        .at(level)
        .int();
    let xp = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_xp_bounty")
        .at(level)
        .int();
    let mr = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_magic_resist")
        .at(level)
        .int();
    let vision = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_vision_range")
        .at(level)
        .int();
    let ms = data::BEASTMASTER_SUMMON_RAPTOR
        .value("min_move_speed")
        .at(0)
        .int();
    UnitDef {
        kind: UnitKind::CreepNeutral,
        max_hp: hp,
        hp_regen: regen_per_tick(15),
        max_mana: 0,
        damage: 0,
        damage_spread: 0,
        attack_range: 0,
        acquisition: 0,
        attack_time: 1700,
        attack_speed: 100,
        attack_point: 300,
        attack_backswing: 500,
        armor: 6,
        magic_resist_pct: mr,
        move_speed: ms,
        turn_rate: rules::TURN_RATE_BRADS,
        day_vision: vision,
        night_vision: vision,
        collision: rules::MELEE_CREEP_COLLISION,
        bound: rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange::exactly(gold),
        bounty_xp: xp,
        ..crate::unit::BARE_UNIT
    }
}

pub const RAPTOR_UNITS: [UnitDef; 4] = [
    raptor_unit(0),
    raptor_unit(1),
    raptor_unit(2),
    raptor_unit(3),
];

pub const THUNDERHIDE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    ancient: true,
    creep_hero: true,
    max_hp: data::BEASTMASTER_SUMMON_THUNDERHIDE
        .value("thunderhide_base_max_health")
        .at(0)
        .int(),
    hp_regen: regen_per_tick(5),
    max_mana: 400,
    mana_regen: regen_per_tick(10),
    damage: data::BEASTMASTER_SUMMON_THUNDERHIDE
        .value("thunderhide_base_damage")
        .at(0)
        .int(),
    damage_spread: 0,
    attack_range: 525,
    acquisition: 600,
    attack_time: 1250,
    attack_speed: 120,
    attack_point: 300,
    attack_backswing: 500,
    projectile_speed: Some(1500),
    armor: 7,
    magic_resist_pct: 30,
    move_speed: data::BEASTMASTER_SUMMON_THUNDERHIDE
        .value("thunderhide_base_movespeed")
        .at(0)
        .int(),
    turn_rate: rules::TURN_RATE_BRADS,
    day_vision: 1400,
    night_vision: 800,
    collision: rules::HERO_COLLISION,
    bound: rules::HERO_BOUND,
    bounty_gold: GoldRange::exactly(175),
    bounty_xp: data::BEASTMASTER_SUMMON_THUNDERHIDE
        .value("thunderhide_base_xp_bounty")
        .at(0)
        .int(),
    ..crate::unit::BARE_UNIT
};

pub const WILD_AXES: AbilityDef =
    ability_from_data(AbilityId::WILD_AXES, &data::BEASTMASTER_WILD_AXES);

pub const SUMMON_RAZORBACK: AbilityDef = ability_from_data(
    AbilityId::SUMMON_RAZORBACK,
    &data::BEASTMASTER_SUMMON_RAZORBACK,
);

pub const SUMMON_RAPTOR: AbilityDef =
    ability_from_data(AbilityId::SUMMON_RAPTOR, &data::BEASTMASTER_SUMMON_RAPTOR);

pub const INNER_BEAST: AbilityDef =
    ability_from_data(AbilityId::INNER_BEAST, &data::BEASTMASTER_INNER_BEAST).with_granted_at(1);

pub const SUMMON_THUNDERHIDE: AbilityDef = ability_from_data(
    AbilityId::SUMMON_THUNDERHIDE,
    &data::BEASTMASTER_SUMMON_THUNDERHIDE,
)
.with_scepter(true)
.with_hidden(false);

pub const PRIMAL_ROAR: AbilityDef =
    ability_from_data(AbilityId::PRIMAL_ROAR, &data::BEASTMASTER_PRIMAL_ROAR)
        .with_block(BlockTiming::Cast);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BEASTMASTER,
    key: data::NPC_DOTA_HERO_BEASTMASTER.key,
    unit: &BEASTMASTER,
    abilities: &[
        AbilityId::WILD_AXES,
        AbilityId::SUMMON_RAZORBACK,
        AbilityId::SUMMON_RAPTOR,
        AbilityId::SUMMON_THUNDERHIDE,
        AbilityId::PRIMAL_ROAR,
        AbilityId::INNER_BEAST,
    ],
    innate: Some(AbilityId::INNER_BEAST),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
            EffectId::WILD_AXES_AMP.0,
            "modifier_beastmaster_axe_stack_counter",
        )
    },
    dispellable_debuff(
        EffectId::BOAR_POISON.0,
        "modifier_beastmaster_boar_poison_effect",
    ),
    dispellable_debuff(
        EffectId::RAPTOR_ROOT.0,
        "modifier_beastmaster_hawk_dive_root",
    ),
    buff(EffectId::INNER_BEAST.0, "modifier_beastmaster_inner_beast"),
    gathered(
        EffectId::THUNDERHIDE_DRUM.0,
        "modifier_beastmaster_thunderhide_drum_aura",
    ),
    dispellable_debuff(
        EffectId::THUNDERHIDE_SLAM.0,
        "modifier_beastmaster_thunderhide_slam",
    ),
    dispellable_debuff(
        EffectId::PRIMAL_ROAR_SLOW.0,
        "modifier_beastmaster_primal_roar_slow",
    ),
    EffectDef {
        dispellable: true,
        ..buff(
            EffectId::PRIMAL_ROAR_SPEED.0,
            "modifier_beastmaster_primal_roar_speed",
        )
    },
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        WILD_AXES,
        SUMMON_RAZORBACK,
        SUMMON_RAPTOR,
        SUMMON_THUNDERHIDE,
        PRIMAL_ROAR,
        INNER_BEAST,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BEASTMASTER,
    ability_data: data::ABILITY_ROWS,
};
