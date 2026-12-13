unit!(780);

abilities!(
    imported,
    ARCANE_BOLT
        .with_block(BlockTiming::Impact)
        .with_cast_range(CastRange::Value(
            &data::SKYWRATH_MAGE_ARCANE_BOLT_V.ability_cast_range,
        )),
    ANCIENT_SEAL
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::EddaLevels(
            data::SKYWRATH_MAGE_ANCIENT_SEAL.cast_range,
        )),
);

pub const ABILITIES: &[AbilityDef] = &[
    ARCANE_BOLT,
    CONCUSSIVE_SHOT,
    ANCIENT_SEAL,
    SHIELD_OF_THE_SCION,
    MYSTIC_FLARE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, CONCUSSIVE_SHOT_SLOW).with_stat(stats::concussive_shot_slow),
    effect!(dispellable_debuff, ANCIENT_SEAL).with_stat(stats::ancient_seal),
    EffectDef { stack: crate::StackPolicy::Multiple, ..effect!(fleeting, SHIELD_OF_THE_SCION_BARRIER) },
    effect!(buff, SHIELD_OF_THE_SCION_STACK).with_stat(stats::shield_of_the_scion_stack).with_stack_policy(crate::StackPolicy::Multiple),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, SHIELD_OF_THE_SCION, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
