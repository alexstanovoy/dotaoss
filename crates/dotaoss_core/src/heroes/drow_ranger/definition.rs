data_refs!(
    FROST_ARROWS_DATA = DROW_RANGER_FROST_ARROWS,
    GUST_DATA = DROW_RANGER_WAVE_OF_SILENCE,
    MULTISHOT_DATA = DROW_RANGER_MULTISHOT,
    GLACIER_DATA = DROW_RANGER_GLACIER,
    PRECISION_AURA_DATA = DROW_RANGER_TRUESHOT,
    MARKSMANSHIP_DATA = DROW_RANGER_MARKSMANSHIP,
);

unit!(500);

pub const FROST_ARROWS: AbilityDef =
    ability_from_data(AbilityId::FROST_ARROWS, FROST_ARROWS_DATA).with_attack_windup();

pub const GUST: AbilityDef = ability_from_data(AbilityId::GUST, GUST_DATA);

pub const MULTISHOT: AbilityDef = AbilityDef {
    behavior: crate::Behavior::POINT.and(crate::Behavior::DIRECTIONAL),
    duration: 0,
    channel: crate::ChannelPolicy {
        move_speed_pct: 65,
        allows_items: true,
    },
    ..ability_from_data(AbilityId::MULTISHOT, MULTISHOT_DATA)
};

pub const GLACIER: AbilityDef = ability_from_data(AbilityId::GLACIER, GLACIER_DATA)
    .with_shard(true)
    .with_hidden(false);

pub const PRECISION_AURA: AbilityDef =
    ability_from_data(AbilityId::PRECISION_AURA, PRECISION_AURA_DATA);

pub const MARKSMANSHIP: AbilityDef = ability_from_data(AbilityId::MARKSMANSHIP, MARKSMANSHIP_DATA);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::FROST_ARROWS,
    AbilityId::GUST,
    AbilityId::MULTISHOT,
    AbilityId::GLACIER,
    AbilityId::MARKSMANSHIP,
    AbilityId::PRECISION_AURA,
];

const ABILITIES: &[AbilityDef] = &[
    FROST_ARROWS,
    GUST,
    MULTISHOT,
    GLACIER,
    MARKSMANSHIP,
    PRECISION_AURA,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, FROST_ARROWS_SLOW).with_stat(stats::frost_arrows_slow),
    effect!(dispellable_debuff, FROST_ARROWS_HYPOTHERMIA).with_stat(stats::frost_arrows_hypothermia),
    effect!(dispellable_debuff, FROST_ARROWS_HYPOTHERMIA_SLOW).with_stat(stats::frost_arrows_hypothermia_slow),
    effect!(dispellable_debuff, GUST_SILENCE),
    effect!(fleeting, GUST_SELF_BUFF).with_stat(stats::gust_self_buff),
    effect!(buff, MULTISHOT_CHANNEL),
    // Dota phases Drow on her hill.
    effect!(buff, GLACIER_HILLTOP)
        .with_stat(stats::glacier_hilltop)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(buff, PRECISION_AURA_BUFF).with_stat(stats::precision_aura_buff),
    effect!(buff, MARKSMANSHIP_ACTIVE),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, PRECISION_AURA, None),
    ABILITIES,
    EFFECTS
);
