pub const SCATTERBLAST_DATA: &AbilityData = &data::SNAPFIRE_SCATTERBLAST;
pub const FIRESNAP_COOKIE_DATA: &AbilityData = &data::SNAPFIRE_FIRESNAP_COOKIE;
pub const LIL_SHREDDER_DATA: &AbilityData = &data::SNAPFIRE_LIL_SHREDDER;
pub const GOBBLE_UP_DATA: &AbilityData = &data::SNAPFIRE_GOBBLE_UP;
pub const SPIT_CREEP_DATA: &AbilityData = &data::SNAPFIRE_SPIT_CREEP;
pub const MORTIMER_KISSES_DATA: &AbilityData = &data::SNAPFIRE_MORTIMER_KISSES;
pub const BOOMSTICK_DATA: &AbilityData = &data::SNAPFIRE_BOOMSTICK;
pub const SNAPFIRE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_SNAPFIRE, 400);
pub const SCATTERBLAST: AbilityDef = ability_from_data(
        AbilityId::SCATTERBLAST,
        &data::SNAPFIRE_SCATTERBLAST,
    )
    .with_behavior_flags(crate::Behavior::OVERSHOOT);
pub const FIRESNAP_COOKIE: AbilityDef = ability_from_data(
    AbilityId::FIRESNAP_COOKIE,
    &data::SNAPFIRE_FIRESNAP_COOKIE,
);
pub const LIL_SHREDDER: AbilityDef = ability_from_data(
    AbilityId::LIL_SHREDDER,
    &data::SNAPFIRE_LIL_SHREDDER,
);
pub const GOBBLE_UP: AbilityDef = AbilityDef {
    at_an_enemy: false,
    targets: TargetFilter::ANY,
    ..ability_from_data(AbilityId::GOBBLE_UP, &data::SNAPFIRE_GOBBLE_UP)
        .with_scepter(true)
        .with_hidden(false)
};
pub const SPIT_CREEP: AbilityDef = ability_from_data(
        AbilityId::SPIT_CREEP,
        &data::SNAPFIRE_SPIT_CREEP,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const MORTIMER_KISSES: AbilityDef = AbilityDef {
    duration: ticks_of_ms(5500),
    channel: crate::ChannelPolicy {
        move_speed_pct: 1,
        allows_items: false,
    },
    ..ability_from_data(AbilityId::MORTIMER_KISSES, &data::SNAPFIRE_MORTIMER_KISSES)
};
pub const BOOMSTICK: AbilityDef = ability_from_data(
    AbilityId::BOOMSTICK,
    &data::SNAPFIRE_BOOMSTICK,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SCATTERBLAST,
    AbilityId::FIRESNAP_COOKIE,
    AbilityId::LIL_SHREDDER,
    AbilityId::GOBBLE_UP,
    AbilityId::SPIT_CREEP,
    AbilityId::MORTIMER_KISSES,
    AbilityId::BOOMSTICK,
];
const ABILITIES: &[AbilityDef] = &[
    SCATTERBLAST,
    FIRESNAP_COOKIE,
    LIL_SHREDDER,
    GOBBLE_UP,
    SPIT_CREEP,
    MORTIMER_KISSES,
    BOOMSTICK,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::SNAPFIRE_SCATTERBLAST_SLOW.0, "modifier_snapfire_scatterblast_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::scatterblast_slow),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::SNAPFIRE_LIL_SHREDDER_BUFF.0, "modifier_snapfire_lil_shredder_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::lil_shredder_buff),
    dispellable_debuff(EffectId::SNAPFIRE_LIL_SHREDDER_DEBUFF.0, "modifier_snapfire_lil_shredder_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::lil_shredder_debuff),
    debuff(EffectId::SNAPFIRE_GOBBLE_UP_UNIT.0, "modifier_snapfire_gobble_up_creep", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::OUT_OF_GAME
                    .union(crate::State::HIDDEN_BODY)
                    .union(crate::State::INVULNERABLE)
                    .union(crate::State::INVISIBLE)
                    .union(crate::State::PHASED)
                    .union(crate::State::SILENCED)
                    .union(crate::State::ROOTED)
                    .union(crate::State::MUTED)
                    .union(crate::State::DISARMED)
                    .union(crate::State::ETHEREAL),
            ),),
    buff(EffectId::SNAPFIRE_GOBBLE_UP_BELLY.0, "modifier_snapfire_gobble_up_belly_has_unit", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SNAPFIRE_MORTIMER_KISSES.0, "modifier_snapfire_mortimer_kisses", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::PHASED)),
    dispellable_debuff(EffectId::SNAPFIRE_MAGMA_BURN_SLOW.0, "modifier_snapfire_magma_burn_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateNoFinal,
}).with_stat(stats::magma_burn_slow),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::SNAPFIRE,
        key: data::NPC_DOTA_HERO_SNAPFIRE.key,
        unit: &SNAPFIRE,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::BOOMSTICK),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SNAPFIRE,
    ability_data: data::ABILITY_ROWS,
};
