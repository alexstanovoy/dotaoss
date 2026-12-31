pub const ARC_WARDEN: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_ARC_WARDEN,
    540,
);
pub const FLUX: AbilityDef = ability_from_data(AbilityId::FLUX, &data::ARC_WARDEN_FLUX)
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Value(&data::ARC_WARDEN_FLUX_V.ability_cast_range));
pub const MAGNETIC_FIELD: AbilityDef = ability_from_data(
    AbilityId::MAGNETIC_FIELD,
    &data::ARC_WARDEN_MAGNETIC_FIELD,
);
pub const SPARK_WRAITH: AbilityDef = ability_from_data(
        AbilityId::SPARK_WRAITH,
        &data::ARC_WARDEN_SPARK_WRAITH,
    )
    .with_block(crate::BlockTiming::Never);
pub const RUNIC_INFUSION: AbilityDef = ability_from_data(
        AbilityId::RUNIC_INFUSION,
        &data::ARC_WARDEN_RUNIC_INFUSION,
    )
    .with_granted_at(1);
pub const TEMPEST_DOUBLE: AbilityDef = ability_from_data(
        AbilityId::TEMPEST_DOUBLE,
        &data::ARC_WARDEN_TEMPEST_DOUBLE,
    )
    .unstealable();
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ARC_WARDEN,
    key: data::NPC_DOTA_HERO_ARC_WARDEN.key,
    unit: &ARC_WARDEN,
    abilities: &[
        AbilityId::FLUX,
        AbilityId::MAGNETIC_FIELD,
        AbilityId::SPARK_WRAITH,
        AbilityId::RUNIC_INFUSION,
        AbilityId::TEMPEST_DOUBLE,
    ],
    innate: Some(AbilityId::RUNIC_INFUSION),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::FLUX_DEBUFF.0, "modifier_arc_warden_flux", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::flux_debuff),
    buff(EffectId::MAGNETIC_FIELD_BUFF.0, "modifier_arc_warden_magnetic_field_attack_speed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::magnetic_field_buff),
    buff(EffectId::MAGNETIC_FIELD_EVASION.0, "modifier_arc_warden_magnetic_field_evasion", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::SPARK_WRAITH_SLOW.0, "modifier_arc_warden_spark_wraith_purge", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spark_wraith_slow),
    debuff(EffectId::TEMPEST_DOUBLE_PENALTY.0, "modifier_arc_warden_tempest_double", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::tempest_double_penalty),
    gathered(EffectId::RUNIC_INFUSION_STACKS.0, "modifier_arc_warden_runic_infusion", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::runic_infusion_stacks),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[FLUX, MAGNETIC_FIELD, SPARK_WRAITH, RUNIC_INFUSION, TEMPEST_DOUBLE],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ARC_WARDEN,
    ability_data: data::ABILITY_ROWS,
};
