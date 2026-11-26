//! Lycan (`npc_dota_hero_lycan`), Dota 7.42.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff, hidden};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data, unit_from_hero_data,
};

pub const LYCAN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LYCAN, 450);

const fn wolf_unit(level: usize) -> UnitDef {
    let hp = [325, 375, 425, 475][level];
    let damage = [21, 27, 33, 39][level];
    let bat = [1200, 1100, 1000, 900][level];
    let speed = [400, 420, 440, 460][level];
    let bounty = [21, 26, 36, 41][level];
    UnitDef {
        kind: UnitKind::CreepNeutral,
        max_hp: hp,
        hp_regen: bota_proto::Fixed::from_ratio(1, 2),
        max_mana: 0,
        damage,
        damage_spread: 2,
        attack_range: 90,
        acquisition: 500,
        attack_time: bat,
        attack_speed: 100,
        attack_point: 330,
        attack_backswing: 640,
        armor: 0,
        magic_resist_pct: [45, 50, 55, 60][level],
        move_speed: speed,
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: 1200,
        night_vision: 800,
        collision: crate::rules::MELEE_CREEP_COLLISION,
        bound: crate::rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange::exactly(bounty),
        bounty_xp: 20,
        ..crate::unit::BARE_UNIT
    }
}

pub const LYCAN_WOLF_UNITS: [UnitDef; 4] = [wolf_unit(0), wolf_unit(1), wolf_unit(2), wolf_unit(3)];

pub const SUMMON_WOLVES: AbilityDef =
    ability_from_data(AbilityId::SUMMON_WOLVES, &data::LYCAN_SUMMON_WOLVES);

pub const HOWL: AbilityDef = ability_from_data(AbilityId::HOWL, &data::LYCAN_HOWL);

pub const FERAL_IMPULSE: AbilityDef =
    ability_from_data(AbilityId::FERAL_IMPULSE, &data::LYCAN_FERAL_IMPULSE);

pub const WOLF_BITE: AbilityDef = ability_from_data(AbilityId::WOLF_BITE, &data::LYCAN_WOLF_BITE)
    .with_scepter(true)
    .with_hidden(false);

pub const PACK_HUNTER: AbilityDef =
    ability_from_data(AbilityId::PACK_HUNTER, &data::LYCAN_PACK_HUNTER).with_granted_at(1);

pub const SHAPESHIFT: AbilityDef =
    ability_from_data(AbilityId::SHAPESHIFT, &data::LYCAN_SHAPESHIFT);

const HIGHTAIL: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_HIGHTAIL,
    &data::LYCAN_SUMMON_WOLVES_HIGHTAIL,
);
const CRIPPLE: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_CRIPPLE,
    &data::LYCAN_SUMMON_WOLVES_CRITICAL_STRIKE,
);
const WOLF_INVISIBILITY: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_INVISIBILITY,
    &data::LYCAN_SUMMON_WOLVES_INVISIBILITY,
);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LYCAN,
    key: data::NPC_DOTA_HERO_LYCAN.key,
    unit: &LYCAN,
    abilities: &[
        AbilityId::SUMMON_WOLVES,
        AbilityId::HOWL,
        AbilityId::FERAL_IMPULSE,
        AbilityId::WOLF_BITE,
        AbilityId::PACK_HUNTER,
        AbilityId::SHAPESHIFT,
    ],
    innate: Some(AbilityId::PACK_HUNTER),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(
        EffectId::PACK_HUNTER_MARKED.0,
        "modifier_lycan_pack_hunter_marked",
    ),
    buff(EffectId::LYCAN_WOLF.0, "modifier_lycan_summon_wolves"),
    buff(
        EffectId::LYCAN_WOLF_INVIS.0,
        "modifier_lycan_summon_wolves_invis",
    ),
    dispellable_debuff(EffectId::HOWL.0, "modifier_lycan_howl"),
    buff(EffectId::FERAL_IMPULSE.0, "modifier_lycan_feral_impulse"),
    buff(EffectId::SHAPESHIFT.0, "modifier_lycan_shapeshift"),
    buff(
        EffectId::SHAPESHIFT_SPEED.0,
        "modifier_lycan_shapeshift_speed",
    ),
    buff(EffectId::WOLF_BITE.0, "modifier_lycan_wolf_bite"),
    buff(
        EffectId::LYCAN_WOLF_HIGHTAIL.0,
        "modifier_lycan_summon_wolves_hightail",
    ),
    dispellable_debuff(
        EffectId::LYCAN_WOLF_CRIPPLE.0,
        "modifier_lycan_summon_wolves_critical_strike",
    ),
    hidden(EffectId::LYCAN_WOLF_FADE.0, "bota_lycan_wolf_fade"),
    hidden(
        EffectId::SHAPESHIFT_TRANSFORM.0,
        "modifier_lycan_shapeshift_transform",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        SUMMON_WOLVES,
        HOWL,
        FERAL_IMPULSE,
        WOLF_BITE,
        PACK_HUNTER,
        SHAPESHIFT,
        HIGHTAIL,
        CRIPPLE,
        WOLF_INVISIBILITY,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LYCAN,
    ability_data: data::ABILITY_ROWS,
};
