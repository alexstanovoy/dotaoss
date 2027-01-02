pub const TINKER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_TINKER, 500);
/// How much of its interval, as a ratio, a Turret waits from the moment it has a target to its
/// first missile (Dota 7.42a, build 7029).
pub const TURRET_FIRST_MISSILE_WAIT: (u32, u32) = (2, 3);
/// Uncontrollable missile-firing Turret deployed by Deploy Turrets (levels 1..4),
/// imported from `npc_dota_tinker_turret1..4` with HP from `tinker_deploy_turrets.turret_hp`.
const fn turret_unit(base: UnitDef, level: usize) -> UnitDef {
    base.with_kind(UnitKind::Ward)
        .with_no_attack()
        .with_max_hp(data::TINKER_DEPLOY_TURRETS_V.turret_hp.at(level).int())
        .with_takes_orders(false)
}
pub const TURRET_UNITS: [UnitDef; 4] = [
    turret_unit(crate::unit_data::TINKER_TURRET_1_DEF, 0),
    turret_unit(crate::unit_data::TINKER_TURRET_2_DEF, 1),
    turret_unit(crate::unit_data::TINKER_TURRET_3_DEF, 2),
    turret_unit(crate::unit_data::TINKER_TURRET_4_DEF, 3),
];
pub const TURRET_UNIT: UnitDef = TURRET_UNITS[0];
pub const LASER: AbilityDef = ability_from_data(AbilityId::LASER, &data::TINKER_LASER)
    .with_block(BlockTiming::Cast);
pub const MARCH_OF_THE_MACHINES: AbilityDef = ability_from_data(
    AbilityId::MARCH_OF_THE_MACHINES,
    &data::TINKER_MARCH_OF_THE_MACHINES,
);
pub const DEPLOY_TURRETS: AbilityDef = ability_from_data(
    AbilityId::DEPLOY_TURRETS,
    &data::TINKER_DEPLOY_TURRETS,
);
pub const WARP_GRENADE: AbilityDef = ability_from_data(
        AbilityId::WARP_GRENADE,
        &data::TINKER_WARP_GRENADE,
    )
    .with_shard(true)
    .with_hidden(false)
    .with_block(BlockTiming::Impact);
pub const KEEN_TELEPORT: AbilityDef = AbilityDef {
    behavior: (ability_from_data(AbilityId::KEEN_TELEPORT, &data::TINKER_KEEN_TELEPORT))
        .behavior
        .and(crate::Behavior::UNIT_TARGET),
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
pub const REARM: AbilityDef = ability_from_data(AbilityId::REARM, &data::TINKER_REARM);
pub const EUREKA: AbilityDef = ability_from_data(
    AbilityId::EUREKA,
    &data::TINKER_EUREKA,
);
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
    dispellable_debuff(EffectId::TINKER_LASER_BLIND.0, "modifier_tinker_laser_blind", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::laser_blind),
    dispellable_debuff(EffectId::TINKER_SHRINK_RAY.0, "modifier_tinker_shrink_ray", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shrink_ray),
    fleeting(EffectId::TINKER_REPAIR_BOTS.0, "modifier_tinker_repair_bots", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::repair_bots),
    dispellable_debuff(EffectId::TINKER_WARP_GRENADE.0, "modifier_tinker_warp_grenade", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::warp_grenade),
    buff(EffectId::TINKER_REARM.0, "modifier_tinker_rearm", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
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
