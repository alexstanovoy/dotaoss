data_refs!(
    MARS_SPEAR_DATA = MARS_SPEAR,
    GODS_REBUKE_DATA = MARS_GODS_REBUKE,
    BULWARK_DATA = MARS_BULWARK,
    DAUNTLESS_DATA = MARS_DAUNTLESS,
    ARENA_OF_BLOOD_DATA = MARS_ARENA_OF_BLOOD,
);

unit!(500);

pub const MARS_SPEAR: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::MARS_SPEAR, &data::MARS_SPEAR)
};

pub const GODS_REBUKE: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(AbilityId::GODS_REBUKE, &data::MARS_GODS_REBUKE)
};

pub const BULWARK: AbilityDef = AbilityDef {
    behavior: (ability_from_data(AbilityId::BULWARK, &data::MARS_BULWARK)).behavior.and(crate::Behavior::IMMEDIATE).and(crate::Behavior::TOGGLE).and(crate::Behavior::NO_TARGET),
    aim: Aim::Point,
    range: 0,
    ..ability_from_data(AbilityId::BULWARK, &data::MARS_BULWARK)
};

abilities!(DAUNTLESS, ARENA_OF_BLOOD);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MARS_SPEAR,
    AbilityId::GODS_REBUKE,
    AbilityId::BULWARK,
    AbilityId::ARENA_OF_BLOOD,
    AbilityId::DAUNTLESS,
];

const ABILITIES: &[AbilityDef] = &[MARS_SPEAR, GODS_REBUKE, BULWARK, ARENA_OF_BLOOD, DAUNTLESS];

const EFFECTS: &[EffectDef] = &[
    effect!(debuff, MARS_SPEAR_IMPALE).with_states(crate::StateRow::always(
        crate::State::STUNNED.union(crate::State::PHASED),
    )),
    EffectDef {
        strong_dispellable: true,
        true_sight_target: true,
        ..effect!(debuff, MARS_SPEAR_STUN)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    effect!(dispellable_debuff, MARS_SPEAR_BURN).with_stat(stats::spear_burn),
    effect!(dispellable_debuff, MARS_GODS_REBUKE_SLOW).with_stat(stats::gods_rebuke_slow),
    effect!(buff, MARS_BULWARK_ACTIVE)
        .with_stat(stats::bulwark_active)
        .with_states(crate::StateRow::always(
            crate::State::DISARMED.union(crate::State::PHASED),
        )),
    effect!(buff, MARS_DAUNTLESS).with_stat(stats::dauntless),
    effect!(buff, MARS_ARENA_REGEN).with_stat(stats::arena_regen),
    EffectDef {
        dispellable: true,
        ..effect!(buff, MARS_ARENA_KILL_BUFF).with_stat(stats::arena_kill_buff)
    },
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, DAUNTLESS, None),
    ABILITIES,
    EFFECTS
);
