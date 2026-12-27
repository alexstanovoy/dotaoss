pub const TINY: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_TINY, 400);
pub const TOSS_TARGETS: TargetFilter = TargetFilter::of(
    &[
        dotaoss_proto::UnitKind::Hero,
        dotaoss_proto::UnitKind::CreepMelee,
        dotaoss_proto::UnitKind::CreepFlagbearer,
        dotaoss_proto::UnitKind::CreepRanged,
        dotaoss_proto::UnitKind::CreepSiege,
        dotaoss_proto::UnitKind::CreepNeutral,
    ],
    true,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::TINY,
    key: "npc_dota_hero_tiny",
    unit: &TINY,
    abilities: &[
        AbilityId::TINY_AVALANCHE,
        AbilityId::TINY_TOSS,
        AbilityId::TINY_TREE_GRAB,
        AbilityId::TINY_TOSS_TREE,
        AbilityId::TINY_TREE_CHANNEL,
        AbilityId::TINY_GROW,
        AbilityId::TINY_INSURMOUNTABLE,
    ],
    innate: Some(AbilityId::TINY_INSURMOUNTABLE),
    talents: None,
};
pub const TINY_AVALANCHE: AbilityDef = ability_from_data(
        AbilityId::TINY_AVALANCHE,
        &data::TINY_AVALANCHE,
    )
    .with_cast_range(CastRange::Value(&data::TINY_AVALANCHE_V.ability_cast_range));
pub const TINY_TOSS: AbilityDef = ability_from_data(
        AbilityId::TINY_TOSS,
        &data::TINY_TOSS,
    )
    .with_aim(Aim::Unit)
    .with_at_an_enemy(false)
    .with_reflect(crate::ReflectPolicy::Ignore)
    .with_targets(TOSS_TARGETS)
    .with_cast_range(CastRange::Levels(data::TINY_TOSS.cast_range));
pub const TINY_TREE_GRAB: AbilityDef = ability_from_data(
        AbilityId::TINY_TREE_GRAB,
        &data::TINY_TREE_GRAB,
    )
    .with_aim(Aim::Point)
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_at_an_enemy(false);
pub const TINY_TOSS_TREE: AbilityDef = ability_from_data(
        AbilityId::TINY_TOSS_TREE,
        &data::TINY_TOSS_TREE,
    )
    .with_hidden(false)
    .with_aim(Aim::Point)
    .with_behavior_flags(crate::Behavior::UNIT_TARGET);
pub const TINY_TREE_CHANNEL: AbilityDef = ability_from_data(
        AbilityId::TINY_TREE_CHANNEL,
        &data::TINY_TREE_CHANNEL,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const TINY_GROW: AbilityDef = ability_from_data(
    AbilityId::TINY_GROW,
    &data::TINY_GROW,
);
pub const TINY_INSURMOUNTABLE: AbilityDef = ability_from_data(
        AbilityId::TINY_INSURMOUNTABLE,
        &data::TINY_INSURMOUNTABLE,
    )
    .with_hidden(false);
pub const ABILITIES: &[AbilityDef] = &[
    TINY_AVALANCHE,
    TINY_TOSS,
    TINY_TREE_GRAB,
    TINY_TOSS_TREE,
    TINY_TREE_CHANNEL,
    TINY_GROW,
    TINY_INSURMOUNTABLE,
];
pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::TINY_AVALANCHE_STUN.0, "modifier_tiny_avalanche_stun", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(crate::State::STUNNED)),
    debuff(EffectId::TINY_TOSS.0, "modifier_tiny_toss", crate::EffectPolicy {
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
                    .union(crate::State::PHASED)
                    .union(crate::State::FLYING_MOVEMENT),
            ),),
    buff(EffectId::TINY_TREE_GRAB.0, "modifier_tiny_tree_grab", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::TINY_GROW_LAND_SLOW.0, "modifier_tiny_grow_land_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::grow_land_slow),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TINY,
    ability_data: data::ABILITY_ROWS,
};
