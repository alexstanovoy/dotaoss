unit!(640);

abilities!(
    WHIRLING_DEATH,
    TIMBER_CHAIN.with_cast_range(CastRange::Value(
        &data::SHREDDER_TIMBER_CHAIN_V.ability_cast_range
    ),),
);

pub const REACTIVE_ARMOR: AbilityDef = AbilityDef {
    passive: false,
    ..ability_from_data(AbilityId::REACTIVE_ARMOR, &data::SHREDDER_REACTIVE_ARMOR)
};

abilities!(
    FLAMETHROWER.with_hidden(false).with_shard(true),
    CHAKRAM,
    RETURN_CHAKRAM
        .with_hidden(false)
        .with_ultimate(true)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    EXPOSURE_THERAPY,
);

pub const ABILITIES: &[AbilityDef] = &[
    WHIRLING_DEATH,
    TIMBER_CHAIN,
    REACTIVE_ARMOR,
    FLAMETHROWER,
    CHAKRAM,
    RETURN_CHAKRAM,
    EXPOSURE_THERAPY,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, WHIRLING_DEATH_DEBUFF),
    effect!(buff, TIMBER_CHAIN),
    effect!(buff, REACTIVE_ARMOR_STACK),
    effect!(buff, REACTIVE_ARMOR_BOMB),
    effect!(buff, FLAMETHROWER),
    effect!(dispellable_debuff, FLAMETHROWER_DAMAGE),
    effect!(buff, CHAKRAM_DISARM),
    effect!(debuff, CHAKRAM_DEBUFF),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, EXPOSURE_THERAPY, None);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
