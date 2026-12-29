pub const VENOMOUS_GALE_DATA: &AbilityData = &data::VENOMANCER_VENOMOUS_GALE;
pub const SNAKEBITE_DATA: &AbilityData = &data::VENOMANCER_SNAKEBITE;
pub const PLAGUE_WARD_DATA: &AbilityData = &data::VENOMANCER_PLAGUE_WARD;
pub const POISON_STING_DATA: &AbilityData = &data::VENOMANCER_POISON_STING;
pub const NOXIOUS_PLAGUE_DATA: &AbilityData = &data::VENOMANCER_NOXIOUS_PLAGUE;
pub const VENOMANCER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_VENOMANCER,
    700,
);
/// Immobile magic-immune Plague Ward (`npc_dota_venomancer_plague_ward`) summoned by
/// `venomancer_plague_ward` (and Gale Shard).
pub const PLAGUE_WARD_UNIT: UnitDef = crate::unit_data::VENOMANCER_PLAGUE_WARD_DEF
    .with_facing_class(Some(crate::UnitFacingClass::PlagueWard))
    .with_kind(UnitKind::Ward)
    .with_hp_regen_per_tick(dotaoss_data::measured::PLAGUE_WARD_LEGACY_HP_REGEN_PER_TICK)
    .with_damage(
        data::VENOMANCER_PLAGUE_WARD_V.ward_base_damage.first().int(),
        data::VENOMANCER_PLAGUE_WARD_V.ward_damage_spread.first().int(),
    )
    .with_attack_backswing(500);
pub const VENOMOUS_GALE: AbilityDef = ability_from_data(
        AbilityId::VENOMOUS_GALE,
        &data::VENOMANCER_VENOMOUS_GALE,
    )
    .with_cast_range(
        CastRange::Value(&data::VENOMANCER_VENOMOUS_GALE_V.ability_cast_range),
    );
pub const SNAKEBITE: AbilityDef = ability_from_data(
        AbilityId::SNAKEBITE,
        &data::VENOMANCER_SNAKEBITE,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(SNAKEBITE_DATA.cast_range));
pub const PLAGUE_WARD: AbilityDef = ability_from_data(
    AbilityId::PLAGUE_WARD,
    &data::VENOMANCER_PLAGUE_WARD,
);
pub const POISON_STING: AbilityDef = ability_from_data(
    AbilityId::POISON_STING,
    &data::VENOMANCER_POISON_STING,
);
pub const NOXIOUS_PLAGUE: AbilityDef = ability_from_data(
        AbilityId::NOXIOUS_PLAGUE,
        &data::VENOMANCER_NOXIOUS_PLAGUE,
    )
    .with_block(BlockTiming::Impact);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::VENOMOUS_GALE,
    AbilityId::SNAKEBITE,
    AbilityId::PLAGUE_WARD,
    AbilityId::NOXIOUS_PLAGUE,
    AbilityId::POISON_STING,
];
const ABILITIES: &[AbilityDef] = &[
    VENOMOUS_GALE,
    SNAKEBITE,
    PLAGUE_WARD,
    POISON_STING,
    NOXIOUS_PLAGUE,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::VENOMANCER_VENOMOUS_GALE.0, "modifier_venomancer_venomous_gale", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::venomous_gale),
    dispellable_debuff(EffectId::VENOMANCER_SNAKEBITE.0, "modifier_venomancer_snakebite", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::VENOMANCER_POISON_STING.0, "modifier_venomancer_poison_sting", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::poison_sting).with_no_cancel(),
    dispellable_debuff(EffectId::VENOMANCER_POISON_STING_WARD.0, "modifier_venomancer_poison_sting_ward", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::poison_sting_ward).with_no_cancel(),
    buff(EffectId::VENOMANCER_PLAGUE_WARD.0, "modifier_venomancer_plague_ward", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::VENOMANCER_NOXIOUS_PLAGUE_PRIMARY.0, "modifier_venomancer_noxious_plague_primary", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateNoFinal,
}).with_stat(stats::noxious_plague_primary),
    dispellable_debuff(EffectId::VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS.0, "modifier_venomancer_noxious_plague_contagious", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_on_death_remove(),
    debuff(EffectId::VENOMANCER_NOXIOUS_PLAGUE_SECONDARY.0, "modifier_venomancer_noxious_plague_secondary", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::VENOMANCER,
        key: data::NPC_DOTA_HERO_VENOMANCER.key,
        unit: &VENOMANCER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::POISON_STING),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_VENOMANCER,
    ability_data: data::ABILITY_ROWS,
};
