data_refs!(
    DUAL_BREATH_DATA = JAKIRO_DUAL_BREATH,
    ICE_PATH_DATA = JAKIRO_ICE_PATH,
    LIQUID_FIRE_DATA = JAKIRO_LIQUID_FIRE,
    LIQUID_ICE_DATA = JAKIRO_LIQUID_ICE,
    DOUBLE_TROUBLE_DATA = JAKIRO_DOUBLE_TROUBLE,
    MACROPYRE_DATA = JAKIRO_MACROPYRE,
);

unit!(500);

pub const DUAL_BREATH: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::DUAL_BREATH, &data::JAKIRO_DUAL_BREATH)
};

pub const ICE_PATH: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::ICE_PATH, &data::JAKIRO_ICE_PATH)
};

abilities!(
    LIQUID_FIRE.with_pierces(Pierces::No).with_attack_windup(),
    LIQUID_ICE.with_attack_windup(),
    DOUBLE_TROUBLE,
);

pub const MACROPYRE: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::MACROPYRE, &data::JAKIRO_MACROPYRE)
};

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::DUAL_BREATH,
    AbilityId::ICE_PATH,
    AbilityId::LIQUID_FIRE,
    AbilityId::LIQUID_ICE,
    AbilityId::DOUBLE_TROUBLE,
    AbilityId::MACROPYRE,
];

const ABILITIES: &[AbilityDef] = &[
    DUAL_BREATH,
    ICE_PATH,
    LIQUID_FIRE,
    LIQUID_ICE,
    DOUBLE_TROUBLE,
    MACROPYRE,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, DUAL_BREATH_SLOW).with_stat(stats::dual_breath_slow),
    effect!(dispellable_debuff, DUAL_BREATH_BURN)
        .with_tick_schedule(TickSchedule::ImmediateNoFinal),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, ICE_PATH_STUN)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    effect!(dispellable_debuff, LIQUID_FIRE_BURN).with_stat(stats::liquid_fire_burn),
    effect!(dispellable_debuff, LIQUID_ICE_DEBUFF).with_stat(stats::liquid_ice_debuff),
    effect!(debuff, MACROPYRE_BURN),
    effect!(debuff, MACROPYRE_ICE_SLOW).with_immunity(crate::ImmunityPolicy::Pierces).with_stat(stats::macropyre_ice_slow),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, DOUBLE_TROUBLE, None),
    ABILITIES,
    EFFECTS
);
