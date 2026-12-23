unit!(500);

/// How much of its interval, as a ratio, a Turret waits from the moment it has a target to its
/// first missile (Dota 7.42a, build 7029).
pub const TURRET_FIRST_MISSILE_WAIT: (u32, u32) = (2, 3);

/// Uncontrollable missile-firing Turret deployed by Deploy Turrets (levels 1..4),
/// imported from `npc_dota_tinker_turret1..4` with HP from `tinker_deploy_turrets.turret_hp`.
const fn turret_unit(base: UnitDef, level: usize) -> UnitDef {
    base.with_kind(UnitKind::Ward)
        .with_no_attack()
        .with_max_hp(data::TINKER_DEPLOY_TURRETS_V.turret_hp.at(level).int())
}

pub const TURRET_UNITS: [UnitDef; 4] = [
    turret_unit(crate::unit_data::TINKER_TURRET_1_DEF, 0),
    turret_unit(crate::unit_data::TINKER_TURRET_2_DEF, 1),
    turret_unit(crate::unit_data::TINKER_TURRET_3_DEF, 2),
    turret_unit(crate::unit_data::TINKER_TURRET_4_DEF, 3),
];

pub const TURRET_UNIT: UnitDef = TURRET_UNITS[0];

abilities!(
    LASER.with_block(BlockTiming::Cast),
    MARCH_OF_THE_MACHINES,
    DEPLOY_TURRETS,
    WARP_GRENADE
        .with_shard(true)
        .with_hidden(false)
        .with_block(BlockTiming::Impact),
);

pub const KEEN_TELEPORT: AbilityDef = AbilityDef {
    behavior: (ability_from_data(AbilityId::KEEN_TELEPORT, &data::TINKER_KEEN_TELEPORT)).behavior.and(crate::Behavior::UNIT_TARGET),
    aim: Aim::Point,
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

abilities!(REARM, EUREKA);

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
    effect!(dispellable_debuff, TINKER_LASER_BLIND).with_stat(stats::laser_blind),
    effect!(dispellable_debuff, TINKER_SHRINK_RAY),
    effect!(fleeting, TINKER_REPAIR_BOTS),
    effect!(dispellable_debuff, TINKER_WARP_GRENADE).with_stat(stats::warp_grenade),
    effect!(buff, TINKER_REARM),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, EUREKA, None),
    ABILITIES,
    EFFECTS
);
