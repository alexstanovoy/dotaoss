pub const FACELESS_VOID: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_FACELESS_VOID,
    560,
);
pub const BACKTRACK_TALENT: &str = "special_bonus_unique_faceless_void_4";
pub const BACKTRACK_ABILITY: AbilityId = AbilityId::TIME_WALK;
pub const TIME_WALK: AbilityDef = ability_from_data(
    AbilityId::TIME_WALK,
    &data::FACELESS_VOID_TIME_WALK,
);
pub const TIME_DILATION: AbilityDef = ability_from_data(
    AbilityId::TIME_DILATION,
    &data::FACELESS_VOID_TIME_DILATION,
);
pub const TIME_LOCK: AbilityDef = ability_from_data(
    AbilityId::TIME_LOCK,
    &data::FACELESS_VOID_TIME_LOCK,
);
pub const TIME_WALK_REVERSE: AbilityDef = ability_from_data(
        AbilityId::TIME_WALK_REVERSE,
        &data::FACELESS_VOID_TIME_WALK_REVERSE,
    )
    .with_hidden(false)
    .with_scepter(true);
pub const DISTORTION_FIELD: AbilityDef = ability_from_data(
    AbilityId::DISTORTION_FIELD,
    &data::FACELESS_VOID_DISTORTION_FIELD,
);
pub const CHRONOSPHERE: AbilityDef = ability_from_data(
    AbilityId::CHRONOSPHERE,
    &data::FACELESS_VOID_CHRONOSPHERE,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::FACELESS_VOID,
    key: "npc_dota_hero_faceless_void",
    unit: &FACELESS_VOID,
    abilities: &[
        AbilityId::TIME_WALK,
        AbilityId::TIME_DILATION,
        AbilityId::TIME_LOCK,
        AbilityId::TIME_WALK_REVERSE,
        AbilityId::DISTORTION_FIELD,
        AbilityId::CHRONOSPHERE,
    ],
    innate: Some(AbilityId::DISTORTION_FIELD),
    talents: None,
};
const ABILITIES: &[AbilityDef] = &[
    TIME_WALK,
    TIME_DILATION,
    TIME_LOCK,
    TIME_WALK_REVERSE,
    DISTORTION_FIELD,
    CHRONOSPHERE,
];
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::TIME_WALK.0, "modifier_faceless_void_time_walk", crate::EffectPolicy {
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
                    .union(crate::State::MAGIC_IMMUNE)
                    .union(crate::State::PHASED),
            ),),
    buff(EffectId::TIME_WALK_REVERSE_READY.0, "modifier_faceless_void_time_walk_shardbuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::TIME_DILATION_SLOW.0, "modifier_faceless_void_time_dilation_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::time_dilation_slow),
    fleeting(EffectId::TIME_DILATION_SELFBUFF.0, "modifier_faceless_void_time_dilation_selfbuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::time_dilation_selfbuff),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::TIME_LOCK_FREEZE.0, "modifier_faceless_void_timelock_freeze", crate::EffectPolicy {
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
    debuff(EffectId::CHRONOSPHERE_FREEZE.0, "modifier_faceless_void_chronosphere_freeze", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::STUNNED)),
    buff(EffectId::CHRONOSPHERE_SELFBUFF.0, "modifier_faceless_void_chronosphere_selfbuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::chronosphere_selfbuff).with_states(crate::StateRow::always(crate::State::PHASED)),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_FACELESS_VOID,
    ability_data: data::ABILITY_ROWS,
};
