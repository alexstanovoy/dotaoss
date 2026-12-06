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
    AbilityId::DAUNTLESS,
    AbilityId::ARENA_OF_BLOOD,
];

const ABILITIES: &[AbilityDef] = &[MARS_SPEAR, GODS_REBUKE, BULWARK, DAUNTLESS, ARENA_OF_BLOOD];

const EFFECTS: &[EffectDef] = &[
    effect!(debuff, MARS_SPEAR_IMPALE),
    EffectDef {
        strong_dispellable: true,
        true_sight_target: true,
        ..effect!(debuff, MARS_SPEAR_STUN)
    },
    effect!(dispellable_debuff, MARS_SPEAR_BURN),
    effect!(dispellable_debuff, MARS_GODS_REBUKE_SLOW),
    effect!(buff, MARS_BULWARK_ACTIVE),
    effect!(buff, MARS_DAUNTLESS),
    effect!(buff, MARS_ARENA_REGEN),
    EffectDef {
        dispellable: true,
        ..effect!(buff, MARS_ARENA_KILL_BUFF)
    },
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, DAUNTLESS, None),
    ABILITIES,
    EFFECTS
);
