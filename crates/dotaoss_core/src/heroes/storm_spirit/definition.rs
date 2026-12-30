use crate::{State, StateRow};
const BALL_LIGHTNING_GLOBAL_RANGE: i32 = 25_000;
pub const STORM_SPIRIT: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_STORM_SPIRIT,
    600,
);
/// How much farther than its caster attacks an Overload attack bounces.
pub const OVERLOAD_BOUNCE_RANGE_BONUS: i32 = 200;
pub const STATIC_REMNANT: AbilityDef = ability_from_data(
        AbilityId::STATIC_REMNANT,
        &data::STORM_SPIRIT_STATIC_REMNANT,
    )
    .with_aim(Aim::Point)
    .with_behavior_flags(crate::Behavior::NO_TARGET);
pub const ELECTRIC_VORTEX: AbilityDef = ability_from_data(
        AbilityId::ELECTRIC_VORTEX,
        &data::STORM_SPIRIT_ELECTRIC_VORTEX,
    )
    .with_block(BlockTiming::Cast);
pub const OVERLOAD: AbilityDef = ability_from_data(
    AbilityId::OVERLOAD,
    &data::STORM_SPIRIT_OVERLOAD,
);
pub const BALL_LIGHTNING: AbilityDef = ability_from_data(
        AbilityId::BALL_LIGHTNING,
        &data::STORM_SPIRIT_BALL_LIGHTNING,
    )
    .with_range(BALL_LIGHTNING_GLOBAL_RANGE);
pub const GALVANIZED: AbilityDef = ability_from_data(
    AbilityId::GALVANIZED,
    &data::STORM_SPIRIT_GALVANIZED,
);
pub const ABILITIES: &[AbilityDef] = &[
    STATIC_REMNANT,
    ELECTRIC_VORTEX,
    OVERLOAD,
    BALL_LIGHTNING,
    GALVANIZED,
];
pub const EFFECTS: &[EffectDef] = &[
    gathered(EffectId::GALVANIZED.0, "modifier_storm_spirit_galvanized", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::galvanized),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::ELECTRIC_VORTEX_PULL.0, "modifier_storm_spirit_electric_vortex_pull", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(StateRow::always(State::STUNNED.union(State::PHASED))),
    fleeting(EffectId::OVERLOAD.0, "modifier_storm_spirit_overload", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::OVERLOAD_DEBUFF.0, "modifier_storm_spirit_overload_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::overload_debuff),
    fleeting(EffectId::ELECTRIC_RAVE.0, "modifier_storm_spirit_electric_rave", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::electric_rave),
    buff(EffectId::BALL_LIGHTNING.0, "modifier_storm_spirit_ball_lightning", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::INVULNERABLE.union(State::HIDDEN_BODY))),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::STORM_SPIRIT,
    key: "npc_dota_hero_storm_spirit",
    unit: &STORM_SPIRIT,
    abilities: &[
        AbilityId::STATIC_REMNANT,
        AbilityId::ELECTRIC_VORTEX,
        AbilityId::OVERLOAD,
        AbilityId::BALL_LIGHTNING,
        AbilityId::GALVANIZED,
    ],
    innate: Some(AbilityId::GALVANIZED),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_STORM_SPIRIT,
    ability_data: data::ABILITY_ROWS,
};
