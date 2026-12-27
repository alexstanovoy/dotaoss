pub const PUGNA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_PUGNA, 500);
/// Immobile Nether Ward (`npc_dota_pugna_nether_ward`) summoned by `pugna_nether_ward`.
pub const NETHER_WARD_UNIT: UnitDef = crate::unit_data::PUGNA_NETHER_WARD_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(data::PUGNA_NETHER_WARD_V.attacks_to_destroy.first().int())
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_hit_count(Some(HitCount::pips(false)));
pub const NETHER_BLAST: AbilityDef = ability_from_data(
    AbilityId::NETHER_BLAST,
    &data::PUGNA_NETHER_BLAST,
);
pub const DECREPIFY: AbilityDef = AbilityDef {
    targets: TargetFilter::HEROES_AND_BASIC,
    at_an_enemy: false,
    ..ability_from_data(AbilityId::DECREPIFY, &data::PUGNA_DECREPIFY)
        .with_block(BlockTiming::Cast)
}
    .with_cast_range(CastRange::Levels(data::PUGNA_DECREPIFY.cast_range));
pub const NETHER_WARD: AbilityDef = ability_from_data(
        AbilityId::NETHER_WARD,
        &data::PUGNA_NETHER_WARD,
    )
    .with_cast_range(CastRange::Value(&data::PUGNA_NETHER_WARD_V.ability_cast_range));
pub const OBLIVION_SAVANT: AbilityDef = ability_from_data(
        AbilityId::OBLIVION_SAVANT,
        &data::PUGNA_OBLIVION_SAVANT,
    )
    .with_bar(crate::BarRule::WithUpgrade(crate::HeroUpgrade::Scepter));
pub const LIFE_DRAIN: AbilityDef = AbilityDef {
    targets: TargetFilter::HEROES_AND_BASIC,
    at_an_enemy: false,
    duration: data::PUGNA_LIFE_DRAIN.value("AbilityDuration").at(0).secs().ticks(),
    ..ability_from_data(AbilityId::LIFE_DRAIN, &data::PUGNA_LIFE_DRAIN)
        .with_block(BlockTiming::Cast)
};
pub const ABILITIES: &[AbilityDef] = &[
    NETHER_BLAST,
    DECREPIFY,
    NETHER_WARD,
    LIFE_DRAIN,
    OBLIVION_SAVANT,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::PUGNA_DECREPIFY.0, "modifier_pugna_decrepify", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::decrepify),
    buff(EffectId::PUGNA_NETHER_WARD.0, "modifier_pugna_nether_ward", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::PUGNA_NETHER_WARD_AURA.0, "modifier_pugna_nether_ward_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::PUGNA_LIFE_DRAIN_CASTER.0, "modifier_pugna_life_drain_caster", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::PUGNA_LIFE_DRAIN.0, "modifier_pugna_life_drain", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(1, false),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::PUGNA_DECREPIFY_ALLY.0, "modifier_pugna_decrepify_ally", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::decrepify_ally),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PUGNA,
    key: data::NPC_DOTA_HERO_PUGNA.key,
    unit: &PUGNA,
    abilities: &[
        AbilityId::NETHER_BLAST,
        AbilityId::DECREPIFY,
        AbilityId::NETHER_WARD,
        AbilityId::LIFE_DRAIN,
        AbilityId::OBLIVION_SAVANT,
    ],
    innate: Some(AbilityId::OBLIVION_SAVANT),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_PUGNA,
    ability_data: data::ABILITY_ROWS,
};
