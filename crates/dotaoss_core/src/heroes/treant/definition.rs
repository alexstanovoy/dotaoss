pub const TREANT: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_TREANT, 400);
/// How often Nature's Grasp damages whoever stands in the vines (Dota 7.42a, build 7029).
pub const NATURES_GRASP_INTERVAL: crate::Ms = crate::Ms(250);
pub const NATURES_GRASP: AbilityDef = ability_from_data(
    AbilityId::NATURES_GRASP,
    &data::TREANT_NATURES_GRASP,
);
pub const LEECH_SEED: AbilityDef = ability_from_data(
        AbilityId::LEECH_SEED,
        &data::TREANT_LEECH_SEED,
    )
    .with_attack_windup();
pub const LIVING_ARMOR: AbilityDef = ability_from_data(
        AbilityId::LIVING_ARMOR,
        &data::TREANT_LIVING_ARMOR,
    )
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_at_an_enemy(false)
    .with_targets(TargetFilter::ANY);
pub const EYES_IN_THE_FOREST: AbilityDef = ability_from_data(
        AbilityId::EYES_IN_THE_FOREST,
        &data::TREANT_EYES_IN_THE_FOREST,
    )
    .with_shard(true)
    .with_hidden(false);
pub const NATURES_GUISE: AbilityDef = AbilityDef {
    passive: false,
    ..ability_from_data(AbilityId::NATURES_GUISE, &data::TREANT_NATURES_GUISE)
};
pub const OVERGROWTH: AbilityDef = ability_from_data(
    AbilityId::OVERGROWTH,
    &data::TREANT_OVERGROWTH,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::TREANT,
    key: "npc_dota_hero_treant",
    unit: &TREANT,
    abilities: &[
        AbilityId::NATURES_GRASP,
        AbilityId::LEECH_SEED,
        AbilityId::LIVING_ARMOR,
        AbilityId::EYES_IN_THE_FOREST,
        AbilityId::NATURES_GUISE,
        AbilityId::OVERGROWTH,
    ],
    innate: Some(AbilityId::NATURES_GUISE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::NATURES_GUISE.0, "modifier_treant_natures_guise_invis", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::natures_guise),
    debuff(EffectId::NATURES_GUISE_CD.0, "modifier_treant_natures_guise_damage_cooldown", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::NATURES_GRASP.0, "modifier_treant_natures_grasp_damage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::natures_grasp),
    dispellable_debuff(EffectId::LEECH_SEED.0, "modifier_treant_leech_seed_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::ROOTED.union(crate::State::DISARMED)),),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::LIVING_ARMOR.0, "modifier_treant_living_armor", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::living_armor),
    dispellable_debuff(EffectId::OVERGROWTH.0, "modifier_treant_overgrowth", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::ROOTED.union(crate::State::DISARMED)),),
    buff(EffectId::SUPER_BLOOM.0, "modifier_treant_super_bloom", crate::EffectPolicy {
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
    abilities: &[
        NATURES_GRASP,
        LEECH_SEED,
        LIVING_ARMOR,
        EYES_IN_THE_FOREST,
        NATURES_GUISE,
        OVERGROWTH,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TREANT,
    ability_data: data::ABILITY_ROWS,
};
