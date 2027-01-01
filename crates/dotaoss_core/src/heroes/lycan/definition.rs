pub const LYCAN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LYCAN, 450);
const fn wolf_unit(base: UnitDef, level: usize) -> UnitDef {
    base.with_kind(UnitKind::CreepNeutral)
        .with_attack_time(data::LYCAN_SUMMON_WOLVES_V.wolf_bat.at(level).secs().0)
        .with_attack_backswing(640)
}
pub const LYCAN_WOLF_UNITS: [UnitDef; 4] = [
    wolf_unit(crate::unit_data::LYCAN_WOLF_1_DEF, 0),
    wolf_unit(crate::unit_data::LYCAN_WOLF_2_DEF, 1),
    wolf_unit(crate::unit_data::LYCAN_WOLF_3_DEF, 2),
    wolf_unit(crate::unit_data::LYCAN_WOLF_4_DEF, 3),
];
pub const SUMMON_WOLVES: AbilityDef = ability_from_data(
    AbilityId::SUMMON_WOLVES,
    &data::LYCAN_SUMMON_WOLVES,
);
pub const HOWL: AbilityDef = ability_from_data(AbilityId::HOWL, &data::LYCAN_HOWL);
pub const FERAL_IMPULSE: AbilityDef = ability_from_data(
    AbilityId::FERAL_IMPULSE,
    &data::LYCAN_FERAL_IMPULSE,
);
pub const WOLF_BITE: AbilityDef = ability_from_data(
        AbilityId::WOLF_BITE,
        &data::LYCAN_WOLF_BITE,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const PACK_HUNTER: AbilityDef = ability_from_data(
        AbilityId::PACK_HUNTER,
        &data::LYCAN_PACK_HUNTER,
    )
    .with_granted_at(1);
pub const SHAPESHIFT: AbilityDef = ability_from_data(
    AbilityId::SHAPESHIFT,
    &data::LYCAN_SHAPESHIFT,
);
const HIGHTAIL: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_HIGHTAIL,
    &data::LYCAN_SUMMON_WOLVES_HIGHTAIL,
);
const CRIPPLE: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_CRIPPLE,
    &data::LYCAN_SUMMON_WOLVES_CRITICAL_STRIKE,
);
const WOLF_INVISIBILITY: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_INVISIBILITY,
    &data::LYCAN_SUMMON_WOLVES_INVISIBILITY,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LYCAN,
    key: data::NPC_DOTA_HERO_LYCAN.key,
    unit: &LYCAN,
    abilities: &[
        AbilityId::SUMMON_WOLVES,
        AbilityId::HOWL,
        AbilityId::FERAL_IMPULSE,
        AbilityId::WOLF_BITE,
        AbilityId::PACK_HUNTER,
        AbilityId::SHAPESHIFT,
    ],
    innate: Some(AbilityId::PACK_HUNTER),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::PACK_HUNTER_MARKED.0, "modifier_lycan_pack_hunter_marked", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LYCAN_WOLF.0, "modifier_lycan_summon_wolves", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stats_read_source(),
    buff(EffectId::LYCAN_WOLF_INVIS.0, "modifier_lycan_summon_wolves_invis", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::INVISIBLE)),
    dispellable_debuff(EffectId::HOWL.0, "modifier_lycan_howl", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::howl),
    buff(EffectId::FERAL_IMPULSE.0, "modifier_lycan_feral_impulse", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::feral_impulse),
    buff(EffectId::SHAPESHIFT.0, "modifier_lycan_shapeshift", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SHAPESHIFT_SPEED.0, "modifier_lycan_shapeshift_speed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::WOLF_BITE.0, "modifier_lycan_wolf_bite", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LYCAN_WOLF_HIGHTAIL.0, "modifier_lycan_summon_wolves_hightail", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wolf_hightail).with_states(crate::StateRow::always(crate::State::PHASED)),
    dispellable_debuff(EffectId::LYCAN_WOLF_CRIPPLE.0, "modifier_lycan_summon_wolves_critical_strike", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wolf_cripple),
    hidden(EffectId::SHAPESHIFT_TRANSFORM.0, "modifier_lycan_shapeshift_transform", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::STUNNED)),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        SUMMON_WOLVES,
        HOWL,
        FERAL_IMPULSE,
        WOLF_BITE,
        PACK_HUNTER,
        SHAPESHIFT,
        HIGHTAIL,
        CRIPPLE,
        WOLF_INVISIBILITY,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LYCAN,
    ability_data: data::ABILITY_ROWS,
};
