pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[SHADOW_STRIKE, QOP_BLINK, SCREAM_OF_PAIN, SONIC_WAVE, SUCCUBUS],
    effects: &[
        dispellable_debuff(153, "modifier_queenofpain_shadow_strike", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shadow_strike),
        EffectDef {
    dispellable: false,
    ..debuff(154, "modifier_queenofpain_sonic_wave_damage", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
})
},
        EffectDef {
    dispellable: false,
    ..debuff(155, "modifier_queenofpain_sonic_wave_knockback", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(crate::State::PHASED)),
        EffectDef {
    kept_through_death: true,
    ..hidden(156, "modifier_queenofpain_succubus", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
],
    data: &data::NPC_DOTA_HERO_QUEENOFPAIN,
    ability_data: data::ABILITY_ROWS,
};
