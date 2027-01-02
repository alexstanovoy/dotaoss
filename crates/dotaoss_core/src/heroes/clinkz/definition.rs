pub const CLINKZ: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_CLINKZ, 600);
/// Immobile Skeleton Archer summoned by Skeleton Walk and Burning Army
/// (`npc_dota_clinkz_skeleton_archer`, with hit-count pips, attack rate, and Clinkz's attack range
/// verified on Dota 7.42a build 7029).
pub static SKELETON_ARCHER_UNIT: UnitDef = crate::unit_data::CLINKZ_SKELETON_ARCHER_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(
        data::CLINKZ_WIND_WALK_V.skeleton_health.first().int() * crate::QUARTERS_A_PIP,
    )
    .with_attack_range(data::NPC_DOTA_HERO_CLINKZ.attack_range)
    .with_attack_time(data::CLINKZ_WIND_WALK_V.attack_rate.first().0 as u32)
    .with_attack_backswing(500)
    .with_hit_count(Some(HitCount::pips(false)))
    .with_takes_orders(false);
pub const STRAFE: AbilityDef = ability_from_data(
    AbilityId::STRAFE,
    &data::CLINKZ_STRAFE,
);
pub const SEARING_ARROWS: AbilityDef = ability_from_data(
        AbilityId::SEARING_ARROWS,
        &data::CLINKZ_SEARING_ARROWS,
    )
    .with_attack_windup();
pub const DEATH_PACT: AbilityDef = ability_from_data(
    AbilityId::DEATH_PACT,
    &data::CLINKZ_DEATH_PACT,
);
pub const BURNING_BARRAGE: AbilityDef = ability_from_data(
        AbilityId::BURNING_BARRAGE,
        &data::CLINKZ_BURNING_BARRAGE,
    )
    .with_shard(true)
    .with_hidden(false);
pub const BURNING_ARMY: AbilityDef = ability_from_data(
        AbilityId::BURNING_ARMY,
        &data::CLINKZ_BURNING_ARMY,
    )
    .with_aim(dotaoss_proto::Aim::Vector)
    .with_behavior_flags(crate::Behavior::POINT)
    .with_scepter(true)
    .with_hidden(false);
pub const SKELETON_WALK: AbilityDef = ability_from_data(
    AbilityId::SKELETON_WALK,
    &data::CLINKZ_WIND_WALK,
);
pub const INFERNAL_SHRED: AbilityDef = ability_from_data(
    AbilityId::INFERNAL_SHRED,
    &data::CLINKZ_INFERNAL_SHRED,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::CLINKZ,
    key: "npc_dota_hero_clinkz",
    unit: &CLINKZ,
    abilities: &[
        AbilityId::STRAFE,
        AbilityId::SEARING_ARROWS,
        AbilityId::DEATH_PACT,
        AbilityId::BURNING_BARRAGE,
        AbilityId::BURNING_ARMY,
        AbilityId::SKELETON_WALK,
        AbilityId::INFERNAL_SHRED,
    ],
    innate: Some(AbilityId::INFERNAL_SHRED),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::CLINKZ_STRAFE.0, "modifier_clinkz_strafe", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::strafe),
    buff(EffectId::CLINKZ_DEATH_PACT.0, "modifier_clinkz_death_pact", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::CLINKZ_WIND_WALK.0, "modifier_clinkz_wind_walk", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wind_walk),
    debuff(EffectId::CLINKZ_INFERNAL_SHRED.0, "modifier_clinkz_infernal_shred_armor_piercing", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::CLINKZ_BURNING_BARRAGE.0, "modifier_clinkz_burning_barrage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::DISARMED)),
    buff(EffectId::CLINKZ_BURNING_ARMY.0, "modifier_clinkz_burning_army", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        STRAFE,
        SEARING_ARROWS,
        DEATH_PACT,
        BURNING_BARRAGE,
        BURNING_ARMY,
        SKELETON_WALK,
        INFERNAL_SHRED,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_CLINKZ,
    ability_data: data::ABILITY_ROWS,
};
