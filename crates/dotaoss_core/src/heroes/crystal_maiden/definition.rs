pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        CRYSTAL_NOVA,
        FROSTBITE,
        BRILLIANCE_AURA,
        CRYSTAL_CLONE,
        GLACIAL_GUARD,
        FREEZING_FIELD,
        FREEZING_FIELD_STOP,
    ],
    effects: &[
        EffectDef {
    dispellable: true,
    ..debuff(300, "modifier_crystal_maiden_crystal_nova", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::crystal_nova),
        EffectDef {
    dispellable: true,
    ..buff(301, "modifier_crystal_maiden_crystal_nova_barrier", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
        EffectDef {
    dispellable: true,
    states: crate::StateRow::always(
                crate::State::ROOTED.union(crate::State::DISARMED),
            ),
    ..debuff(302, "modifier_crystal_maiden_frostbite", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
        buff(303, "modifier_crystal_maiden_brilliance_aura_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::brilliance_aura_effect),
        buff(304, "modifier_crystal_maiden_freezing_field", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::freezing_field),
        EffectDef {
    dispellable: true,
    ..debuff(305, "modifier_crystal_maiden_freezing_field_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::freezing_field_slow),
        buff(306, "modifier_crystal_maiden_crystal_clone_statue", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
],
    data: &data::NPC_DOTA_HERO_CRYSTAL_MAIDEN,
    ability_data: data::ABILITY_ROWS,
};
