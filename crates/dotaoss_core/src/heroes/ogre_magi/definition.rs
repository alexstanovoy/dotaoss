data_refs!(
    D_FIREBLAST = OGRE_MAGI_FIREBLAST,
    D_IGNITE = OGRE_MAGI_IGNITE,
    D_BLOODLUST = OGRE_MAGI_BLOODLUST,
    D_UNREFINED = OGRE_MAGI_UNREFINED_FIREBLAST,
    D_SHIELD = OGRE_MAGI_SMASH,
    D_DUMB_LUCK = OGRE_MAGI_DUMB_LUCK,
    D_MULTICAST = OGRE_MAGI_MULTICAST,
);

unit!(300);

pub const FIREBLAST: AbilityDef =
    ability_from_data(AbilityId::FIREBLAST, D_FIREBLAST).with_block(BlockTiming::Cast);

pub const IGNITE: AbilityDef = ability_from_data(AbilityId::IGNITE, D_IGNITE)
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::Levels(D_IGNITE.cast_range));

pub const BLOODLUST: AbilityDef = ability_from_data(AbilityId::BLOODLUST, D_BLOODLUST);

pub const UNREFINED_FIREBLAST: AbilityDef =
    ability_from_data(AbilityId::UNREFINED_FIREBLAST, D_UNREFINED)
        .with_block(BlockTiming::Cast)
        .with_scepter(true)
        .with_hidden(false);

pub const FIRE_SHIELD: AbilityDef = ability_from_data(AbilityId::FIRE_SHIELD, D_SHIELD)
    .with_shard(true)
    .with_hidden(false);

pub const DUMB_LUCK: AbilityDef = ability_from_data(AbilityId::DUMB_LUCK, D_DUMB_LUCK);

pub const MULTICAST: AbilityDef = ability_from_data(AbilityId::MULTICAST, D_MULTICAST);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        FIREBLAST,
        IGNITE,
        BLOODLUST,
        UNREFINED_FIREBLAST,
        FIRE_SHIELD,
        MULTICAST,
        DUMB_LUCK
    ],
    DUMB_LUCK,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, OGRE_IGNITE).with_stat(stats::ignite),
    effect!(fleeting, BLOODLUST).with_stat(stats::bloodlust),
    effect!(fleeting, FIRE_SHIELD),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
