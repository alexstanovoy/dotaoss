pub const RINGMASTER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_RINGMASTER,
    500,
);
pub const TAME_THE_BEASTS: AbilityDef = ability_from_data(
    AbilityId::TAME_THE_BEASTS,
    &data::RINGMASTER_TAME_THE_BEASTS,
);
pub const ESCAPE_ACT: AbilityDef = ability_from_data(
        AbilityId::ESCAPE_ACT,
        &data::RINGMASTER_THE_BOX,
    )
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const IMPALEMENT_ARTS: AbilityDef = ability_from_data(
    AbilityId::IMPALEMENT_ARTS,
    &data::RINGMASTER_IMPALEMENT,
);
pub const EMPTY_SOUVENIR: AbilityDef = ability_from_data(
        AbilityId::EMPTY_SOUVENIR,
        &data::RINGMASTER_EMPTY_SOUVENIR,
    )
    .with_hidden(false)
    .with_granted_at(1);
pub const SPOTLIGHT: AbilityDef = ability_from_data(
        AbilityId::SPOTLIGHT,
        &data::RINGMASTER_SPOTLIGHT,
    )
    .with_shard(true)
    .with_hidden(false);
pub const WHEEL_OF_WONDER: AbilityDef = ability_from_data(
        AbilityId::WHEEL_OF_WONDER,
        &data::RINGMASTER_WHEEL,
    )
    .with_cast_range(CastRange::Value(&data::RINGMASTER_WHEEL_V.ability_cast_range));
pub const TAME_THE_BEASTS_CRACK: AbilityDef = ability_from_data(
        AbilityId::TAME_THE_BEASTS_CRACK,
        &data::RINGMASTER_TAME_THE_BEASTS_CRACK,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const DARK_CARNIVAL_SOUVENIRS: AbilityDef = ability_from_data(
    AbilityId::DARK_CARNIVAL_SOUVENIRS,
    &data::RINGMASTER_DARK_CARNIVAL_SOUVENIRS,
);
pub const FUNHOUSE_MIRROR: AbilityDef = ability_from_data(
        AbilityId::FUNHOUSE_MIRROR,
        &data::RINGMASTER_FUNHOUSE_MIRROR,
    )
    .with_hidden(false)
    .with_granted_at(1);
pub const STRONGMAN_TONIC: AbilityDef = ability_from_data(
        AbilityId::STRONGMAN_TONIC,
        &data::RINGMASTER_STRONGMAN_TONIC,
    )
    .with_hidden(false)
    .with_granted_at(1)
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const WHOOPEE_CUSHION: AbilityDef = ability_from_data(
        AbilityId::WHOOPEE_CUSHION,
        &data::RINGMASTER_WHOOPEE_CUSHION,
    )
    .with_hidden(false)
    .with_granted_at(1);
pub const SUMMON_UNICYCLE: AbilityDef = ability_from_data(
        AbilityId::SUMMON_UNICYCLE,
        &data::RINGMASTER_SUMMON_UNICYCLE,
    )
    .with_hidden(false)
    .with_granted_at(1);
pub const ABILITIES: &[AbilityDef] = &[
    TAME_THE_BEASTS,
    ESCAPE_ACT,
    IMPALEMENT_ARTS,
    EMPTY_SOUVENIR,
    SPOTLIGHT,
    WHEEL_OF_WONDER,
    TAME_THE_BEASTS_CRACK,
    DARK_CARNIVAL_SOUVENIRS,
    FUNHOUSE_MIRROR,
    STRONGMAN_TONIC,
    WHOOPEE_CUSHION,
    SUMMON_UNICYCLE,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::RINGMASTER_WHIP_FEAR.0, "modifier_ringmaster_tame_the_beasts_fear", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::FEARED.union(crate::State::PHASED)),),
    buff(EffectId::RINGMASTER_WHIP_CHANNEL.0, "modifier_ringmaster_tame_the_beasts", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::whip_channel).with_states(crate::StateRow::always(
                crate::State::DEBUFF_IMMUNE.union(crate::State::MAGIC_IMMUNE),
            ),),
    fleeting(EffectId::RINGMASTER_ESCAPE_ACT.0, "modifier_ringmaster_the_box_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::escape_act).with_states(crate::StateRow::always(
                crate::State::PHASED
                    .union(crate::State::SILENCED)
                    .union(crate::State::MUTED)
                    .union(crate::State::DISARMED),
            ),),
    dispellable_debuff(EffectId::RINGMASTER_IMPALEMENT_BLEED.0, "modifier_ringmaster_impalement_bleed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::impalement_slow),
    dispellable_debuff(EffectId::RINGMASTER_IMPALEMENT_SLOW.0, "modifier_ringmaster_impalement_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::impalement_slow),
    debuff(EffectId::RINGMASTER_SPOTLIGHT_DEBUFF.0, "modifier_ringmaster_spotlight_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spotlight_debuff),
    debuff(EffectId::RINGMASTER_WHEEL_MESMERIZE.0, "modifier_ringmaster_wheel_mesmerize_facing", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_steers_movement().with_states(crate::StateRow::always(
                crate::State::SILENCED
                    .union(crate::State::MUTED)
                    .union(crate::State::DISARMED)
                    .union(crate::State::PHASED),
            ),),
    debuff(EffectId::RINGMASTER_WHEEL_SLOW.0, "modifier_ringmaster_wheel_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wheel_slow),
    fleeting(EffectId::RINGMASTER_STRONGMAN_TONIC.0, "modifier_ringmaster_strongman_tonic_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::strongman_tonic),
    debuff(EffectId::RINGMASTER_WHOOPEE_CUSHION_SLOW.0, "modifier_ringmaster_whoopee_cushion_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::whoopee_cushion_slow),
    buff(EffectId::RINGMASTER_UNICYCLE.0, "modifier_ringmaster_unicycle_movement", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    gathered(EffectId::RINGMASTER_SOUVENIR_CHARGES.0, "modifier_ringmaster_souvenir_charges", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::RINGMASTER_WHEEL_MESMERIZE_PULL.0, "modifier_ringmaster_wheel_mesmerize_pull", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_steers_movement().with_states(crate::StateRow::always(
                crate::State::SILENCED
                    .union(crate::State::MUTED)
                    .union(crate::State::DISARMED)
                    .union(crate::State::PHASED),
            ),),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::RINGMASTER,
    key: "npc_dota_hero_ringmaster",
    unit: &RINGMASTER,
    abilities: &[
        AbilityId::TAME_THE_BEASTS,
        AbilityId::ESCAPE_ACT,
        AbilityId::IMPALEMENT_ARTS,
        AbilityId::EMPTY_SOUVENIR,
        AbilityId::SPOTLIGHT,
        AbilityId::WHEEL_OF_WONDER,
        AbilityId::TAME_THE_BEASTS_CRACK,
        AbilityId::DARK_CARNIVAL_SOUVENIRS,
    ],
    innate: Some(AbilityId::DARK_CARNIVAL_SOUVENIRS),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_RINGMASTER,
    ability_data: data::ABILITY_ROWS,
};
