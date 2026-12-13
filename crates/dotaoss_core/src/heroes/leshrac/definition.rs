data_refs!(
    SPLIT_EARTH_DATA = LESHRAC_SPLIT_EARTH,
    DIABOLIC_EDICT_DATA = LESHRAC_DIABOLIC_EDICT,
    LIGHTNING_STORM_DATA = LESHRAC_LIGHTNING_STORM,
    GREATER_LIGHTNING_STORM_DATA = LESHRAC_GREATER_LIGHTNING_STORM,
    DEFILEMENT_DATA = LESHRAC_DEFILEMENT,
    PULSE_NOVA_DATA = LESHRAC_PULSE_NOVA,
);

unit!(600);

abilities!(
    imported,
    LIGHTNING_STORM.with_block(BlockTiming::Cast),
    GREATER_LIGHTNING_STORM
        .with_scepter(true)
        .with_hidden(false),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SPLIT_EARTH,
    AbilityId::DIABOLIC_EDICT,
    AbilityId::LIGHTNING_STORM,
    AbilityId::GREATER_LIGHTNING_STORM,
    AbilityId::PULSE_NOVA,
    AbilityId::DEFILEMENT,
];

const ABILITIES: &[AbilityDef] = &[
    SPLIT_EARTH,
    DIABOLIC_EDICT,
    LIGHTNING_STORM,
    GREATER_LIGHTNING_STORM,
    PULSE_NOVA,
    DEFILEMENT,
];

const EFFECTS: &[EffectDef] = &[
    effect!(buff, LESHRAC_DIABOLIC_EDICT),
    effect!(dispellable_debuff, LESHRAC_LIGHTNING_STORM_SLOW).with_stat(stats::lightning_storm_slow),
    effect!(buff, LESHRAC_NIHILISM).with_stat(stats::nihilism),
    effect!(debuff, LESHRAC_NIHILISM_DEBUFF),
    effect!(buff, LESHRAC_PULSE_NOVA).with_stat(stats::pulse_nova),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, DEFILEMENT, None),
    ABILITIES,
    EFFECTS
);
