pub const SAND_KING: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SAND_KING, 470);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SAND_KING,
    key: "npc_dota_hero_sand_king",
    unit: &SAND_KING,
    abilities: &[
        AbilityId::BURROWSTRIKE,
        AbilityId::SAND_STORM,
        AbilityId::SCORPION_STRIKE,
        AbilityId::EPICENTER,
        AbilityId::CAUSTIC_FINALE,
    ],
    innate: Some(AbilityId::CAUSTIC_FINALE),
    talents: None,
};
pub const BURROWSTRIKE: AbilityDef = ability_from_data(
        AbilityId::BURROWSTRIKE,
        &data::SANDKING_BURROWSTRIKE,
    )
    .with_cast_range(
        CastRange::Value(&data::SANDKING_BURROWSTRIKE_V.ability_cast_range),
    );
pub const SAND_STORM: AbilityDef = ability_from_data(
    AbilityId::SAND_STORM,
    &data::SANDKING_SAND_STORM,
);
pub const SCORPION_STRIKE: AbilityDef = ability_from_data(
    AbilityId::SCORPION_STRIKE,
    &data::SANDKING_SCORPION_STRIKE,
);
pub const EPICENTER: AbilityDef = ability_from_data(
    AbilityId::EPICENTER,
    &data::SANDKING_EPICENTER,
);
pub const CAUSTIC_FINALE: AbilityDef = ability_from_data(
    AbilityId::CAUSTIC_FINALE,
    &data::SANDKING_CAUSTIC_FINALE,
);
pub const ABILITIES: &[AbilityDef] = &[
    BURROWSTRIKE,
    SAND_STORM,
    SCORPION_STRIKE,
    EPICENTER,
    CAUSTIC_FINALE,
];
pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::BURROWSTRIKE_STUN.0, "modifier_sandking_impale", crate::EffectPolicy {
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
    buff(EffectId::SAND_STORM.0, "modifier_sandking_sand_storm", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::NONE.after_fade(crate::State::INVISIBLE)),
    dispellable_debuff(EffectId::SAND_STORM_SLOW.0, "modifier_sandking_sand_storm_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::sand_storm_slow),
    dispellable_debuff(EffectId::SCORPION_STRIKE_SLOW.0, "modifier_sand_king_scorpion_strike_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::scorpion_strike_slow),
    dispellable_debuff(EffectId::CAUSTIC_FINALE_ORB.0, "modifier_sand_king_caustic_finale_orb", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::EPICENTER.0, "modifier_sand_king_epicenter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::EPICENTER_SLOW.0, "modifier_sand_king_epicenter_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::epicenter_slow),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SAND_KING,
    ability_data: data::ABILITY_ROWS,
};
