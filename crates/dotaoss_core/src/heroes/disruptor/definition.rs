pub const DISRUPTOR: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_DISRUPTOR, 500);
pub const THUNDER_STRIKE: AbilityDef = ability_from_data(
        AbilityId::THUNDER_STRIKE,
        &data::DISRUPTOR_THUNDER_STRIKE,
    )
    .with_block(BlockTiming::Cast);
pub const GLIMPSE: AbilityDef = ability_from_data(
        AbilityId::GLIMPSE,
        &data::DISRUPTOR_GLIMPSE,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::DISRUPTOR_GLIMPSE.cast_range));
pub const KINETIC_FIELD: AbilityDef = ability_from_data(
    AbilityId::KINETIC_FIELD,
    &data::DISRUPTOR_KINETIC_FIELD,
);
pub const KINETIC_FENCE: AbilityDef = ability_from_data(
        AbilityId::KINETIC_FENCE,
        &data::DISRUPTOR_KINETIC_FENCE,
    )
    .with_shard(true)
    .with_hidden(false);
pub const ELECTROMAGNETIC_REPULSION: AbilityDef = ability_from_data(
    AbilityId::ELECTROMAGNETIC_REPULSION,
    &data::DISRUPTOR_ELECTROMAGNETIC_REPULSION,
);
pub const STATIC_STORM: AbilityDef = ability_from_data(
    AbilityId::STATIC_STORM,
    &data::DISRUPTOR_STATIC_STORM,
);
/// How many of Static Storm's pulses make up the second its `damage_max` is dealt over. The pulses
/// come 0.3 s apart, yet each deals a quarter of it, not three tenths (Dota 7.42a, build 7029).
pub const STATIC_STORM_PULSES_PER_SECOND: i64 = 4;
/// Room for the Thunder Strikes that go on where their targets fell. One lasts some twelve seconds,
/// about as long as the spell's cooldown, so ten casters with every Refresher do not fill it.
pub const MAX_THUNDER_STRIKES_ON_CORPSES: usize = 64;
pub const ABILITIES: &[AbilityDef] = &[
    THUNDER_STRIKE,
    GLIMPSE,
    KINETIC_FIELD,
    KINETIC_FENCE,
    STATIC_STORM,
    ELECTROMAGNETIC_REPULSION,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::THUNDER_STRIKE.0, "modifier_disruptor_thunder_strike", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(260, false),
    dispellable_debuff(EffectId::THUNDER_STRIKE_SLOW.0, "modifier_disruptor_thunder_strike_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::thunder_strike_slow),
    debuff(EffectId::STATIC_STORM.0, "modifier_disruptor_static_storm", crate::EffectPolicy {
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
    hidden: true,
    harmful: false,
    ..debuff(EffectId::DISRUPTOR_REPULSION_TOUCH_LOCKOUT.0, "modifier_disruptor_electromagnetic_repulsion_touch_lockout", crate::EffectPolicy {
    stack: crate::StackPolicy::LockoutFamily(1),
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::DISRUPTOR,
    key: data::NPC_DOTA_HERO_DISRUPTOR.key,
    unit: &DISRUPTOR,
    abilities: &[
        AbilityId::THUNDER_STRIKE,
        AbilityId::GLIMPSE,
        AbilityId::KINETIC_FIELD,
        AbilityId::KINETIC_FENCE,
        AbilityId::STATIC_STORM,
        AbilityId::ELECTROMAGNETIC_REPULSION,
    ],
    innate: Some(AbilityId::ELECTROMAGNETIC_REPULSION),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DISRUPTOR,
    ability_data: data::ABILITY_ROWS,
};
