pub const WARLOCK: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_WARLOCK, 300);
const fn golem_unit(level: usize, scepter: bool) -> UnitDef {
    let golem = &data::WARLOCK_RAIN_OF_CHAOS_V;
    let (hp, dmg, bounty) = if scepter {
        (
            golem.golem_hp_scepter.at_with_scepter(level).int(),
            golem.golem_dmg_scepter.at_with_scepter(level).int(),
            golem.golem_gold_bounty_scepter.at_with_scepter(level).int(),
        )
    } else {
        (
            golem.golem_hp.at(level).int(),
            golem.golem_dmg.at(level).int(),
            golem.golem_gold_bounty.at(level).int(),
        )
    };
    let armor = golem.golem_armor.at(level).int();
    let ms = golem.golem_movement_speed.at(level).int();
    let regen = golem.golem_health_regen.at(level);
    crate::unit_data::WARLOCK_GOLEM_DEF
        .with_kind(UnitKind::CreepNeutral)
        .with_max_hp(hp)
        .with_hp_regen(regen.per_second())
        .with_damage(dmg, 0)
        .with_attack_backswing(740)
        .with_armor(armor)
        .with_move_speed(ms)
        .with_bounty_gold(GoldRange::exactly(bounty))
}
pub const WARLOCK_GOLEM_UNITS: [UnitDef; 3] = [
    golem_unit(0, false),
    golem_unit(1, false),
    golem_unit(2, false),
];
pub const WARLOCK_GOLEM_SCEPTER_UNITS: [UnitDef; 3] = [
    golem_unit(0, true),
    golem_unit(1, true),
    golem_unit(2, true),
];
/// Eldritch Summoning Minor Imp (`npc_dota_warlock_minor_imp`); base HP and move speed come from
/// `warlock_eldritch_summoning` (`imp_health`, `imp_speed`) so per-hero-level deltas add cleanly.
pub const WARLOCK_IMP_UNIT: UnitDef = crate::unit_data::WARLOCK_MINOR_IMP_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_max_hp(data::WARLOCK_ELDRITCH_SUMMONING_V.imp_health.first().int())
    .with_move_speed(data::WARLOCK_ELDRITCH_SUMMONING_V.imp_speed.first().int())
    .with_attack_backswing(300)
    .with_takes_orders(false);
pub const FATAL_BONDS: AbilityDef = ability_from_data(
        AbilityId::FATAL_BONDS,
        &data::WARLOCK_FATAL_BONDS,
    )
    .with_block(BlockTiming::Cast);
pub const SHADOW_WORD: AbilityDef = ability_from_data(
        AbilityId::SHADOW_WORD,
        &data::WARLOCK_SHADOW_WORD,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::WARLOCK_SHADOW_WORD.cast_range));
pub const UPHEAVAL: AbilityDef = ability_from_data(
    AbilityId::UPHEAVAL,
    &data::WARLOCK_UPHEAVAL,
);
pub const ELDRITCH_SUMMONING: AbilityDef = ability_from_data(
        AbilityId::ELDRITCH_SUMMONING,
        &data::WARLOCK_ELDRITCH_SUMMONING,
    )
    .with_granted_at(1);
pub const CHAOTIC_OFFERING: AbilityDef = ability_from_data(
    AbilityId::CHAOTIC_OFFERING,
    &data::WARLOCK_RAIN_OF_CHAOS,
);
const GOLEM_FLAMING_FISTS: AbilityDef = ability_from_data(
    AbilityId::WARLOCK_GOLEM_FLAMING_FISTS,
    &data::WARLOCK_GOLEM_FLAMING_FISTS,
);
const GOLEM_PERMANENT_IMMOLATION: AbilityDef = ability_from_data(
    AbilityId::WARLOCK_GOLEM_PERMANENT_IMMOLATION,
    &data::WARLOCK_GOLEM_PERMANENT_IMMOLATION,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WARLOCK,
    key: data::NPC_DOTA_HERO_WARLOCK.key,
    unit: &WARLOCK,
    abilities: &[
        AbilityId::FATAL_BONDS,
        AbilityId::SHADOW_WORD,
        AbilityId::UPHEAVAL,
        AbilityId::ELDRITCH_SUMMONING,
        AbilityId::CHAOTIC_OFFERING,
    ],
    innate: Some(AbilityId::ELDRITCH_SUMMONING),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::FATAL_BONDS.0, "modifier_warlock_fatal_bonds", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::SHADOW_WORD.0, "modifier_warlock_shadow_word", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shadow_word),
    dispellable_debuff(EffectId::UPHEAVAL.0, "modifier_warlock_upheaval", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::upheaval),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::UPHEAVAL_ALLY.0, "modifier_warlock_upheaval_ally", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::upheaval_ally),
    buff(EffectId::WARLOCK_GOLEM_IMMOLATION.0, "modifier_warlock_golem_permanent_immolation", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::golem_immolation),
    buff(EffectId::WARLOCK_IMP_SPEED.0, "modifier_warlock_imp_speed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::imp_speed),
    debuff(EffectId::WARLOCK_GOLEM_IMMOLATION_DEBUFF.0, "modifier_warlock_golem_permanent_immolation_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        FATAL_BONDS,
        SHADOW_WORD,
        UPHEAVAL,
        ELDRITCH_SUMMONING,
        CHAOTIC_OFFERING,
        GOLEM_FLAMING_FISTS,
        GOLEM_PERMANENT_IMMOLATION,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WARLOCK,
    ability_data: data::ABILITY_ROWS,
};
