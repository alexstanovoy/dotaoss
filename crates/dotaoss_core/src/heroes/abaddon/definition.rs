data_refs!(
    MIST_COIL_DATA = ABADDON_DEATH_COIL,
    APHOTIC_SHIELD_DATA = ABADDON_APHOTIC_SHIELD,
    CURSE_OF_AVERNUS_DATA = ABADDON_FROSTMOURNE,
    WITHERING_MIST_DATA = ABADDON_WITHERING_MIST,
    BORROWED_TIME_DATA = ABADDON_BORROWED_TIME,
);

unit!(410);

pub const MIST_COIL: AbilityDef = ability_from_data(AbilityId::MIST_COIL, MIST_COIL_DATA)
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::Value(
        &data::ABADDON_DEATH_COIL_V.ability_cast_range,
    ));

pub const APHOTIC_SHIELD: AbilityDef =
    ability_from_data(AbilityId::APHOTIC_SHIELD, APHOTIC_SHIELD_DATA);

pub const CURSE_OF_AVERNUS: AbilityDef =
    ability_from_data(AbilityId::CURSE_OF_AVERNUS, CURSE_OF_AVERNUS_DATA);

pub const WITHERING_MIST: AbilityDef =
    ability_from_data(AbilityId::WITHERING_MIST, WITHERING_MIST_DATA);

pub const BORROWED_TIME: AbilityDef =
    ability_from_data(AbilityId::BORROWED_TIME, BORROWED_TIME_DATA).with_cast_while_stunned(true);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MIST_COIL,
    AbilityId::APHOTIC_SHIELD,
    AbilityId::CURSE_OF_AVERNUS,
    AbilityId::BORROWED_TIME,
    AbilityId::WITHERING_MIST,
];

const ABILITIES: &[AbilityDef] = &[
    MIST_COIL,
    APHOTIC_SHIELD,
    CURSE_OF_AVERNUS,
    BORROWED_TIME,
    WITHERING_MIST,
];

const EFFECTS: &[EffectDef] = &[
    // A debuff on an enemy, a buff on an ally.
    EffectDef {
        dynamic_allegiance: true,
        ..effect!(dispellable_debuff, MIST_COIL_EFFECT)
    }
    .with_stat(stats::mist_coil_effect),
    effect!(fleeting, MIST_COIL_ALLY_BUFF).with_stat(stats::mist_coil_ally_buff),
    effect!(fleeting, APHOTIC_SHIELD),
    effect!(dispellable_debuff, CURSE_OF_AVERNUS_DEBUFF)
        .with_stat(stats::curse_of_avernus_debuff),
    effect!(fleeting, CURSE_OF_AVERNUS_BUFF).with_stat(stats::curse_of_avernus_buff),
    effect!(dispellable_debuff, WITHERING_MIST).with_stat(stats::withering_mist),
    effect!(buff, BORROWED_TIME),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, WITHERING_MIST, None),
    ABILITIES,
    EFFECTS
);
