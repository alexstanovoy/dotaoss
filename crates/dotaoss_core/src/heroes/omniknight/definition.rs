data_refs!(
    PURIFICATION_DATA = OMNIKNIGHT_PURIFICATION,
    REPEL_DATA = OMNIKNIGHT_MARTYR,
    HAMMER_OF_PURITY_DATA = OMNIKNIGHT_HAMMER_OF_PURITY,
    DEGEN_AURA_DATA = OMNIKNIGHT_DEGEN_AURA,
    GUARDIAN_ANGEL_DATA = OMNIKNIGHT_GUARDIAN_ANGEL,
);

unit!(567);

abilities!(
    PURIFICATION,
    REPEL.with_cast_range(CastRange::Value(
        &data::OMNIKNIGHT_MARTYR_V.ability_cast_range,
    )),
    HAMMER_OF_PURITY.with_attack_windup(),
);

pub const DEGEN_AURA: AbilityDef = AbilityDef {
    max_level: 1,
    granted_at: Some(1),
    ..ability_from_data(AbilityId::DEGEN_AURA, &data::OMNIKNIGHT_DEGEN_AURA)
};

abilities!(GUARDIAN_ANGEL);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::PURIFICATION,
    AbilityId::REPEL,
    AbilityId::HAMMER_OF_PURITY,
    AbilityId::GUARDIAN_ANGEL,
    AbilityId::DEGEN_AURA,
];

const ABILITIES: &[AbilityDef] = &[
    PURIFICATION,
    REPEL,
    HAMMER_OF_PURITY,
    GUARDIAN_ANGEL,
    DEGEN_AURA,
];

const EFFECTS: &[EffectDef] = &[
    effect!(fleeting, OMNIKNIGHT_MARTYR).with_stat(stats::repel),
    effect!(dispellable_debuff, HAMMER_OF_PURITY_SLOW).with_stat(stats::hammer_of_purity_slow),
    effect!(fleeting, HAMMER_OF_PURITY_HEAL),
    effect!(debuff, DEGEN_AURA_EFFECT).with_stat(stats::degen_aura_effect),
    effect!(buff, GUARDIAN_ANGEL_SELF),
    effect!(buff, GUARDIAN_ANGEL).with_stat(stats::guardian_angel),
    effect!(buff, PURIFICATION_RECAST),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, DEGEN_AURA, None),
    ABILITIES,
    EFFECTS
);
