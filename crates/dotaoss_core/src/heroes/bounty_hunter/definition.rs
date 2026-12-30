pub const SHURIKEN_TOSS_DATA: &AbilityData = &data::BOUNTY_HUNTER_SHURIKEN_TOSS;
pub const JINADA_DATA: &AbilityData = &data::BOUNTY_HUNTER_JINADA;
pub const WIND_WALK_DATA: &AbilityData = &data::BOUNTY_HUNTER_WIND_WALK;
pub const WIND_WALK_ALLY_DATA: &AbilityData = &data::BOUNTY_HUNTER_WIND_WALK_ALLY;
pub const BIG_GAME_HUNTER_DATA: &AbilityData = &data::BOUNTY_HUNTER_BIG_GAME_HUNTER;
pub const TRACK_DATA: &AbilityData = &data::BOUNTY_HUNTER_TRACK;
pub const BOUNTY_HUNTER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_BOUNTY_HUNTER,
    590,
);
pub const SHURIKEN_TOSS: AbilityDef = ability_from_data(
        AbilityId::SHURIKEN_TOSS,
        &data::BOUNTY_HUNTER_SHURIKEN_TOSS,
    )
    .with_block(BlockTiming::Impact)
    .with_cast_range(
        CastRange::Value(&data::BOUNTY_HUNTER_SHURIKEN_TOSS_V.ability_cast_range),
    );
pub const JINADA: AbilityDef = ability_from_data(
        AbilityId::JINADA,
        &data::BOUNTY_HUNTER_JINADA,
    )
    .with_attack_windup();
pub const SHADOW_WALK: AbilityDef = ability_from_data(
    AbilityId::SHADOW_WALK,
    &data::BOUNTY_HUNTER_WIND_WALK,
);
pub const FRIENDLY_SHADOW: AbilityDef = ability_from_data(
        AbilityId::FRIENDLY_SHADOW,
        &data::BOUNTY_HUNTER_WIND_WALK_ALLY,
    )
    .with_shard(true)
    .with_hidden(false);
pub const BIG_GAME_HUNTER: AbilityDef = ability_from_data(
    AbilityId::BIG_GAME_HUNTER,
    &data::BOUNTY_HUNTER_BIG_GAME_HUNTER,
);
pub const TRACK: AbilityDef = ability_from_data(
        AbilityId::TRACK,
        &data::BOUNTY_HUNTER_TRACK,
    )
    .with_block(BlockTiming::Cast);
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
    buff(EffectId::BOUNTY_HUNTER_WIND_WALK.0, "modifier_bounty_hunter_wind_walk", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wind_walk),
    dispellable_debuff(EffectId::BOUNTY_HUNTER_WIND_WALK_SLOW.0, "modifier_bounty_hunter_wind_walk_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wind_walk_slow),
    dispellable_debuff(EffectId::BOUNTY_HUNTER_TRACK.0, "modifier_bounty_hunter_track", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(400, true).with_stat(stats::track),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::BOUNTY_HUNTER,
        key: data::NPC_DOTA_HERO_BOUNTY_HUNTER.key,
        unit: &BOUNTY_HUNTER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::BIG_GAME_HUNTER),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BOUNTY_HUNTER,
    ability_data: data::ABILITY_ROWS,
};
