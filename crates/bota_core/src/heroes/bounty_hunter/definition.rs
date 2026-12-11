data_refs!(
    SHURIKEN_TOSS_DATA = BOUNTY_HUNTER_SHURIKEN_TOSS,
    JINADA_DATA = BOUNTY_HUNTER_JINADA,
    WIND_WALK_DATA = BOUNTY_HUNTER_WIND_WALK,
    WIND_WALK_ALLY_DATA = BOUNTY_HUNTER_WIND_WALK_ALLY,
    BIG_GAME_HUNTER_DATA = BOUNTY_HUNTER_BIG_GAME_HUNTER,
    TRACK_DATA = BOUNTY_HUNTER_TRACK,
);

unit!(590);

abilities!(
    imported,
    SHURIKEN_TOSS
        .with_block(BlockTiming::Impact)
        .with_cast_range(CastRange::Value(
            &data::BOUNTY_HUNTER_SHURIKEN_TOSS_V.ability_cast_range,
        )),
    JINADA.with_attack_windup(),
    FRIENDLY_SHADOW.with_shard(true).with_hidden(false),
    TRACK.with_block(BlockTiming::Cast),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SHURIKEN_TOSS,
    AbilityId::JINADA,
    AbilityId::SHADOW_WALK,
    AbilityId::FRIENDLY_SHADOW,
    AbilityId::BIG_GAME_HUNTER,
    AbilityId::TRACK,
];

const ABILITIES: &[AbilityDef] = &[
    SHURIKEN_TOSS,
    JINADA,
    SHADOW_WALK,
    FRIENDLY_SHADOW,
    BIG_GAME_HUNTER,
    TRACK,
];

const EFFECTS: &[EffectDef] = &[
    effect!(buff, BOUNTY_HUNTER_WIND_WALK).with_stat(stats::wind_walk),
    effect!(dispellable_debuff, BOUNTY_HUNTER_WIND_WALK_SLOW).with_stat(stats::wind_walk_slow),
    effect!(dispellable_debuff, BOUNTY_HUNTER_TRACK).with_caster_sight(400, true),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, BIG_GAME_HUNTER, None),
    ABILITIES,
    EFFECTS
);
