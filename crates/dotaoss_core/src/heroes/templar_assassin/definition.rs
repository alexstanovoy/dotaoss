pub const TEMPLAR_ASSASSIN: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_TEMPLAR_ASSASSIN,
    510,
);
/// Templar Assassin's Psionic Trap ward (`npc_dota_templar_assassin_psionic_trap`, 2 fragile pips
/// from `templar_assassin_psionic_trap.trap_health`). Build 7029 live probe: `hull=24, pad=27,
/// NoUnitCollision=true` (`modifier_templar_assassin_trap`), so `collision` is zeroed while
/// preserving VPK `bound`.
pub const PSIONIC_TRAP_UNIT: UnitDef = crate::unit_data::TEMPLAR_ASSASSIN_PSIONIC_TRAP_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(
        data::TEMPLAR_ASSASSIN_PSIONIC_TRAP_V.trap_health.first().int()
            * crate::QUARTERS_A_PIP,
    )
    .with_collision(0)
    .with_hit_count(Some(HitCount::pips(true)));
pub const REFRACTION: AbilityDef = ability_from_data(
    AbilityId::REFRACTION,
    &data::TEMPLAR_ASSASSIN_REFRACTION,
);
pub const MELD: AbilityDef = ability_from_data(
    AbilityId::MELD,
    &data::TEMPLAR_ASSASSIN_MELD,
);
pub const PSI_BLADES: AbilityDef = ability_from_data(
    AbilityId::PSI_BLADES,
    &data::TEMPLAR_ASSASSIN_PSI_BLADES,
);
pub const PSIONIC_TRAP_SPRING: AbilityDef = ability_from_data(
        AbilityId::PSIONIC_TRAP_SPRING,
        &data::TEMPLAR_ASSASSIN_TRAP,
    )
    .with_hidden(false);
pub const PSIONIC_PROJECTION: AbilityDef = ability_from_data(
        AbilityId::PSIONIC_PROJECTION,
        &data::TEMPLAR_ASSASSIN_TRAP_TELEPORT,
    )
    .with_scepter(true)
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::ROOT_DISABLES);
pub const PSIONIC_TRAP: AbilityDef = ability_from_data(
        AbilityId::PSIONIC_TRAP,
        &data::TEMPLAR_ASSASSIN_PSIONIC_TRAP,
    )
    .with_cast_range(CastRange::Levels(data::TEMPLAR_ASSASSIN_PSIONIC_TRAP.cast_range));
pub const INNER_PEACE: AbilityDef = ability_from_data(
        AbilityId::INNER_PEACE,
        &data::TEMPLAR_ASSASSIN_INNER_PEACE,
    )
    .with_max_level(1)
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::TEMPLAR_ASSASSIN,
    key: "npc_dota_hero_templar_assassin",
    unit: &TEMPLAR_ASSASSIN,
    abilities: &[
        AbilityId::REFRACTION,
        AbilityId::MELD,
        AbilityId::PSI_BLADES,
        AbilityId::PSIONIC_TRAP_SPRING,
        AbilityId::PSIONIC_PROJECTION,
        AbilityId::PSIONIC_TRAP,
        AbilityId::INNER_PEACE,
    ],
    innate: Some(AbilityId::INNER_PEACE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::REFRACTION_ABSORB.0, "modifier_templar_assassin_refraction_absorb", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::REFRACTION_DAMAGE.0, "modifier_templar_assassin_refraction_damage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::refraction_damage),
    buff(EffectId::MELD.0, "modifier_templar_assassin_meld", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::meld).with_states(crate::StateRow::always(crate::State::INVISIBLE.union(crate::State::PHASED)),),
    debuff(EffectId::MELD_ARMOR.0, "modifier_templar_assassin_meld_armor", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::meld_armor),
    buff(EffectId::PSIONIC_TRAP_UNIT.0, "modifier_templar_assassin_trap", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::PSIONIC_TRAP_SLOW.0, "modifier_templar_assassin_trap_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::psionic_trap_slow),
    buff(EffectId::INNER_PEACE.0, "modifier_templar_assassin_inner_peace", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::inner_peace),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        REFRACTION,
        MELD,
        PSI_BLADES,
        PSIONIC_TRAP_SPRING,
        PSIONIC_PROJECTION,
        PSIONIC_TRAP,
        INNER_PEACE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TEMPLAR_ASSASSIN,
    ability_data: data::ABILITY_ROWS,
};
