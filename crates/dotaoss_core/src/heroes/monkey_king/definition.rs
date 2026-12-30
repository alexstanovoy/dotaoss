use crate::{State, StateRow};
pub const MONKEY_KING: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_MONKEY_KING,
    450,
);
pub const BOUNDLESS_STRIKE: AbilityDef = ability_from_data(
        AbilityId::BOUNDLESS_STRIKE,
        &data::MONKEY_KING_BOUNDLESS_STRIKE,
    )
    .with_behavior_flags(crate::Behavior::ALT_CASTABLE);
pub const TREE_DANCE: AbilityDef = ability_from_data(
    AbilityId::TREE_DANCE,
    &data::MONKEY_KING_TREE_DANCE,
);
pub const PRIMAL_SPRING: AbilityDef = ability_from_data(
        AbilityId::PRIMAL_SPRING,
        &data::MONKEY_KING_PRIMAL_SPRING,
    )
    .with_hidden(false);
pub const PRIMAL_SPRING_EARLY: AbilityDef = ability_from_data(
        AbilityId::PRIMAL_SPRING_EARLY,
        &data::MONKEY_KING_PRIMAL_SPRING_EARLY,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const JINGU_MASTERY: AbilityDef = ability_from_data(
    AbilityId::JINGU_MASTERY,
    &data::MONKEY_KING_JINGU_MASTERY,
);
pub const MISCHIEF: AbilityDef = ability_from_data(
        AbilityId::MISCHIEF,
        &data::MONKEY_KING_MISCHIEF,
    )
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const UNTRANSFORM: AbilityDef = ability_from_data(
        AbilityId::UNTRANSFORM,
        &data::MONKEY_KING_UNTRANSFORM,
    )
    .with_hidden(false)
    .with_granted_at(1)
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const WUKONGS_COMMAND: AbilityDef = ability_from_data(
        AbilityId::WUKONGS_COMMAND,
        &data::MONKEY_KING_WUKONGS_COMMAND,
    )
    .with_cast_range(CastRange::Value(&data::MONKEY_KING_WUKONGS_COMMAND_V.cast_range));
pub const TRANSFIGURATION: AbilityDef = ability_from_data(
        AbilityId::TRANSFIGURATION,
        &data::MONKEY_KING_TRANSFIGURATION,
    )
    .with_hidden(false);
pub const ABILITIES: &[AbilityDef] = &[
    BOUNDLESS_STRIKE,
    TREE_DANCE,
    PRIMAL_SPRING,
    PRIMAL_SPRING_EARLY,
    JINGU_MASTERY,
    MISCHIEF,
    UNTRANSFORM,
    WUKONGS_COMMAND,
    TRANSFIGURATION,
];
pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::BOUNDLESS_STRIKE_STUN.0, "modifier_monkey_king_boundless_strike_stun", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(StateRow::always(State::STUNNED)),
    buff(EffectId::TREE_DANCE_PERCH.0, "modifier_monkey_king_bounce_perch", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                State::FLYING_MOVEMENT
                    .union(State::FLYING_VISION)
                    .union(State::PHASED)
                    .union(State::DISARMED),
            ),),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::TREE_DANCE_UNPERCHED_STUN.0, "modifier_monkey_king_unperched_stunned", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(StateRow::always(State::STUNNED)),
    dispellable_debuff(EffectId::PRIMAL_SPRING_SLOW.0, "modifier_monkey_king_spring_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::primal_spring_slow),
    debuff(EffectId::JINGU_MASTERY_COUNTER.0, "modifier_monkey_king_quadruple_tap_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::JINGU_MASTERY_BUFF.0, "modifier_monkey_king_quadruple_tap_bonuses", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::jingu_mastery_buff),
    buff(EffectId::MISCHIEF_TRANSFORM.0, "modifier_monkey_king_transform", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::mischief_transform),
    buff(EffectId::WUKONGS_COMMAND_BUFF.0, "modifier_monkey_king_fur_army_bonus_damage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wukongs_command_buff),
    buff(EffectId::WUKONGS_COMMAND_SOLDIER.0, "modifier_monkey_king_fur_army_soldier", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                State::INVULNERABLE
                    .union(State::DISARMED)
                    .union(State::SILENCED)
                    .union(State::MUTED)
                    .union(State::ROOTED),
            ),),
    buff(EffectId::TRANSFIGURATION_HIDDEN.0, "modifier_monkey_king_transfiguration_hidden", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                State::INVULNERABLE
                    .union(State::DISARMED)
                    .union(State::SILENCED)
                    .union(State::MUTED)
                    .union(State::ROOTED),
            ),),
];
/// Dota 7.42a: a soldier of Wukong's Command that has taken its place starts its first swing about
/// 11 ticks later.
pub const SOLDIER_READY_TIME: crate::Ms = crate::Ms(350);
/// Dota 7.42a: the soldiers of the second and the third ring stand this far inside its radius.
pub const OUTER_RING_INSET: i32 = 25;
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::MONKEY_KING,
    key: "npc_dota_hero_monkey_king",
    unit: &MONKEY_KING,
    abilities: &[
        AbilityId::BOUNDLESS_STRIKE,
        AbilityId::TREE_DANCE,
        AbilityId::PRIMAL_SPRING,
        AbilityId::JINGU_MASTERY,
        AbilityId::MISCHIEF,
        AbilityId::WUKONGS_COMMAND,
        AbilityId::PRIMAL_SPRING_EARLY,
        AbilityId::UNTRANSFORM,
    ],
    innate: Some(AbilityId::MISCHIEF),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MONKEY_KING,
    ability_data: data::ABILITY_ROWS,
};
