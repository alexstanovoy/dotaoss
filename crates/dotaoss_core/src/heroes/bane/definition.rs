pub const BANE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_BANE, 700);
pub const ENFEEBLE: AbilityDef = ability_from_data(
        AbilityId::ENFEEBLE,
        &data::BANE_ENFEEBLE,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::BANE_ENFEEBLE.cast_range));
pub const BRAIN_SAP: AbilityDef = ability_from_data(
        AbilityId::BRAIN_SAP,
        &data::BANE_BRAIN_SAP,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Value(&data::BANE_BRAIN_SAP_V.ability_cast_range));
pub const NIGHTMARE: AbilityDef = ability_from_data(
        AbilityId::NIGHTMARE,
        &data::BANE_NIGHTMARE,
    )
    .with_aim(dotaoss_proto::Aim::Vector)
    .with_block(BlockTiming::Cast)
    .with_at_an_enemy(false)
    .with_cast_range(CastRange::Levels(data::BANE_NIGHTMARE.cast_range));
pub const NIGHTMARE_END: AbilityDef = AbilityDef {
    behavior: (ability_from_data(AbilityId::NIGHTMARE_END, &data::BANE_NIGHTMARE_END)
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_cast_while_stunned(true))
        .behavior
        .without(crate::Behavior::TOGGLE),
    ..ability_from_data(AbilityId::NIGHTMARE_END, &data::BANE_NIGHTMARE_END)
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_cast_while_stunned(true)
};
pub const FIENDS_GRIP: AbilityDef = AbilityDef {
    resisted_channel: true,
    ..ability_from_data(AbilityId::FIENDS_GRIP, &data::BANE_FIENDS_GRIP)
        .with_block(BlockTiming::Cast)
};
pub const ICHOR_OF_NYCTASHA: AbilityDef = ability_from_data(
    AbilityId::ICHOR_OF_NYCTASHA,
    &data::BANE_ICHOR_OF_NYCTASHA,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BANE,
    key: data::NPC_DOTA_HERO_BANE.key,
    unit: &BANE,
    abilities: &[
        AbilityId::ENFEEBLE,
        AbilityId::BRAIN_SAP,
        AbilityId::NIGHTMARE,
        AbilityId::NIGHTMARE_END,
        AbilityId::FIENDS_GRIP,
        AbilityId::ICHOR_OF_NYCTASHA,
    ],
    innate: Some(AbilityId::ICHOR_OF_NYCTASHA),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::BANE_ENFEEBLE.0, "modifier_bane_enfeeble_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateAndFinal,
}).with_stat(stats::enfeeble),
    dispellable_debuff(EffectId::BANE_NIGHTMARE_INVULN.0, "modifier_bane_nightmare_invulnerable", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::INVULNERABLE)),
    dispellable_debuff(EffectId::BANE_NIGHTMARE.0, "modifier_bane_nightmare", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::STUNNED
                    .union(crate::State::ROOTED)
                    .union(crate::State::DISARMED)
                    .union(crate::State::PHASED),
            ),),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::BANE_FIENDS_GRIP.0, "modifier_bane_fiends_grip", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(crate::State::STUNNED)),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::BANE_FIENDS_GRIP_ILLUSION.0, "modifier_bane_fiends_grip_cast_illusion", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(crate::State::STUNNED)),
    EffectDef {
    harmful: true,
    ..gathered(EffectId::BANE_ICHOR_DEBUFF.0, "modifier_bane_ichor_of_nyctasha_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ENFEEBLE,
        BRAIN_SAP,
        NIGHTMARE,
        NIGHTMARE_END,
        FIENDS_GRIP,
        ICHOR_OF_NYCTASHA,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BANE,
    ability_data: data::ABILITY_ROWS,
};
