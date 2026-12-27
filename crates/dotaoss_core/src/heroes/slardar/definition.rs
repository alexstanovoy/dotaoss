pub const GUARDIAN_SPRINT_DATA: &AbilityData = &data::SLARDAR_SPRINT;
pub const SLITHEREEN_CRUSH_DATA: &AbilityData = &data::SLARDAR_SLITHEREEN_CRUSH;
pub const BASH_OF_THE_DEEP_DATA: &AbilityData = &data::SLARDAR_BASH;
pub const SEABORN_SENTINEL_DATA: &AbilityData = &data::SLARDAR_SEABORN_SENTINEL;
pub const CORROSIVE_HAZE_DATA: &AbilityData = &data::SLARDAR_AMPLIFY_DAMAGE;
pub const SLARDAR: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SLARDAR, 640);
pub const GUARDIAN_SPRINT: AbilityDef = ability_from_data(
    AbilityId::GUARDIAN_SPRINT,
    &data::SLARDAR_SPRINT,
);
pub const SLITHEREEN_CRUSH: AbilityDef = ability_from_data(
    AbilityId::SLITHEREEN_CRUSH,
    &data::SLARDAR_SLITHEREEN_CRUSH,
);
pub const BASH_OF_THE_DEEP: AbilityDef = ability_from_data(
    AbilityId::BASH_OF_THE_DEEP,
    &data::SLARDAR_BASH,
);
pub const SEABORN_SENTINEL: AbilityDef = ability_from_data(
    AbilityId::SEABORN_SENTINEL,
    &data::SLARDAR_SEABORN_SENTINEL,
);
pub const CORROSIVE_HAZE: AbilityDef = ability_from_data(
        AbilityId::CORROSIVE_HAZE,
        &data::SLARDAR_AMPLIFY_DAMAGE,
    )
    .with_block(BlockTiming::Cast);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::GUARDIAN_SPRINT,
    AbilityId::SLITHEREEN_CRUSH,
    AbilityId::BASH_OF_THE_DEEP,
    AbilityId::SEABORN_SENTINEL,
    AbilityId::CORROSIVE_HAZE,
];
const ABILITIES: &[AbilityDef] = &[
    GUARDIAN_SPRINT,
    SLITHEREEN_CRUSH,
    BASH_OF_THE_DEEP,
    SEABORN_SENTINEL,
    CORROSIVE_HAZE,
];
const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::SLARDAR_SPRINT.0, "modifier_slardar_sprint", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::guardian_sprint),
    dispellable_debuff(EffectId::SLITHEREEN_CRUSH_SLOW.0, "modifier_slithereen_crush", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::slithereen_crush_slow),
    buff(EffectId::SLARDAR_BASH_COUNTER.0, "modifier_slardar_bash_active", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SLARDAR_SEABORN_SENTINEL_RIVER.0, "modifier_slardar_seaborn_sentinel_river", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::seaborn_sentinel_river),
    dispellable_debuff(EffectId::SLARDAR_AMPLIFY_DAMAGE.0, "modifier_slardar_amplify_damage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(200, true).with_stat(stats::corrosive_haze),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::SLARDAR,
        key: data::NPC_DOTA_HERO_SLARDAR.key,
        unit: &SLARDAR,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::SEABORN_SENTINEL),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SLARDAR,
    ability_data: data::ABILITY_ROWS,
};
