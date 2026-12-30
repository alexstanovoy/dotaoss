pub const MORPHLING: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_MORPHLING, 500);
pub const WAVEFORM: AbilityDef = ability_from_data(
        AbilityId::WAVEFORM,
        &data::MORPHLING_WAVEFORM,
    )
    .with_cast_range(CastRange::Value(&data::MORPHLING_WAVEFORM_V.ability_cast_range));
pub const ADAPTIVE_STRIKE: AbilityDef = ability_from_data(
        AbilityId::ADAPTIVE_STRIKE,
        &data::MORPHLING_ADAPTIVE_STRIKE_AGI,
    )
    .with_block(BlockTiming::Impact);
/// A toggle with no cast point, so it acts at once. Aghanim's Shard lets both shifts start
/// while stunned; the cast refuses a stunned Morphling without one (`castable_while_stunned`).
pub const ATTRIBUTE_SHIFT_AGI: AbilityDef = ability_from_data(
        AbilityId::ATTRIBUTE_SHIFT_AGI,
        &data::MORPHLING_MORPH_AGI,
    )
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_cast_while_stunned(true);
/// The Strength shift learns with the Agility one and shows beside it.
pub const ATTRIBUTE_SHIFT_STR: AbilityDef = ability_from_data(
        AbilityId::ATTRIBUTE_SHIFT_STR,
        &data::MORPHLING_MORPH_STR,
    )
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_cast_while_stunned(true)
    .with_hidden(true);
/// Morph targets an enemy hero (Dota 7.42a build 6997 refuses allied heroes and illusions).
///
/// With Aghanim's Scepter, Morph echoes copied unit-targeted spells.
pub const MORPH: AbilityDef = ability_from_data(
        AbilityId::MORPH,
        &data::MORPHLING_REPLICATE,
    )
    .with_reflect(crate::ReflectPolicy::Ignore)
    .with_block(crate::BlockTiming::Cast)
    .with_targets(crate::TargetFilter::of(&[dotaoss_proto::UnitKind::Hero], false))
    .with_target_team(crate::TargetTeam::Enemy)
    .with_target_flags(crate::TargetFlags::NOT_ILLUSIONS)
    .unstealable();
pub const MORPH_REPLICATE: AbilityDef = ability_from_data(
        AbilityId::MORPH_REPLICATE,
        &data::MORPHLING_MORPH_REPLICATE,
    )
    .unstealable();
pub const EBB_AND_FLOW: AbilityDef = ability_from_data(
    AbilityId::EBB_AND_FLOW,
    &data::MORPHLING_EBB_AND_FLOW,
);
/// The HUD slots of Oracle B17: Waveform 0, Adaptive Strike 1, an empty 2, the two shifts at
/// 3 and 4, and Morph (or its toggle) at 5.
pub const SHIFT_HUD: [u8; 2] = [3, 4];
pub const MORPH_HUD: u8 = 5;
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::MORPHLING,
    key: data::NPC_DOTA_HERO_MORPHLING.key,
    unit: &MORPHLING,
    abilities: &[
        AbilityId::WAVEFORM,
        AbilityId::ADAPTIVE_STRIKE,
        AbilityId::ATTRIBUTE_SHIFT_AGI,
        AbilityId::ATTRIBUTE_SHIFT_STR,
        AbilityId::MORPH,
        AbilityId::MORPH_REPLICATE,
        AbilityId::EBB_AND_FLOW,
    ],
    innate: Some(AbilityId::EBB_AND_FLOW),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::WAVEFORM.0, "modifier_morphling_waveform", crate::EffectPolicy {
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
                    .union(crate::State::PHASED)
                    .union(crate::State::HIDDEN_BODY),
            ),),
    EffectDef {
    kept_through_death: true,
    ..buff(EffectId::ATTRIBUTE_SHIFT.0, "modifier_morphling_morph", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    buff(EffectId::ATTRIBUTE_SHIFT_AGI.0, "modifier_morphling_morph_agi", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::ATTRIBUTE_SHIFT_STR.0, "modifier_morphling_morph_str", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::MORPH.0, "modifier_morphling_replicate_manager", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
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
        WAVEFORM,
        ADAPTIVE_STRIKE,
        ATTRIBUTE_SHIFT_AGI,
        ATTRIBUTE_SHIFT_STR,
        MORPH,
        MORPH_REPLICATE,
        EBB_AND_FLOW,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_MORPHLING,
    ability_data: data::ABILITY_ROWS,
};
