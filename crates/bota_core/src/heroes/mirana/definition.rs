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
    effect!(buff, MIRANA_LEAP),
    effect!(fleeting, MIRANA_LEAP_BUFF),
    effect!(buff, MOONLIGHT_SHADOW),
    effect!(buff, CELESTIAL_QUIVER),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, CELESTIAL_QUIVER, None),
    ABILITIES,
    EFFECTS
);
