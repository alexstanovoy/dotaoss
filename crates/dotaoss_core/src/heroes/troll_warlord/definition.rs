pub const TROLL_WARLORD: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_TROLL_WARLORD,
    300,
);
pub const SWITCH_STANCE: AbilityDef = ability_from_data(
        AbilityId::SWITCH_STANCE,
        &data::TROLL_WARLORD_SWITCH_STANCE,
    )
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_SILENCE);
pub const WHIRLING_AXES_RANGED: AbilityDef = ability_from_data(
        AbilityId::WHIRLING_AXES_RANGED,
        &data::TROLL_WARLORD_WHIRLING_AXES_RANGED,
    )
    .with_behavior_flags(crate::Behavior::ALT_CASTABLE);
pub const WHIRLING_AXES_MELEE: AbilityDef = ability_from_data(
        AbilityId::WHIRLING_AXES_MELEE,
        &data::TROLL_WARLORD_WHIRLING_AXES_MELEE,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::ALT_CASTABLE);
pub const FERVOR: AbilityDef = ability_from_data(
    AbilityId::FERVOR,
    &data::TROLL_WARLORD_FERVOR,
);
pub const BERSERKERS_RAGE: AbilityDef = ability_from_data(
    AbilityId::BERSERKERS_RAGE,
    &data::TROLL_WARLORD_BERSERKERS_RAGE,
);
pub const BATTLE_TRANCE: AbilityDef = ability_from_data(
        AbilityId::BATTLE_TRANCE,
        &data::TROLL_WARLORD_BATTLE_TRANCE,
    )
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const ABILITIES: &[AbilityDef] = &[
    SWITCH_STANCE,
    WHIRLING_AXES_RANGED,
    WHIRLING_AXES_MELEE,
    FERVOR,
    BERSERKERS_RAGE,
    BATTLE_TRANCE,
];
pub const EFFECTS: &[EffectDef] = &[
    buff(EffectId::TROLL_MELEE_STANCE.0, "modifier_troll_warlord_berserkers_rage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::BERSERKERS_RAGE_ENSNARE.0, "modifier_troll_warlord_berserkers_rage_ensnare", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::ROOTED)),
    dispellable_debuff(EffectId::BERSERKERS_RAGE_MAIM.0, "modifier_troll_warlord_berserkers_rage_maim", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::berserkers_rage_maim),
    dispellable_debuff(EffectId::WHIRLING_AXES_SLOW.0, "modifier_troll_warlord_whirling_axes_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::whirling_axes_slow),
    dispellable_debuff(EffectId::WHIRLING_AXES_BLIND.0, "modifier_troll_warlord_whirling_axes_blind", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::whirling_axes_blind),
    buff(EffectId::FERVOR_STACKS.0, "modifier_troll_warlord_fervor_stacks", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::SuppressEffect,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::fervor),
    buff(EffectId::BATTLE_TRANCE.0, "modifier_troll_warlord_battle_trance", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::battle_trance),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::BATTLE_TRANCE_ALLY.0, "modifier_troll_warlord_battle_trance_ally", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::battle_trance_ally),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::TROLL_WARLORD,
    key: "npc_dota_hero_troll_warlord",
    unit: &TROLL_WARLORD,
    abilities: &[
        AbilityId::SWITCH_STANCE,
        AbilityId::WHIRLING_AXES_RANGED,
        AbilityId::WHIRLING_AXES_MELEE,
        AbilityId::FERVOR,
        AbilityId::BERSERKERS_RAGE,
        AbilityId::BATTLE_TRANCE,
    ],
    innate: Some(AbilityId::SWITCH_STANCE),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TROLL_WARLORD,
    ability_data: data::ABILITY_ROWS,
};
