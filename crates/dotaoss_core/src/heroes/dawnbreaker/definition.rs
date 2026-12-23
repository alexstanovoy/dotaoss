use crate::{State, StateRow};

data_refs!(
    STARBREAKER_DATA = DAWNBREAKER_FIRE_WREATH,
    CELESTIAL_HAMMER_DATA = DAWNBREAKER_CELESTIAL_HAMMER,
    LUMINOSITY_DATA = DAWNBREAKER_LUMINOSITY,
    CONVERGE_DATA = DAWNBREAKER_CONVERGE,
    BREAK_OF_DAWN_DATA = DAWNBREAKER_BREAK_OF_DAWN,
    SOLAR_GUARDIAN_DATA = DAWNBREAKER_SOLAR_GUARDIAN,
    LAND_DATA = DAWNBREAKER_LAND,
);

unit!(500);

pub const STARBREAKER: AbilityDef =
    ability_from_data(AbilityId::STARBREAKER, STARBREAKER_DATA).with_range(0);

pub const CELESTIAL_HAMMER: AbilityDef =
    ability_from_data(AbilityId::CELESTIAL_HAMMER, CELESTIAL_HAMMER_DATA).with_range(0);

pub const LUMINOSITY: AbilityDef = ability_from_data(AbilityId::LUMINOSITY, LUMINOSITY_DATA);

pub const CONVERGE: AbilityDef = ability_from_data(AbilityId::CONVERGE, CONVERGE_DATA)
    .with_hidden(false)
    .with_bar(crate::BarRule::WhileCompanionReady)
    .with_range(0);

pub const BREAK_OF_DAWN: AbilityDef =
    ability_from_data(AbilityId::BREAK_OF_DAWN, BREAK_OF_DAWN_DATA);

pub const SOLAR_GUARDIAN: AbilityDef =
    ability_from_data(AbilityId::SOLAR_GUARDIAN, SOLAR_GUARDIAN_DATA).with_range(0);

pub const DAWNBREAKER_LAND: AbilityDef = ability_from_data(AbilityId::DAWNBREAKER_LAND, LAND_DATA)
    .with_hidden(false)
    .with_cast_while_stunned(true)
    .with_bar(crate::BarRule::WhileEffect(
        dotaoss_proto::EffectId::SOLAR_GUARDIAN_AIR,
    ));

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
    effect!(buff, STARBREAKER_CASTER)
        .with_stat(stats::starbreaker_caster)
        .with_states(StateRow::always(State::DISARMED.union(State::PHASED))),
    effect!(dispellable_debuff, STARBREAKER_SLOW).with_stat(stats::starbreaker_slow),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, STARBREAKER_SMASH_STUN).with_states(StateRow::always(State::STUNNED))
    },
    EffectDef {
        dynamic_allegiance: true,
        ..effect!(dispellable_debuff, CELESTIAL_HAMMER_BURN)
    }
    .with_stat(stats::celestial_hammer_burn)
    .with_tick_schedule(crate::TickSchedule::ImmediateNoFinal),
    effect!(buff, LUMINOSITY_BUFF),
    effect!(buff, BREAK_OF_DAWN).with_stat(stats::break_of_dawn),
    effect!(buff, SOLAR_GUARDIAN_AIR).with_states(StateRow::always(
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
    )),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, SOLAR_GUARDIAN_STUN).with_states(StateRow::always(State::STUNNED))
    },
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, BREAK_OF_DAWN, None),
    ABILITIES,
    EFFECTS
);
