data_refs!(
    BLOODRAGE_DATA = BLOODSEEKER_BLOODRAGE,
    BLOOD_RITE_DATA = BLOODSEEKER_BLOOD_BATH,
    THIRST_DATA = BLOODSEEKER_THIRST,
    SANGUIVORE_DATA = BLOODSEEKER_SANGUIVORE,
    RUPTURE_DATA = BLOODSEEKER_RUPTURE,
);

unit!(740);

abilities!(
    imported,
    BLOODRAGE.with_procs_magic_stick(false),
    RUPTURE
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Value(
            &data::BLOODSEEKER_RUPTURE_V.ability_cast_range,
        )),
);

// Hidden innate placed at the tail, after all shown abilities.
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::BLOODRAGE,
    AbilityId::BLOOD_RITE,
    AbilityId::THIRST,
    AbilityId::RUPTURE,
    AbilityId::SANGUIVORE,
];

const ABILITIES: &[AbilityDef] = &[BLOODRAGE, BLOOD_RITE, THIRST, RUPTURE, SANGUIVORE];

const EFFECTS: &[EffectDef] = &[
    effect!(fleeting, BLOODRAGE).with_stat(stats::bloodrage),
    effect!(buff, BLOODSEEKER_THIRST_SPEED).with_stat(stats::thirst_speed),
    effect!(debuff, BLOODSEEKER_THIRST_VISION).with_caster_sight(200, true),
    effect!(debuff, BLOODSEEKER_RUPTURE),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, SANGUIVORE, None),
    ABILITIES,
    EFFECTS
);
