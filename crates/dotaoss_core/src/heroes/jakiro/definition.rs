pub const DUAL_BREATH_DATA: &AbilityData = &data::JAKIRO_DUAL_BREATH;
pub const ICE_PATH_DATA: &AbilityData = &data::JAKIRO_ICE_PATH;
pub const LIQUID_FIRE_DATA: &AbilityData = &data::JAKIRO_LIQUID_FIRE;
pub const LIQUID_ICE_DATA: &AbilityData = &data::JAKIRO_LIQUID_ICE;
pub const DOUBLE_TROUBLE_DATA: &AbilityData = &data::JAKIRO_DOUBLE_TROUBLE;
pub const MACROPYRE_DATA: &AbilityData = &data::JAKIRO_MACROPYRE;
pub const JAKIRO: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_JAKIRO, 500);
pub const DUAL_BREATH: AbilityDef = ability_from_data(
        AbilityId::DUAL_BREATH,
        &data::JAKIRO_DUAL_BREATH,
    )
    .with_cast_range(crate::CastRange::Value(
        &data::JAKIRO_DUAL_BREATH_V.ability_cast_range,
    ));
pub const ICE_PATH: AbilityDef = ability_from_data(
    AbilityId::ICE_PATH,
    &data::JAKIRO_ICE_PATH,
);
pub const LIQUID_FIRE: AbilityDef = ability_from_data(
        AbilityId::LIQUID_FIRE,
        &data::JAKIRO_LIQUID_FIRE,
    )
    .with_pierces(Pierces::No)
    .with_attack_windup();
pub const LIQUID_ICE: AbilityDef = ability_from_data(
        AbilityId::LIQUID_ICE,
        &data::JAKIRO_LIQUID_ICE,
    )
    .with_attack_windup();
pub const DOUBLE_TROUBLE: AbilityDef = ability_from_data(
    AbilityId::DOUBLE_TROUBLE,
    &data::JAKIRO_DOUBLE_TROUBLE,
);
pub const MACROPYRE: AbilityDef = ability_from_data(
    AbilityId::MACROPYRE,
    &data::JAKIRO_MACROPYRE,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::DUAL_BREATH,
    AbilityId::ICE_PATH,
    AbilityId::LIQUID_FIRE,
    AbilityId::LIQUID_ICE,
    AbilityId::DOUBLE_TROUBLE,
    AbilityId::MACROPYRE,
];
const ABILITIES: &[AbilityDef] = &[
    DUAL_BREATH,
    ICE_PATH,
    LIQUID_FIRE,
    LIQUID_ICE,
    DOUBLE_TROUBLE,
    MACROPYRE,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::DUAL_BREATH_SLOW.0, "modifier_jakiro_dual_breath_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::dual_breath_slow),
    dispellable_debuff(EffectId::DUAL_BREATH_BURN.0, "modifier_jakiro_dual_breath_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateNoFinal,
}),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::ICE_PATH_STUN.0, "modifier_jakiro_ice_path_stun", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(crate::State::STUNNED)),
    dispellable_debuff(EffectId::LIQUID_FIRE_BURN.0, "modifier_jakiro_liquid_fire_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::liquid_fire_burn),
    dispellable_debuff(EffectId::LIQUID_ICE_DEBUFF.0, "modifier_jakiro_liquid_ice_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::liquid_ice_debuff),
    debuff(EffectId::MACROPYRE_BURN.0, "modifier_jakiro_macropyre_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::MACROPYRE_ICE_SLOW.0, "modifier_jakiro_macropyre_ice_edge_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::macropyre_ice_slow),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::JAKIRO,
        key: data::NPC_DOTA_HERO_JAKIRO.key,
        unit: &JAKIRO,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::DOUBLE_TROUBLE),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_JAKIRO,
    ability_data: data::ABILITY_ROWS,
};
