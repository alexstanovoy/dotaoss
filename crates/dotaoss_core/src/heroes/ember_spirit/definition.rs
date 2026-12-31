pub const EMBER_SPIRIT: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_EMBER_SPIRIT,
    300,
);
pub const SEARING_CHAINS: AbilityDef = ability_from_data(
    AbilityId::SEARING_CHAINS,
    &data::EMBER_SPIRIT_SEARING_CHAINS,
);
pub const SLEIGHT_OF_FIST: AbilityDef = ability_from_data(
    AbilityId::SLEIGHT_OF_FIST,
    &data::EMBER_SPIRIT_SLEIGHT_OF_FIST,
);
pub const FLAME_GUARD: AbilityDef = ability_from_data(
    AbilityId::FLAME_GUARD,
    &data::EMBER_SPIRIT_FLAME_GUARD,
);
pub const ACTIVATE_FIRE_REMNANT: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(
            AbilityId::ACTIVATE_FIRE_REMNANT,
            &data::EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT,
        )
        .with_hidden(false)
};
pub const IMMOLATION: AbilityDef = ability_from_data(
    AbilityId::IMMOLATION,
    &data::EMBER_SPIRIT_IMMOLATION,
);
pub const FIRE_REMNANT: AbilityDef = ability_from_data(
    AbilityId::FIRE_REMNANT,
    &data::EMBER_SPIRIT_FIRE_REMNANT,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SEARING_CHAINS,
    AbilityId::SLEIGHT_OF_FIST,
    AbilityId::FLAME_GUARD,
    AbilityId::ACTIVATE_FIRE_REMNANT,
    AbilityId::IMMOLATION,
    AbilityId::FIRE_REMNANT,
];
const ABILITIES: &[AbilityDef] = &[
    SEARING_CHAINS,
    SLEIGHT_OF_FIST,
    FLAME_GUARD,
    ACTIVATE_FIRE_REMNANT,
    IMMOLATION,
    FIRE_REMNANT,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::SEARING_CHAINS.0, "modifier_ember_spirit_searing_chains", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::ROOTED)),
    buff(EffectId::SLEIGHT_OF_FIST_CASTER.0, "modifier_ember_spirit_sleight_of_fist_caster", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::INVULNERABLE
                    .union(crate::State::PHASED)
                    .union(crate::State::DISARMED),
            ),),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::FLAME_GUARD.0, "modifier_ember_spirit_flame_guard", crate::EffectPolicy {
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
    buff(EffectId::FIRE_REMNANT_DASH.0, "modifier_ember_spirit_fire_remnant", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::INVULNERABLE
                    .union(crate::State::PHASED)
                    .union(crate::State::HIDDEN_BODY),
            ),),
    debuff(EffectId::IMMOLATION_DEBUFF.0, "modifier_ember_spirit_immolation_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::FIRE_REMNANT_TIMER.0, "modifier_ember_spirit_fire_remnant_timer", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::FLAME_GUARD_DEBUFF.0, "modifier_ember_spirit_flame_guard_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::EMBER_SPIRIT,
        key: data::NPC_DOTA_HERO_EMBER_SPIRIT.key,
        unit: &EMBER_SPIRIT,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::IMMOLATION),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_EMBER_SPIRIT,
    ability_data: data::ABILITY_ROWS,
};
