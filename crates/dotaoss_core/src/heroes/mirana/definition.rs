unit!(700);

abilities!(imported, CELESTIAL_QUIVER.with_attack_windup(),);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::STARFALL,
    AbilityId::SACRED_ARROW,
    AbilityId::LEAP,
    AbilityId::CELESTIAL_QUIVER,
    AbilityId::MOONLIGHT_SHADOW,
];

const ABILITIES: &[AbilityDef] = &[
    STARFALL,
    SACRED_ARROW,
    LEAP,
    CELESTIAL_QUIVER,
    MOONLIGHT_SHADOW,
];

const EFFECTS: &[EffectDef] = &[
    effect!(buff, MIRANA_LEAP).with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(fleeting, MIRANA_LEAP_BUFF).with_stat(stats::leap_buff),
    effect!(buff, MOONLIGHT_SHADOW).with_stat(stats::moonlight_shadow),
    effect!(buff, CELESTIAL_QUIVER),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, CELESTIAL_QUIVER, None),
    ABILITIES,
    EFFECTS
);
