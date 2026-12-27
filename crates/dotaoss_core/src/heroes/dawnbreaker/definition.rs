use crate::{State, StateRow};
pub const STARBREAKER_DATA: &AbilityData = &data::DAWNBREAKER_FIRE_WREATH;
pub const CELESTIAL_HAMMER_DATA: &AbilityData = &data::DAWNBREAKER_CELESTIAL_HAMMER;
pub const LUMINOSITY_DATA: &AbilityData = &data::DAWNBREAKER_LUMINOSITY;
pub const CONVERGE_DATA: &AbilityData = &data::DAWNBREAKER_CONVERGE;
pub const BREAK_OF_DAWN_DATA: &AbilityData = &data::DAWNBREAKER_BREAK_OF_DAWN;
pub const SOLAR_GUARDIAN_DATA: &AbilityData = &data::DAWNBREAKER_SOLAR_GUARDIAN;
pub const LAND_DATA: &AbilityData = &data::DAWNBREAKER_LAND;
pub const DAWNBREAKER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_DAWNBREAKER,
    500,
);
pub const STARBREAKER: AbilityDef = ability_from_data(
        AbilityId::STARBREAKER,
        STARBREAKER_DATA,
    )
    .with_range(0);
pub const CELESTIAL_HAMMER: AbilityDef = ability_from_data(
        AbilityId::CELESTIAL_HAMMER,
        CELESTIAL_HAMMER_DATA,
    )
    .with_range(0);
pub const LUMINOSITY: AbilityDef = ability_from_data(
    AbilityId::LUMINOSITY,
    LUMINOSITY_DATA,
);
pub const CONVERGE: AbilityDef = ability_from_data(AbilityId::CONVERGE, CONVERGE_DATA)
    .with_hidden(false)
    .with_bar(crate::BarRule::WhileCompanionReady)
    .with_range(0);
pub const BREAK_OF_DAWN: AbilityDef = ability_from_data(
    AbilityId::BREAK_OF_DAWN,
    BREAK_OF_DAWN_DATA,
);
pub const SOLAR_GUARDIAN: AbilityDef = ability_from_data(
        AbilityId::SOLAR_GUARDIAN,
        SOLAR_GUARDIAN_DATA,
    )
    .with_range(0);
pub const DAWNBREAKER_LAND: AbilityDef = ability_from_data(
        AbilityId::DAWNBREAKER_LAND,
        LAND_DATA,
    )
    .with_hidden(false)
    .with_cast_while_stunned(true)
    .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::SOLAR_GUARDIAN_AIR));
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::STARBREAKER,
    AbilityId::CELESTIAL_HAMMER,
    AbilityId::LUMINOSITY,
    AbilityId::CONVERGE,
    AbilityId::SOLAR_GUARDIAN,
    AbilityId::DAWNBREAKER_LAND,
    AbilityId::BREAK_OF_DAWN,
];
const ABILITIES: &[AbilityDef] = &[
    STARBREAKER,
    CELESTIAL_HAMMER,
    LUMINOSITY,
    CONVERGE,
    SOLAR_GUARDIAN,
    DAWNBREAKER_LAND,
    BREAK_OF_DAWN,
];
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::STARBREAKER_CASTER.0, "modifier_dawnbreaker_fire_wreath_caster", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::starbreaker_caster).with_states(StateRow::always(State::DISARMED.union(State::PHASED))),
    dispellable_debuff(EffectId::STARBREAKER_SLOW.0, "modifier_dawnbreaker_fire_wreath_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::starbreaker_slow),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::STARBREAKER_SMASH_STUN.0, "modifier_dawnbreaker_fire_wreath_smash_stun", crate::EffectPolicy {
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
    EffectDef {
    dynamic_allegiance: true,
    ..dispellable_debuff(EffectId::CELESTIAL_HAMMER_BURN.0, "modifier_dawnbreaker_converge", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(30) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateNoFinal,
})
}.with_stat(stats::celestial_hammer_burn),
    buff(EffectId::LUMINOSITY_BUFF.0, "modifier_dawnbreaker_luminosity_attack_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::BREAK_OF_DAWN.0, "modifier_dawnbreaker_break_of_dawn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::break_of_dawn),
    buff(EffectId::SOLAR_GUARDIAN_AIR.0, "modifier_dawnbreaker_solar_guardian_air_time", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                State::DEBUFF_IMMUNE
                    .union(State::MUTED)
                    .union(State::SILENCED)
                    .union(State::STUNNED)
                    .union(State::PHASED)
                    .union(State::FLYING_MOVEMENT)
                    .union(State::OUT_OF_GAME)
                    .union(State::HIDDEN_BODY)
                    .union(State::CONCEALED)
                    .union(State::TRUESIGHT_IMMUNE),
            ),),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::SOLAR_GUARDIAN_STUN.0, "modifier_dawnbreaker_solar_guardian_disable", crate::EffectPolicy {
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
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::DAWNBREAKER,
        key: data::NPC_DOTA_HERO_DAWNBREAKER.key,
        unit: &DAWNBREAKER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::BREAK_OF_DAWN),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DAWNBREAKER,
    ability_data: data::ABILITY_ROWS,
};
