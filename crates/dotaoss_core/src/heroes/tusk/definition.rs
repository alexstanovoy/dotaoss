data_refs!(
    ICE_SHARDS_DATA = TUSK_ICE_SHARDS,
    SNOWBALL_DATA = TUSK_SNOWBALL,
    TAG_TEAM_DATA = TUSK_TAG_TEAM,
    DRINKING_BUDDIES_DATA = TUSK_DRINKING_BUDDIES,
    WALRUS_KICK_DATA = TUSK_WALRUS_KICK,
    WALRUS_PUNCH_DATA = TUSK_WALRUS_PUNCH,
    LAUNCH_SNOWBALL_DATA = TUSK_LAUNCH_SNOWBALL,
    BITTER_CHILL_DATA = TUSK_BITTER_CHILL,
);

unit!(640);

/// How far apart Drinking Buddies leaves the two it pulls together (Dota 7.42a, build 7029).
pub const DRINKING_BUDDIES_GAP: i32 = 96;
/// How often the pocket of Ice Shards damages whoever stands in it (Dota 7.42a, build 7029).
pub const ICE_SHARDS_POCKET_INTERVAL: crate::Ms = crate::Ms(1_000);

abilities!(
    imported,
    ICE_SHARDS.with_range(0),
    SNOWBALL.with_block(BlockTiming::Impact),
    DRINKING_BUDDIES.with_shard(true).with_hidden(false),
    WALRUS_KICK
        .with_scepter(true)
        .with_hidden(false)
        .with_block(BlockTiming::Cast),
    WALRUS_PUNCH.with_attack_windup(),
    LAUNCH_SNOWBALL
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileEffect(
            dotaoss_proto::EffectId::TUSK_SNOWBALL_MOVEMENT,
        )),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::ICE_SHARDS,
    AbilityId::SNOWBALL,
    AbilityId::TAG_TEAM,
    AbilityId::DRINKING_BUDDIES,
    AbilityId::WALRUS_KICK,
    AbilityId::WALRUS_PUNCH,
    AbilityId::LAUNCH_SNOWBALL,
    AbilityId::BITTER_CHILL,
];

const ABILITIES: &[AbilityDef] = &[
    ICE_SHARDS,
    SNOWBALL,
    TAG_TEAM,
    DRINKING_BUDDIES,
    WALRUS_KICK,
    WALRUS_PUNCH,
    LAUNCH_SNOWBALL,
    BITTER_CHILL,
];

const EFFECTS: &[EffectDef] = &[
    effect!(debuff, TUSK_BITTER_CHILL_SLOW).with_stat(stats::bitter_chill_slow),
    effect!(dispellable_debuff, TUSK_ICE_SHARDS_SLOW).with_stat(stats::ice_shards_slow),
    effect!(buff, TUSK_SNOWBALL_MOVEMENT).with_states(crate::StateRow::always(
        crate::State::OUT_OF_GAME
            .union(crate::State::HIDDEN_BODY)
            .union(crate::State::CONCEALED)
            .union(crate::State::TRUESIGHT_IMMUNE)
            .union(crate::State::INVULNERABLE)
            .union(crate::State::DEBUFF_IMMUNE)
            .union(crate::State::MAGIC_IMMUNE)
            .union(crate::State::ROOTED)
            .union(crate::State::DISARMED)
            .union(crate::State::MUTED)
            .union(crate::State::PHASED),
    )),
    effect!(debuff, TUSK_TAG_TEAM),
    effect!(dispellable_debuff, TUSK_TAG_TEAM_SLOW).with_stat(stats::tag_team_slow),
    EffectDef {
        dispellable: true,
        ..effect!(buff, TUSK_DRINKING_BUDDIES_BUFF).with_stat(stats::drinking_buddies)
    },
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TUSK_WALRUS_KICK_AIR).with_states(crate::StateRow::always(
            crate::State::STUNNED.union(crate::State::PHASED),
        ))
    },
    effect!(dispellable_debuff, TUSK_WALRUS_KICK_SLOW).with_stat(stats::walrus_kick_slow),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TUSK_WALRUS_PUNCH_AIR).with_states(crate::StateRow::always(
            crate::State::STUNNED.union(crate::State::PHASED),
        ))
    },
    effect!(dispellable_debuff, TUSK_WALRUS_PUNCH_SLOW),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, BITTER_CHILL, None),
    ABILITIES,
    EFFECTS
);
