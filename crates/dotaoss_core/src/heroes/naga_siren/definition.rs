pub const NAGA_SIREN: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_NAGA_SIREN,
    500,
);
pub const MIRROR_IMAGE: AbilityDef = ability_from_data(
    AbilityId::MIRROR_IMAGE,
    &data::NAGA_SIREN_MIRROR_IMAGE,
);
pub const ENSNARE: AbilityDef = ability_from_data(
        AbilityId::ENSNARE,
        &data::NAGA_SIREN_ENSNARE,
    )
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::Value(&data::NAGA_SIREN_ENSNARE_V.ability_cast_range));
pub const RIP_TIDE: AbilityDef = ability_from_data(
    AbilityId::RIP_TIDE,
    &data::NAGA_SIREN_RIP_TIDE,
);
pub const REEL_IN: AbilityDef = ability_from_data(
        AbilityId::REEL_IN,
        &data::NAGA_SIREN_REEL_IN,
    )
    .with_hidden(false);
const REEL_IN_AD: AbilityDef = AbilityDef {
    key: "naga_siren_reel_in_ad",
    ..ability_from_data(AbilityId::REEL_IN_AD, &data::NAGA_SIREN_REEL_IN)
        .with_hidden(true)
        .with_behavior_flags(crate::Behavior::ALT_CASTABLE)
};
pub const EELSKIN: AbilityDef = ability_from_data(
        AbilityId::EELSKIN,
        &data::NAGA_SIREN_EELSKIN,
    )
    .with_granted_at(1);
pub const SONG_OF_THE_SIREN: AbilityDef = ability_from_data(
    AbilityId::SONG_OF_THE_SIREN,
    &data::NAGA_SIREN_SONG_OF_THE_SIREN,
);
pub const SONG_OF_THE_SIREN_CANCEL: AbilityDef = ability_from_data(
    AbilityId::SONG_OF_THE_SIREN_CANCEL,
    &data::NAGA_SIREN_SONG_OF_THE_SIREN_CANCEL,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::NAGA_SIREN,
    key: data::NPC_DOTA_HERO_NAGA_SIREN.key,
    unit: &NAGA_SIREN,
    abilities: &[
        AbilityId::MIRROR_IMAGE,
        AbilityId::ENSNARE,
        AbilityId::RIP_TIDE,
        AbilityId::REEL_IN,
        AbilityId::EELSKIN,
        AbilityId::SONG_OF_THE_SIREN,
        AbilityId::SONG_OF_THE_SIREN_CANCEL,
    ],
    innate: Some(AbilityId::EELSKIN),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::NAGA_EELSKIN.0, "modifier_naga_siren_eelskin", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::eelskin),
    buff(EffectId::MIRROR_IMAGE_INVULN.0, "modifier_naga_siren_mirror_image", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::INVULNERABLE
                    .union(crate::State::STUNNED)
                    .union(crate::State::DISARMED)
                    .union(crate::State::OUT_OF_GAME)
                    .union(crate::State::HIDDEN_BODY)
                    .union(crate::State::CONCEALED)
                    .union(crate::State::TRUESIGHT_IMMUNE)
                    .union(crate::State::PHASED),
            ),),
    dispellable_debuff(EffectId::ENSNARE.0, "modifier_naga_siren_ensnare", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::ROOTED)),
    debuff(EffectId::REEL_IN.0, "modifier_naga_siren_reel_in", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::RIP_TIDE.0, "modifier_naga_siren_rip_tide", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::rip_tide),
    buff(EffectId::NAGA_RIPTIDE_COUNTER.0, "modifier_naga_riptide_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SONG_OF_THE_SIREN_AURA.0, "modifier_naga_siren_song_of_the_siren_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::SONG_OF_THE_SIREN.0, "modifier_naga_siren_song_of_the_siren", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(12) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                    crate::State::STUNNED
                        .union(crate::State::ROOTED)
                        .union(crate::State::DISARMED),
                ),),
    buff(EffectId::SONG_OF_THE_SIREN_HEALING.0, "modifier_naga_siren_song_of_the_siren_healing", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        MIRROR_IMAGE,
        ENSNARE,
        RIP_TIDE,
        REEL_IN,
        REEL_IN_AD,
        EELSKIN,
        SONG_OF_THE_SIREN,
        SONG_OF_THE_SIREN_CANCEL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_NAGA_SIREN,
    ability_data: data::ABILITY_ROWS,
};
