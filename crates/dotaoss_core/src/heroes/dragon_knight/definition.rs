pub const DRAGON_KNIGHT: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_DRAGON_KNIGHT,
    500,
);
/// How many beats of Fireball's burn whoever steps into it takes at once, before the first interval
/// has run. The script has no value for it (Dota 7.42a, build 7029).
pub const FIREBALL_ENTRY_BEATS: i32 = 2;
pub const BREATHE_FIRE: AbilityDef = ability_from_data(
    AbilityId::BREATHE_FIRE,
    &data::DRAGON_KNIGHT_BREATHE_FIRE,
);
pub const DRAGON_TAIL: AbilityDef = ability_from_data(
        AbilityId::DRAGON_TAIL,
        &data::DRAGON_KNIGHT_DRAGON_TAIL,
    )
    .with_block(BlockTiming::Impact);
pub const WYRMS_WRATH: AbilityDef = ability_from_data(
    AbilityId::WYRMS_WRATH,
    &data::DRAGON_KNIGHT_WYRMS_WRATH,
);
pub const FIREBALL: AbilityDef = ability_from_data(
        AbilityId::FIREBALL,
        &data::DRAGON_KNIGHT_FIREBALL,
    )
    .with_shard(true)
    .with_hidden(false);
pub const DRAGON_BLOOD: AbilityDef = ability_from_data(
        AbilityId::DRAGON_BLOOD,
        &data::DRAGON_KNIGHT_DRAGON_BLOOD,
    )
    .with_max_level(1)
    .with_granted_at(1);
pub const ELDER_DRAGON_FORM: AbilityDef = ability_from_data(
    AbilityId::ELDER_DRAGON_FORM,
    &data::DRAGON_KNIGHT_ELDER_DRAGON_FORM,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::DRAGON_KNIGHT,
    key: "npc_dota_hero_dragon_knight",
    unit: &DRAGON_KNIGHT,
    abilities: &[
        AbilityId::BREATHE_FIRE,
        AbilityId::DRAGON_TAIL,
        AbilityId::WYRMS_WRATH,
        AbilityId::FIREBALL,
        AbilityId::DRAGON_BLOOD,
        AbilityId::ELDER_DRAGON_FORM,
    ],
    innate: Some(AbilityId::DRAGON_BLOOD),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::BREATHE_FIRE_REDUCTION.0, "modifier_dragonknight_breathefire_reduction", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::breathe_fire_reduction),
    debuff(EffectId::FIREBALL_BURN.0, "modifier_dragon_knight_fireball_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(61) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::ELDER_DRAGON_FORM.0, "modifier_dragon_knight_dragon_form", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::elder_dragon_form),
    buff(EffectId::BLACK_DRAGON_TOOLTIP.0, "modifier_dragon_knight_black_dragon_tooltip", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::CORROSIVE_BREATH_DOT.0, "modifier_dragon_knight_corrosive_breath_dot", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::FROST_BREATH_SLOW.0, "modifier_dragon_knight_frost_breath_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::frost_breath_slow),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        BREATHE_FIRE,
        DRAGON_TAIL,
        WYRMS_WRATH,
        FIREBALL,
        DRAGON_BLOOD,
        ELDER_DRAGON_FORM,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DRAGON_KNIGHT,
    ability_data: data::ABILITY_ROWS,
};
