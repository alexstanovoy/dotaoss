//! Tinker (`npc_dota_hero_tinker`) at Dota 7.42's numbers.

pub mod data;

use bota_proto::{AbilityId, Aim, EffectId, HeroId, UnitKind};

use crate::effect::{buff, debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const TINKER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_TINKER, 500);

/// Uncontrollable missile-firing Turret deployed by Deploy Turrets.
pub const TURRET_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    max_hp: 40,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 600,
    night_vision: 600,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 15, max: 15 },
    bounty_xp: 15,
    ..crate::unit::BARE_UNIT
};

pub const LASER: AbilityDef =
    ability_from_data(AbilityId::LASER, &data::TINKER_LASER).with_block(BlockTiming::Cast);

pub const MARCH_OF_THE_MACHINES: AbilityDef = ability_from_data(
    AbilityId::MARCH_OF_THE_MACHINES,
    &data::TINKER_MARCH_OF_THE_MACHINES,
);

pub const DEPLOY_TURRETS: AbilityDef =
    ability_from_data(AbilityId::DEPLOY_TURRETS, &data::TINKER_DEPLOY_TURRETS);

pub const WARP_GRENADE: AbilityDef =
    ability_from_data(AbilityId::WARP_GRENADE, &data::TINKER_WARP_GRENADE)
        .with_shard(true)
        .with_hidden(false)
        .with_block(BlockTiming::Impact);

pub const KEEN_TELEPORT: AbilityDef = AbilityDef {
    aim: Aim::Point,
    point_or_unit: true,
    range: 0,
    ..ability_from_data(AbilityId::KEEN_TELEPORT, &data::TINKER_KEEN_TELEPORT)
};

/// The ranks of Keen Conveyance open allied buildings, creeps, and heroes in order.
pub fn keen_destination_kind(kind: UnitKind, rank: u8) -> bool {
    let def = crate::kind_def(kind);
    if def.takes_scrolls {
        return rank >= 1;
    }
    let data = &data::TINKER_KEEN_TELEPORT;
    let minimum = if kind == UnitKind::Hero {
        data.value("hero_teleport_level")
    } else if def.creep {
        data.value("creep_teleport_level")
    } else {
        return false;
    };
    i32::from(rank) >= minimum.first().int()
}

pub const KEEN_STARTING_COOLDOWN: u32 = data::TINKER_KEEN_TELEPORT
    .value("additional_starting_cooldown")
    .first()
    .secs()
    .ticks();

pub const REARM: AbilityDef = ability_from_data(AbilityId::REARM, &data::TINKER_REARM);

pub const EUREKA: AbilityDef = ability_from_data(AbilityId::EUREKA, &data::TINKER_EUREKA);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::LASER,
    AbilityId::MARCH_OF_THE_MACHINES,
    AbilityId::DEPLOY_TURRETS,
    AbilityId::WARP_GRENADE,
    AbilityId::KEEN_TELEPORT,
    AbilityId::REARM,
    AbilityId::EUREKA,
];

const ABILITIES: &[AbilityDef] = &[
    LASER,
    MARCH_OF_THE_MACHINES,
    DEPLOY_TURRETS,
    WARP_GRENADE,
    KEEN_TELEPORT,
    REARM,
    EUREKA,
];

const EFFECTS: &[EffectDef] = &[
    debuff(
        EffectId::TINKER_LASER_BLIND.0,
        "modifier_tinker_laser_blind",
    ),
    debuff(EffectId::TINKER_SHRINK_RAY.0, "modifier_tinker_shrink_ray"),
    buff(
        EffectId::TINKER_REPAIR_BOTS.0,
        "modifier_tinker_repair_bots",
    ),
    debuff(
        EffectId::TINKER_WARP_GRENADE.0,
        "modifier_tinker_warp_grenade",
    ),
    buff(EffectId::TINKER_REARM.0, "modifier_tinker_rearm"),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::TINKER,
        key: data::NPC_DOTA_HERO_TINKER.key,
        unit: &TINKER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::EUREKA),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TINKER,
    ability_data: data::ABILITY_ROWS,
};
