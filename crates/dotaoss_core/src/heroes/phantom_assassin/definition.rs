pub const D_DAGGER: &AbilityData = &data::PHANTOM_ASSASSIN_STIFLING_DAGGER;
pub const D_STRIKE: &AbilityData = &data::PHANTOM_ASSASSIN_PHANTOM_STRIKE;
pub const D_BLUR: &AbilityData = &data::PHANTOM_ASSASSIN_BLUR;
pub const D_FAN: &AbilityData = &data::PHANTOM_ASSASSIN_FAN_OF_KNIVES;
pub const D_IMMAT: &AbilityData = &data::PHANTOM_ASSASSIN_IMMATERIAL;
pub const D_COUP: &AbilityData = &data::PHANTOM_ASSASSIN_COUP_DE_GRACE;
pub const PHANTOM_ASSASSIN: UnitDef = unit_from_hero_data(&DATA, 700);
pub const STIFLING_DAGGER: AbilityDef = ability_from_data(
        AbilityId::STIFLING_DAGGER,
        D_DAGGER,
    )
    .with_pierces(Pierces::Yes)
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::EddaLevels(D_DAGGER.cast_range));
pub const PHANTOM_STRIKE: AbilityDef = ability_from_data(
        AbilityId::PHANTOM_STRIKE,
        D_STRIKE,
    )
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_block(BlockTiming::Cast)
    .with_cast_range(
        CastRange::Value(&data::PHANTOM_ASSASSIN_PHANTOM_STRIKE_V.ability_cast_range),
    );
pub const BLUR: AbilityDef = ability_from_data(AbilityId::BLUR, D_BLUR).with_range(0);
pub const FAN_OF_KNIVES: AbilityDef = ability_from_data(AbilityId::FAN_OF_KNIVES, D_FAN)
    .with_hidden(false)
    .with_scepter(true);
pub const IMMATERIAL: AbilityDef = ability_from_data(AbilityId::IMMATERIAL, D_IMMAT);
pub const COUP_DE_GRACE: AbilityDef = ability_from_data(
    AbilityId::COUP_DE_GRACE,
    D_COUP,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PHANTOM_ASSASSIN,
    key: DATA.key,
    unit: &PHANTOM_ASSASSIN,
    abilities: &[
        AbilityId::STIFLING_DAGGER,
        AbilityId::PHANTOM_STRIKE,
        AbilityId::IMMATERIAL,
        AbilityId::COUP_DE_GRACE,
        AbilityId::BLUR,
        AbilityId::FAN_OF_KNIVES,
    ],
    innate: Some(AbilityId::BLUR),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::STIFLING_DAGGER_SLOW.0, "modifier_phantom_assassin_stiflingdagger", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::HeldOff,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::stifling_dagger_slow),
    fleeting(EffectId::PHANTOM_STRIKE.0, "modifier_phantom_assassin_phantom_strike", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::phantom_strike),
    buff(EffectId::BLUR_ACTIVE.0, "modifier_phantom_assassin_blur_active", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::blur_active),
    buff(EffectId::BLURRED.0, "modifier_phantom_assassin_blurred", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::FAN_OF_KNIVES.0, "modifier_phantom_assassin_fan_of_knives", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::MARK_OF_DEATH.0, "modifier_phantom_assassin_mark_of_death", crate::EffectPolicy {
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
        STIFLING_DAGGER,
        PHANTOM_STRIKE,
        BLUR,
        FAN_OF_KNIVES,
        IMMATERIAL,
        COUP_DE_GRACE,
    ],
    effects: EFFECTS,
    data: &DATA,
    ability_data: data::ABILITY_ROWS,
};
