data_refs!(
    DRAGON_SLAVE_DATA = LINA_DRAGON_SLAVE,
    LIGHT_STRIKE_ARRAY_DATA = LINA_LIGHT_STRIKE_ARRAY,
    FIERY_SOUL_DATA = LINA_FIERY_SOUL,
    FLAME_CLOAK_DATA = LINA_FLAME_CLOAK,
    SLOW_BURN_DATA = LINA_SLOW_BURN,
    LAGUNA_BLADE_DATA = LINA_LAGUNA_BLADE,
);

unit!(780);

abilities!(
    imported,
    LIGHT_STRIKE_ARRAY.with_cast_range(CastRange::Value(
        &data::LINA_LIGHT_STRIKE_ARRAY_V.ability_cast_range,
    )),
    FLAME_CLOAK.with_scepter(true).with_hidden(false),
    LAGUNA_BLADE.with_block(BlockTiming::Cast),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::DRAGON_SLAVE,
    AbilityId::LIGHT_STRIKE_ARRAY,
    AbilityId::FIERY_SOUL,
    AbilityId::FLAME_CLOAK,
    AbilityId::LAGUNA_BLADE,
    AbilityId::SLOW_BURN,
];

const ABILITIES: &[AbilityDef] = &[
    DRAGON_SLAVE,
    LIGHT_STRIKE_ARRAY,
    FIERY_SOUL,
    FLAME_CLOAK,
    LAGUNA_BLADE,
    SLOW_BURN,
];

const EFFECTS: &[EffectDef] = &[
    effect!(buff, LINA_FIERY_SOUL).with_break_policy(crate::BreakPolicy::SuppressEffect),
    effect!(buff, LINA_FLAME_CLOAK).with_stat(stats::flame_cloak),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..effect!(debuff, LINA_SLOW_BURN)
    },
    effect!(debuff, LINA_LAGUNA_BLADE),
    effect!(buff, LINA_SUPER_CHARGED),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, SLOW_BURN, None),
    ABILITIES,
    EFFECTS
);
