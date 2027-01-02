pub const WEAVER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_WEAVER, 500);
/// Swarm beetle summon (`npc_dota_weaver_swarm`) latching onto an enemy unit (destroyable by
/// fixed hero/creep attacks).
pub const SWARM_BEETLE_UNIT: UnitDef = crate::unit_data::WEAVER_SWARM_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_max_hp(data::WEAVER_THE_SWARM_V.destroy_attacks.first().int() * 2)
    .with_no_attack()
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_hit_count(Some(HitCount::pips(false)))
    .with_takes_orders(false);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WEAVER,
    key: data::NPC_DOTA_HERO_WEAVER.key,
    unit: &WEAVER,
    abilities: &[
        AbilityId::THE_SWARM,
        AbilityId::SHUKUCHI,
        AbilityId::GEMINATE_ATTACK,
        AbilityId::TIME_LAPSE_ALLY,
        AbilityId::TIME_LAPSE,
        AbilityId::THREADS_OF_FATE,
    ],
    innate: Some(AbilityId::THREADS_OF_FATE),
    talents: None,
};
pub const THE_SWARM: AbilityDef = ability_from_data(
    AbilityId::THE_SWARM,
    &data::WEAVER_THE_SWARM,
);
pub const SHUKUCHI: AbilityDef = ability_from_data(
        AbilityId::SHUKUCHI,
        &data::WEAVER_SHUKUCHI,
    )
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const GEMINATE_ATTACK: AbilityDef = ability_from_data(
        AbilityId::GEMINATE_ATTACK,
        &data::WEAVER_GEMINATE_ATTACK,
    )
    .with_attack_windup();
pub const TIME_LAPSE_ALLY: AbilityDef = ability_from_data(
        AbilityId::TIME_LAPSE_ALLY,
        &data::WEAVER_TIME_LAPSE_ALLY,
    )
    .with_scepter(true)
    .with_hidden(false)
    .with_ultimate(true)
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const TIME_LAPSE: AbilityDef = ability_from_data(
    AbilityId::TIME_LAPSE,
    &data::WEAVER_TIME_LAPSE,
);
pub const THREADS_OF_FATE: AbilityDef = ability_from_data(
    AbilityId::THREADS_OF_FATE,
    &data::WEAVER_THREADS_OF_FATE,
);
pub const ABILITIES: &[AbilityDef] = &[
    THE_SWARM,
    SHUKUCHI,
    GEMINATE_ATTACK,
    TIME_LAPSE_ALLY,
    TIME_LAPSE,
    THREADS_OF_FATE,
];
pub const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::WEAVER_SWARM_DEBUFF.0, "modifier_weaver_swarm_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::swarm_debuff),
    buff(EffectId::WEAVER_SHUKUCHI.0, "modifier_weaver_shukuchi", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shukuchi),
    dispellable_debuff(EffectId::SHUKUCHI_GEMINATE_MARK.0, "modifier_shukuchi_geminate_attack_mark", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::THREADS_OF_FATE_ESTABLISHED.0, "modifier_weaver_threads_of_fate_established", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::SHUKUCHI_SLOW.0, "modifier_shukuchi_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shukuchi_slow),
    buff(EffectId::WEAVER_THREADS_OF_FATE.0, "modifier_weaver_threads_of_fate", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WEAVER,
    ability_data: data::ABILITY_ROWS,
};
