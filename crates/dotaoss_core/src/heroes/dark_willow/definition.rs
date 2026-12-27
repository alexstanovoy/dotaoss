pub const DARK_WILLOW: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_DARK_WILLOW,
    500,
);
pub const BRAMBLE_MAZE: AbilityDef = ability_from_data(
        AbilityId::BRAMBLE_MAZE,
        &data::DARK_WILLOW_BRAMBLE_MAZE,
    )
    .with_cast_range(CastRange::Levels(data::DARK_WILLOW_BRAMBLE_MAZE.cast_range));
pub const SHADOW_REALM: AbilityDef = ability_from_data(
    AbilityId::SHADOW_REALM,
    &data::DARK_WILLOW_SHADOW_REALM,
);
pub const CURSED_CROWN: AbilityDef = ability_from_data(
        AbilityId::CURSED_CROWN,
        &data::DARK_WILLOW_CURSED_CROWN,
    )
    .with_block(BlockTiming::Cast);
pub const BEDLAM: AbilityDef = ability_from_data(
    AbilityId::BEDLAM,
    &data::DARK_WILLOW_BEDLAM,
);
pub const PIXIE_DUST: AbilityDef = ability_from_data(
    AbilityId::PIXIE_DUST,
    &data::DARK_WILLOW_PIXIE_DUST,
);
pub const TERRORIZE: AbilityDef = ability_from_data(
    AbilityId::TERRORIZE,
    &data::DARK_WILLOW_TERRORIZE,
);
pub const ABILITIES: &[AbilityDef] = &[
    BRAMBLE_MAZE,
    SHADOW_REALM,
    CURSED_CROWN,
    BEDLAM,
    PIXIE_DUST,
    TERRORIZE,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::BRAMBLE_MAZE_ROOT.0, "modifier_dark_willow_bramble_maze", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(0, true).with_states(crate::StateRow::always(crate::State::ROOTED)),
    buff(EffectId::SHADOW_REALM_BUFF.0, "modifier_dark_willow_shadow_realm_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shadow_realm_buff).with_states(crate::StateRow::always(crate::State::UNTARGETABLE)),
    dispellable_debuff(EffectId::CURSED_CROWN.0, "modifier_dark_willow_cursed_crown", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::DARK_WILLOW_BEDLAM.0, "modifier_dark_willow_bedlam", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::DARK_WILLOW_FEAR.0, "modifier_dark_willow_debuff_fear", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(1, false).with_states(crate::StateRow::always(crate::State::FEARED)),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::DARK_WILLOW,
    key: data::NPC_DOTA_HERO_DARK_WILLOW.key,
    unit: &DARK_WILLOW,
    abilities: &[
        AbilityId::BRAMBLE_MAZE,
        AbilityId::SHADOW_REALM,
        AbilityId::CURSED_CROWN,
        AbilityId::BEDLAM,
        AbilityId::PIXIE_DUST,
        AbilityId::TERRORIZE,
    ],
    innate: Some(AbilityId::PIXIE_DUST),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DARK_WILLOW,
    ability_data: data::ABILITY_ROWS,
};
