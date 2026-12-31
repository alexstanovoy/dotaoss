pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        PARALYZING_CASK,
        VOODOO_RESTORATION,
        MALEDICT,
        VOODOO_SWITCHEROO,
        GRIS_GRIS,
        DEATH_WARD,
    ],
    effects: &[
        buff(166, "modifier_voodoo_restoration_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
        buff(167, "modifier_voodoo_restoration_heal", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
        debuff(168, "modifier_maledict", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
        buff(dotaoss_proto::EffectId::VOODOO_SWITCHEROO.0, "modifier_witch_doctor_voodoo_switcheroo", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                    crate::State::STUNNED
                        .union(crate::State::INVULNERABLE)
                        .union(crate::State::PHASED)
                        .union(crate::State::OUT_OF_GAME)
                        .union(crate::State::HIDDEN_BODY)
                        .union(crate::State::CONCEALED)
                        .union(crate::State::TRUESIGHT_IMMUNE),
                ),),
        EffectDef {
    kept_through_death: true,
    ..buff(170, "modifier_item_grisgris_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
],
    data: &data::NPC_DOTA_HERO_WITCH_DOCTOR,
    ability_data: data::ABILITY_ROWS,
};
