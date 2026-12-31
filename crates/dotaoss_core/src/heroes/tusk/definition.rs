pub const ICE_SHARDS_DATA: &AbilityData = &data::TUSK_ICE_SHARDS;
pub const SNOWBALL_DATA: &AbilityData = &data::TUSK_SNOWBALL;
pub const TAG_TEAM_DATA: &AbilityData = &data::TUSK_TAG_TEAM;
pub const DRINKING_BUDDIES_DATA: &AbilityData = &data::TUSK_DRINKING_BUDDIES;
pub const WALRUS_KICK_DATA: &AbilityData = &data::TUSK_WALRUS_KICK;
pub const WALRUS_PUNCH_DATA: &AbilityData = &data::TUSK_WALRUS_PUNCH;
pub const LAUNCH_SNOWBALL_DATA: &AbilityData = &data::TUSK_LAUNCH_SNOWBALL;
pub const BITTER_CHILL_DATA: &AbilityData = &data::TUSK_BITTER_CHILL;
pub const TUSK: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_TUSK, 640);
/// How far apart Drinking Buddies leaves the two it pulls together (Dota 7.42a, build 7029).
pub const DRINKING_BUDDIES_GAP: i32 = 96;
/// How often the pocket of Ice Shards damages whoever stands in it (Dota 7.42a, build 7029).
pub const ICE_SHARDS_POCKET_INTERVAL: crate::Ms = crate::Ms(1_000);
pub const ICE_SHARDS: AbilityDef = ability_from_data(
        AbilityId::ICE_SHARDS,
        &data::TUSK_ICE_SHARDS,
    )
    .with_range(0);
pub const SNOWBALL: AbilityDef = ability_from_data(
        AbilityId::SNOWBALL,
        &data::TUSK_SNOWBALL,
    )
    .with_block(BlockTiming::Impact);
pub const TAG_TEAM: AbilityDef = ability_from_data(
    AbilityId::TAG_TEAM,
    &data::TUSK_TAG_TEAM,
);
pub const DRINKING_BUDDIES: AbilityDef = ability_from_data(
        AbilityId::DRINKING_BUDDIES,
        &data::TUSK_DRINKING_BUDDIES,
    )
    .with_shard(true)
    .with_hidden(false);
pub const WALRUS_KICK: AbilityDef = ability_from_data(
        AbilityId::WALRUS_KICK,
        &data::TUSK_WALRUS_KICK,
    )
    .with_scepter(true)
    .with_hidden(false)
    .with_block(BlockTiming::Cast);
pub const WALRUS_PUNCH: AbilityDef = ability_from_data(
        AbilityId::WALRUS_PUNCH,
        &data::TUSK_WALRUS_PUNCH,
    )
    .with_attack_windup();
pub const LAUNCH_SNOWBALL: AbilityDef = ability_from_data(
        AbilityId::LAUNCH_SNOWBALL,
        &data::TUSK_LAUNCH_SNOWBALL,
    )
    .with_hidden(false);
pub const BITTER_CHILL: AbilityDef = ability_from_data(
    AbilityId::BITTER_CHILL,
    &data::TUSK_BITTER_CHILL,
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
    debuff(EffectId::TUSK_BITTER_CHILL_SLOW.0, "modifier_tusk_tag_team_attack_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bitter_chill_slow),
    dispellable_debuff(EffectId::TUSK_ICE_SHARDS_SLOW.0, "modifier_tusk_frozen_sigil", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ice_shards_slow),
    buff(EffectId::TUSK_SNOWBALL_MOVEMENT.0, "modifier_tusk_snowball_movement", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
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
            ),),
    debuff(EffectId::TUSK_TAG_TEAM.0, "modifier_tusk_tag_team", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::TUSK_TAG_TEAM_SLOW.0, "modifier_tusk_tag_team_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::tag_team_slow),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::TUSK_DRINKING_BUDDIES_BUFF.0, "modifier_tusk_drinking_buddies_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::drinking_buddies),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::TUSK_WALRUS_KICK_AIR.0, "modifier_tusk_walrus_kick_air_time", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(
                    crate::State::STUNNED.union(crate::State::PHASED),
                ),),
    dispellable_debuff(EffectId::TUSK_WALRUS_KICK_SLOW.0, "modifier_tusk_walrus_kick_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::walrus_kick_slow),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::TUSK_WALRUS_PUNCH_AIR.0, "modifier_tusk_walrus_punch_air_time", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(
                    crate::State::STUNNED.union(crate::State::PHASED),
                ),),
    dispellable_debuff(EffectId::TUSK_WALRUS_PUNCH_SLOW.0, "modifier_tusk_walrus_punch_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::TUSK_TAG_TEAM_AURA.0, "modifier_tusk_tag_team_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::TUSK_SNOWBALL_TARGET.0, "modifier_tusk_snowball_target", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::TUSK_SNOWBALL_VISIBLE.0, "modifier_tusk_snowball_visible", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::TUSK,
        key: data::NPC_DOTA_HERO_TUSK.key,
        unit: &TUSK,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::BITTER_CHILL),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TUSK,
    ability_data: data::ABILITY_ROWS,
};
