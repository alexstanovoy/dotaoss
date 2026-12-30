pub const FROST_ARROWS_DATA: &AbilityData = &data::DROW_RANGER_FROST_ARROWS;
pub const GUST_DATA: &AbilityData = &data::DROW_RANGER_WAVE_OF_SILENCE;
pub const MULTISHOT_DATA: &AbilityData = &data::DROW_RANGER_MULTISHOT;
pub const GLACIER_DATA: &AbilityData = &data::DROW_RANGER_GLACIER;
pub const PRECISION_AURA_DATA: &AbilityData = &data::DROW_RANGER_TRUESHOT;
pub const MARKSMANSHIP_DATA: &AbilityData = &data::DROW_RANGER_MARKSMANSHIP;
pub const DROW_RANGER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_DROW_RANGER,
    500,
);
pub const FROST_ARROWS: AbilityDef = ability_from_data(
        AbilityId::FROST_ARROWS,
        FROST_ARROWS_DATA,
    )
    .with_attack_windup();
pub const GUST: AbilityDef = ability_from_data(AbilityId::GUST, GUST_DATA);
pub const MULTISHOT: AbilityDef = AbilityDef {
    behavior: crate::Behavior::POINT.and(crate::Behavior::DIRECTIONAL),
    duration: 0,
    channel: crate::ChannelPolicy {
        move_speed_pct: 65,
        allows_items: true,
    },
    ..ability_from_data(AbilityId::MULTISHOT, MULTISHOT_DATA)
};
pub const GLACIER: AbilityDef = ability_from_data(AbilityId::GLACIER, GLACIER_DATA)
    .with_shard(true)
    .with_hidden(false);
pub const PRECISION_AURA: AbilityDef = ability_from_data(
    AbilityId::PRECISION_AURA,
    PRECISION_AURA_DATA,
);
pub const MARKSMANSHIP: AbilityDef = ability_from_data(
    AbilityId::MARKSMANSHIP,
    MARKSMANSHIP_DATA,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::FROST_ARROWS,
    AbilityId::GUST,
    AbilityId::MULTISHOT,
    AbilityId::GLACIER,
    AbilityId::MARKSMANSHIP,
    AbilityId::PRECISION_AURA,
];
const ABILITIES: &[AbilityDef] = &[
    FROST_ARROWS,
    GUST,
    MULTISHOT,
    GLACIER,
    MARKSMANSHIP,
    PRECISION_AURA,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::FROST_ARROWS_SLOW.0, "modifier_drow_ranger_frost_arrows_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::frost_arrows_slow),
    dispellable_debuff(EffectId::FROST_ARROWS_HYPOTHERMIA.0, "modifier_drow_ranger_frost_arrows_hypothermia", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::frost_arrows_hypothermia),
    dispellable_debuff(EffectId::FROST_ARROWS_HYPOTHERMIA_SLOW.0, "modifier_drow_ranger_frost_arrows_shard_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::frost_arrows_hypothermia_slow),
    dispellable_debuff(EffectId::GUST_SILENCE.0, "modifier_drowranger_wave_of_silence", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::GUST_SELF_BUFF.0, "modifier_drow_ranger_wave_of_silence_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::gust_self_buff),
    buff(EffectId::MULTISHOT_CHANNEL.0, "modifier_drow_ranger_multishot", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::GLACIER_HILLTOP.0, "modifier_drow_ranger_glacier_hilltop_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::glacier_hilltop).with_states(crate::StateRow::always(crate::State::PHASED)),
    buff(EffectId::PRECISION_AURA_BUFF.0, "modifier_drow_ranger_trueshot_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::precision_aura_buff),
    buff(EffectId::MARKSMANSHIP_ACTIVE.0, "modifier_drow_ranger_marksmanship_aura_bonus", crate::EffectPolicy {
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
    def: HeroDef {
        id: HeroId::DROW_RANGER,
        key: data::NPC_DOTA_HERO_DROW_RANGER.key,
        unit: &DROW_RANGER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::PRECISION_AURA),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DROW_RANGER,
    ability_data: data::ABILITY_ROWS,
};
