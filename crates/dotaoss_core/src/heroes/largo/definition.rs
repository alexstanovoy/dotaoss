pub const LARGO: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LARGO, 550);
pub const CATCHY_LICK: AbilityDef = ability_from_data(
        AbilityId::CATCHY_LICK,
        &data::LARGO_CATCHY_LICK,
    )
    .with_block(BlockTiming::Cast)
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_cast_range(CastRange::Value(&data::LARGO_CATCHY_LICK_V.ability_cast_range));
pub const FROGSTOMP: AbilityDef = ability_from_data(
    AbilityId::FROGSTOMP,
    &data::LARGO_FROGSTOMP,
);
pub const CROAK_OF_GENIUS: AbilityDef = ability_from_data(
        AbilityId::CROAK_OF_GENIUS,
        &data::LARGO_CROAK_OF_GENIUS,
    )
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const AMPHIBIAN_RHAPSODY: AbilityDef = ability_from_data(
    AbilityId::AMPHIBIAN_RHAPSODY,
    &data::LARGO_AMPHIBIAN_RHAPSODY,
);
pub const SONG_FIGHT_SONG: AbilityDef = ability_from_data(
        AbilityId::LARGO_SONG_FIGHT_SONG,
        &data::LARGO_SONG_FIGHT_SONG,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const SONG_DOUBLE_TIME: AbilityDef = ability_from_data(
        AbilityId::LARGO_SONG_DOUBLE_TIME,
        &data::LARGO_SONG_DOUBLE_TIME,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const SONG_GOOD_VIBRATIONS: AbilityDef = ability_from_data(
        AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
        &data::LARGO_SONG_GOOD_VIBRATIONS,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const ENCORE: AbilityDef = ability_from_data(AbilityId::ENCORE, &data::LARGO_ENCORE);
pub const ABILITIES: &[AbilityDef] = &[
    CATCHY_LICK,
    FROGSTOMP,
    CROAK_OF_GENIUS,
    AMPHIBIAN_RHAPSODY,
    SONG_FIGHT_SONG,
    SONG_DOUBLE_TIME,
    SONG_GOOD_VIBRATIONS,
    ENCORE,
];
pub const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::LARGO_CATCHY_LICK_BUFF.0, "modifier_largo_catchy_lick_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::catchy_lick_buff),
    dispellable_debuff(EffectId::LARGO_FROGSTOMP_SLOW.0, "modifier_largo_frogstomp_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::frogstomp_slow),
    fleeting(EffectId::LARGO_CROAK_OF_GENIUS_BUFF.0, "modifier_largo_croak_of_genius_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::LARGO_CROAK_OF_GENIUS_DEBUFF.0, "modifier_largo_croak_of_genius_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LARGO_AMPHIBIAN_RHAPSODY.0, "modifier_largo_amphibian_rhapsody_self", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LARGO_GROOVIN.0, "modifier_largo_groovin", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::groovin),
    buff(EffectId::LARGO_GROOVIN_ALLY_ARMOR.0, "modifier_largo_amphibian_rhapsody_ambient_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::groovin_ally_armor),
    fleeting(EffectId::LARGO_FIGHT_SONG_BUFF.0, "modifier_largo_song_attack_burst", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::fight_song_buff),
    fleeting(EffectId::LARGO_DOUBLE_TIME_BUFF.0, "modifier_largo_song_speed_burst", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::double_time_buff),
    fleeting(EffectId::LARGO_DOUBLE_TIME_SLOWRES.0, "modifier_largo_song_speed_burst_slowres", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::double_time_slowres),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LARGO,
    key: "npc_dota_hero_largo",
    unit: &LARGO,
    abilities: &[
        AbilityId::CATCHY_LICK,
        AbilityId::FROGSTOMP,
        AbilityId::CROAK_OF_GENIUS,
        AbilityId::AMPHIBIAN_RHAPSODY,
        AbilityId::LARGO_SONG_FIGHT_SONG,
        AbilityId::LARGO_SONG_DOUBLE_TIME,
        AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
        AbilityId::ENCORE,
    ],
    innate: Some(AbilityId::ENCORE),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LARGO,
    ability_data: data::ABILITY_ROWS,
};
