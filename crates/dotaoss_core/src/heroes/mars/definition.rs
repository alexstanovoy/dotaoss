pub const MARS_SPEAR_DATA: &AbilityData = &data::MARS_SPEAR;
pub const GODS_REBUKE_DATA: &AbilityData = &data::MARS_GODS_REBUKE;
pub const BULWARK_DATA: &AbilityData = &data::MARS_BULWARK;
pub const DAUNTLESS_DATA: &AbilityData = &data::MARS_DAUNTLESS;
pub const ARENA_OF_BLOOD_DATA: &AbilityData = &data::MARS_ARENA_OF_BLOOD;
pub const MARS: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MARS, 500);
pub const MARS_SPEAR: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::MARS_SPEAR, &data::MARS_SPEAR)
};
pub const GODS_REBUKE: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::GODS_REBUKE, &data::MARS_GODS_REBUKE)
};
pub const BULWARK: AbilityDef = AbilityDef {
    behavior: (ability_from_data(AbilityId::BULWARK, &data::MARS_BULWARK))
        .behavior
        .and(crate::Behavior::IMMEDIATE)
        .and(crate::Behavior::TOGGLE)
        .and(crate::Behavior::NO_TARGET),
    aim: Aim::Point,
    range: 0,
    ..ability_from_data(AbilityId::BULWARK, &data::MARS_BULWARK)
};
pub const DAUNTLESS: AbilityDef = ability_from_data(
    AbilityId::DAUNTLESS,
    &data::MARS_DAUNTLESS,
);
pub const ARENA_OF_BLOOD: AbilityDef = ability_from_data(
    AbilityId::ARENA_OF_BLOOD,
    &data::MARS_ARENA_OF_BLOOD,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MARS_SPEAR,
    AbilityId::GODS_REBUKE,
    AbilityId::BULWARK,
    AbilityId::ARENA_OF_BLOOD,
    AbilityId::DAUNTLESS,
];
const ABILITIES: &[AbilityDef] = &[
    MARS_SPEAR,
    GODS_REBUKE,
    BULWARK,
    ARENA_OF_BLOOD,
    DAUNTLESS,
];
const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::MARS_SPEAR_IMPALE.0, "modifier_mars_spear_impale", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::STUNNED.union(crate::State::PHASED)),),
    EffectDef {
    strong_dispellable: true,
    true_sight_target: true,
    ..debuff(EffectId::MARS_SPEAR_STUN.0, "modifier_mars_spear_stun", crate::EffectPolicy {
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
    dispellable_debuff(EffectId::MARS_SPEAR_BURN.0, "modifier_special_mars_spear_burning_trail_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateNoFinal,
}).with_stat(stats::spear_burn),
    dispellable_debuff(EffectId::MARS_GODS_REBUKE_SLOW.0, "modifier_mars_gods_rebuke_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::gods_rebuke_slow),
    buff(EffectId::MARS_BULWARK_ACTIVE.0, "modifier_mars_bulwark_active", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bulwark_active).with_states(crate::StateRow::always(crate::State::DISARMED.union(crate::State::PHASED)),),
    buff(EffectId::MARS_DAUNTLESS.0, "modifier_mars_dauntless_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::dauntless),
    buff(EffectId::MARS_ARENA_REGEN.0, "modifier_mars_arena_of_blood_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::arena_regen),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::MARS_ARENA_KILL_BUFF.0, "modifier_mars_arena_of_blood_scepter_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::arena_kill_buff),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::MARS,
        key: data::NPC_DOTA_HERO_MARS.key,
        unit: &MARS,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::DAUNTLESS),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MARS,
    ability_data: data::ABILITY_ROWS,
};
