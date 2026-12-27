use crate::{State, StateRow};
pub const NYX_ASSASSIN: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_NYX_ASSASSIN,
    540,
);
pub const NYX_IMPALE: AbilityDef = ability_from_data(
    AbilityId::NYX_IMPALE,
    &data::NYX_ASSASSIN_IMPALE,
);
pub const MIND_FLARE: AbilityDef = ability_from_data(
        AbilityId::MIND_FLARE,
        &data::NYX_ASSASSIN_JOLT,
    )
    .with_block(BlockTiming::Cast);
pub const SPIKED_CARAPACE: AbilityDef = ability_from_data(
    AbilityId::SPIKED_CARAPACE,
    &data::NYX_ASSASSIN_SPIKED_CARAPACE,
);
pub const BURROW: AbilityDef = ability_from_data(
        AbilityId::BURROW,
        &data::NYX_ASSASSIN_BURROW,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const UNBURROW: AbilityDef = ability_from_data(
        AbilityId::UNBURROW,
        &data::NYX_ASSASSIN_UNBURROW,
    )
    .with_scepter(true)
    .with_hidden(false)
    .with_bar(crate::BarRule::InParentButton);
pub const VENDETTA: AbilityDef = ability_from_data(
    AbilityId::VENDETTA,
    &data::NYX_ASSASSIN_VENDETTA,
);
pub const SCARAB_METABOLISM: AbilityDef = ability_from_data(
    AbilityId::SCARAB_METABOLISM,
    &data::NYX_ASSASSIN_SCARAB_METABOLISM,
);
pub const ABILITIES: &[AbilityDef] = &[
    NYX_IMPALE,
    MIND_FLARE,
    SPIKED_CARAPACE,
    BURROW,
    UNBURROW,
    VENDETTA,
    SCARAB_METABOLISM,
];
pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::NYX_IMPALE.0, "modifier_nyx_assassin_impale", crate::EffectPolicy {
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
    buff(EffectId::NYX_SPIKED_CARAPACE.0, "modifier_nyx_assassin_spiked_carapace", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::NYX_BURROW.0, "modifier_nyx_assassin_burrow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::burrow).with_states(StateRow::always(
                State::ROOTED.union(State::DISARMED).union(State::INVISIBLE),
            ),),
    buff(EffectId::NYX_VENDETTA.0, "modifier_nyx_assassin_vendetta", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::vendetta).with_states(StateRow::always(State::INVISIBLE.union(State::PHASED))),
    buff(EffectId::NYX_VENDETTA_FAST.0, "modifier_nyx_assassin_vendetta_fast", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::vendetta_fast),
    debuff(EffectId::NYX_VENDETTA_BREAK.0, "modifier_nyx_assassin_vendetta_break", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::BROKEN)),
    buff(EffectId::NYX_SCARAB_METABOLISM.0, "modifier_nyx_assassin_scarab_metabolism", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::NYX_ASSASSIN,
    key: "npc_dota_hero_nyx_assassin",
    unit: &NYX_ASSASSIN,
    abilities: &[
        AbilityId::NYX_IMPALE,
        AbilityId::MIND_FLARE,
        AbilityId::SPIKED_CARAPACE,
        AbilityId::BURROW,
        AbilityId::UNBURROW,
        AbilityId::VENDETTA,
        AbilityId::SCARAB_METABOLISM,
    ],
    innate: Some(AbilityId::SCARAB_METABOLISM),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_NYX_ASSASSIN,
    ability_data: data::ABILITY_ROWS,
};
