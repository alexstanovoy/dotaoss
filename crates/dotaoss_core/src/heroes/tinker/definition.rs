unit!(500);

/// Uncontrollable missile-firing Turret deployed by Deploy Turrets (levels 1..4).
const fn turret_unit(template: &'static str, bounty: i32) -> UnitDef {
    UnitDef {
        template: crate::Template::Unit(template),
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
        turn_rate: crate::turn_rate_brads(crate::Dec::of("0.55")), // KV of `npc_dota_tinker_turret*`
        day_vision: 700,
        night_vision: 700,
        collision: crate::rules::COURIER_COLLISION,
        bound: crate::rules::COURIER_BOUND,
        bounty_gold: GoldRange {
            min: bounty,
            max: bounty,
        },
        bounty_xp: bounty,
        ..crate::unit::BARE_UNIT
    }
}

pub const TURRET_UNITS: [UnitDef; 4] = [
    turret_unit("npc_dota_tinker_turret1", 5),
    turret_unit("npc_dota_tinker_turret1", 10),
    turret_unit("npc_dota_tinker_turret1", 15),
    turret_unit("npc_dota_tinker_turret1", 20),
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
    effect!(debuff, TINKER_SHRINK_RAY),
    effect!(fleeting, TINKER_REPAIR_BOTS),
    effect!(dispellable_debuff, TINKER_WARP_GRENADE).with_stat(stats::warp_grenade),
    effect!(buff, TINKER_REARM),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, EUREKA, None),
    ABILITIES,
    EFFECTS
);
