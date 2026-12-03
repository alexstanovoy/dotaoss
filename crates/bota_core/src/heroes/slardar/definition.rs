data_refs!(
    GUARDIAN_SPRINT_DATA = SLARDAR_SPRINT,
    SLITHEREEN_CRUSH_DATA = SLARDAR_SLITHEREEN_CRUSH,
    BASH_OF_THE_DEEP_DATA = SLARDAR_BASH,
    SEABORN_SENTINEL_DATA = SLARDAR_SEABORN_SENTINEL,
    CORROSIVE_HAZE_DATA = SLARDAR_AMPLIFY_DAMAGE,
);

unit!(640);

abilities!(imported, CORROSIVE_HAZE.with_block(BlockTiming::Cast),);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::GUARDIAN_SPRINT,
    AbilityId::SLITHEREEN_CRUSH,
    AbilityId::BASH_OF_THE_DEEP,
    AbilityId::SEABORN_SENTINEL,
    AbilityId::CORROSIVE_HAZE,
];

const ABILITIES: &[AbilityDef] = &[
    GUARDIAN_SPRINT,
    SLITHEREEN_CRUSH,
    BASH_OF_THE_DEEP,
    SEABORN_SENTINEL,
    CORROSIVE_HAZE,
];

const EFFECTS: &[EffectDef] = &[
    effect!(fleeting, SLARDAR_SPRINT),
    effect!(dispellable_debuff, SLITHEREEN_CRUSH_SLOW),
    effect!(buff, SLARDAR_BASH_COUNTER),
    effect!(buff, SLARDAR_SEABORN_SENTINEL_RIVER),
    effect!(dispellable_debuff, SLARDAR_AMPLIFY_DAMAGE).with_caster_sight(200, true),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, SEABORN_SENTINEL, None),
    ABILITIES,
    EFFECTS
);
