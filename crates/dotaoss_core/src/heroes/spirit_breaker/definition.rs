const CHARGE_OF_DARKNESS_GLOBAL_RANGE: i32 = 25_000;
pub const SPIRIT_BREAKER: crate::UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_SPIRIT_BREAKER,
    600,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::SPIRIT_BREAKER,
    key: "npc_dota_hero_spirit_breaker",
    unit: &SPIRIT_BREAKER,
    abilities: &[
        AbilityId::CHARGE_OF_DARKNESS,
        AbilityId::BULLDOZE,
        AbilityId::GREATER_BASH,
        AbilityId::PLANAR_POCKET,
        AbilityId::BULL_RUSH,
        AbilityId::NETHER_STRIKE,
    ],
    innate: Some(AbilityId::BULL_RUSH),
    talents: None,
};
pub const CHARGE_OF_DARKNESS: AbilityDef = ability_from_data(
        AbilityId::CHARGE_OF_DARKNESS,
        &data::SPIRIT_BREAKER_CHARGE_OF_DARKNESS,
    )
    .with_range(CHARGE_OF_DARKNESS_GLOBAL_RANGE)
    .with_block(BlockTiming::Cast);
pub const BULLDOZE: AbilityDef = ability_from_data(
    AbilityId::BULLDOZE,
    &data::SPIRIT_BREAKER_BULLDOZE,
);
pub const GREATER_BASH: AbilityDef = ability_from_data(
    AbilityId::GREATER_BASH,
    &data::SPIRIT_BREAKER_GREATER_BASH,
);
pub const PLANAR_POCKET: AbilityDef = ability_from_data(
        AbilityId::PLANAR_POCKET,
        &data::SPIRIT_BREAKER_PLANAR_POCKET,
    )
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
    .with_block(BlockTiming::Cast)
    .with_shard(true);
pub const BULL_RUSH: AbilityDef = ability_from_data(
        AbilityId::BULL_RUSH,
        &data::SPIRIT_BREAKER_BULL_RUSH,
    )
    .with_hidden(false);
pub const NETHER_STRIKE: AbilityDef = ability_from_data(
        AbilityId::NETHER_STRIKE,
        &data::SPIRIT_BREAKER_NETHER_STRIKE,
    )
    .with_block(BlockTiming::Cast);
pub const ABILITIES: &[AbilityDef] = &[
    CHARGE_OF_DARKNESS,
    BULLDOZE,
    GREATER_BASH,
    PLANAR_POCKET,
    BULL_RUSH,
    NETHER_STRIKE,
];
pub const EFFECTS: &[EffectDef] = &[
    buff(EffectId::CHARGE_OF_DARKNESS.0, "modifier_spirit_breaker_charge_of_darkness", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_steers_movement().with_stat(stats::charge_of_darkness).with_states(crate::StateRow::always(crate::State::PHASED)),
    EffectDef {
    audience: crate::EffectAudience::CasterSide,
    ..buff(EffectId::CHARGE_OF_DARKNESS_TARGET.0, "modifier_spirit_breaker_charge_of_darkness_target", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    fleeting(EffectId::BULLDOZE.0, "modifier_spirit_breaker_bulldoze", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bulldoze),
    fleeting(EffectId::BULLDOZE_BARRIER.0, "modifier_spirit_breaker_bulldoze_barrier", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::GREATER_BASH_KNOCKBACK.0, "modifier_spiritbreaker_greater_bash_knockback", crate::EffectPolicy {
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
    fleeting(EffectId::GREATER_BASH_SPEED.0, "modifier_spirit_breaker_greater_bash_speed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    EffectDef {
    strong_dispellable: true,
    ..buff(EffectId::PLANAR_POCKET.0, "modifier_spirit_breaker_planar_pocket", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    EffectDef {
    strong_dispellable: true,
    ..buff(EffectId::PLANAR_POCKET_AURA.0, "modifier_spirit_breaker_planar_pocket_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::planar_pocket),
    fleeting(EffectId::BULL_RUSH.0, "modifier_spirit_breaker_bull_rush", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bull_rush),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SPIRIT_BREAKER,
    ability_data: data::ABILITY_ROWS,
};
