pub const HOODWINK: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_HOODWINK, 400);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::HOODWINK,
    key: "npc_dota_hero_hoodwink",
    unit: &HOODWINK,
    abilities: &[
        AbilityId::HOODWINK_ACORN_SHOT,
        AbilityId::HOODWINK_BUSHWHACK,
        AbilityId::HOODWINK_SCURRY,
        AbilityId::HOODWINK_DECOY,
        AbilityId::HOODWINK_HUNTERS_BOOMERANG,
        AbilityId::HOODWINK_SHARPSHOOTER,
        AbilityId::HOODWINK_SHARPSHOOTER_RELEASE,
        AbilityId::HOODWINK_MISTWOODS_WAYFARER,
    ],
    innate: Some(AbilityId::HOODWINK_MISTWOODS_WAYFARER),
    talents: None,
};
pub const HOODWINK_ACORN_SHOT: AbilityDef = ability_from_data(
        AbilityId::HOODWINK_ACORN_SHOT,
        &data::HOODWINK_ACORN_SHOT,
    )
    .with_aim(Aim::Point)
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_block(crate::BlockTiming::Impact)
    .with_cast_range(CastRange::Levels(data::HOODWINK_ACORN_SHOT.cast_range));
pub const HOODWINK_BUSHWHACK: AbilityDef = ability_from_data(
    AbilityId::HOODWINK_BUSHWHACK,
    &data::HOODWINK_BUSHWHACK,
);
pub const HOODWINK_SCURRY: AbilityDef = ability_from_data(
    AbilityId::HOODWINK_SCURRY,
    &data::HOODWINK_SCURRY,
);
pub const HOODWINK_DECOY: AbilityDef = ability_from_data(
        AbilityId::HOODWINK_DECOY,
        &data::HOODWINK_DECOY,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const HOODWINK_HUNTERS_BOOMERANG: AbilityDef = ability_from_data(
        AbilityId::HOODWINK_HUNTERS_BOOMERANG,
        &data::HOODWINK_HUNTERS_BOOMERANG,
    )
    .with_shard(true)
    .with_hidden(false)
    .with_aim(Aim::Point)
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_block(crate::BlockTiming::Impact);
pub const HOODWINK_SHARPSHOOTER: AbilityDef = ability_from_data(
    AbilityId::HOODWINK_SHARPSHOOTER,
    &data::HOODWINK_SHARPSHOOTER,
);
pub const HOODWINK_SHARPSHOOTER_RELEASE: AbilityDef = ability_from_data(
        AbilityId::HOODWINK_SHARPSHOOTER_RELEASE,
        &data::HOODWINK_SHARPSHOOTER_RELEASE,
    )
    .with_hidden(false)
    .with_ultimate(true)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const HOODWINK_MISTWOODS_WAYFARER: AbilityDef = ability_from_data(
        AbilityId::HOODWINK_MISTWOODS_WAYFARER,
        &data::HOODWINK_MISTWOODS_WAYFARER,
    )
    .with_hidden(false);
pub const ABILITIES: &[AbilityDef] = &[
    HOODWINK_ACORN_SHOT,
    HOODWINK_BUSHWHACK,
    HOODWINK_SCURRY,
    HOODWINK_DECOY,
    HOODWINK_HUNTERS_BOOMERANG,
    HOODWINK_SHARPSHOOTER,
    HOODWINK_SHARPSHOOTER_RELEASE,
    HOODWINK_MISTWOODS_WAYFARER,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::HOODWINK_ACORN_SHOT_SLOW.0, "modifier_hoodwink_acorn_shot_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::acorn_shot_slow),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::HOODWINK_BUSHWHACK_TRAP.0, "modifier_hoodwink_bushwhack_trap", crate::EffectPolicy {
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
    fleeting(EffectId::HOODWINK_SCURRY_ACTIVE.0, "modifier_hoodwink_scurry_active", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::scurry_active).with_states(crate::StateRow::always(crate::State::PHASED)),
    buff(EffectId::HOODWINK_DECOY_INVIS.0, "modifier_hoodwink_decoy_invisibility", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::decoy_invis).with_states(crate::StateRow::always(crate::State::INVISIBLE.union(crate::State::PHASED)),),
    buff(EffectId::HOODWINK_DECOY_ILLUSION.0, "modifier_hoodwink_decoy_illusion", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::HOODWINK_BOOMERANG_MARK.0, "modifier_hoodwink_boomerang_mark", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::boomerang_mark),
    buff(EffectId::HOODWINK_SHARPSHOOTER_WINDUP.0, "modifier_hoodwink_sharpshooter_windup", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::DISARMED.union(crate::State::PHASED)),),
    dispellable_debuff(EffectId::HOODWINK_SHARPSHOOTER_DEBUFF.0, "modifier_hoodwink_sharpshooter_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::sharpshooter_debuff).with_states(crate::StateRow::always(crate::State::BROKEN)),
    buff(EffectId::HOODWINK_SHARPSHOOTER_RECOIL.0, "modifier_hoodwink_sharpshooter_recoil", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::PHASED)),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_HOODWINK,
    ability_data: data::ABILITY_ROWS,
};
