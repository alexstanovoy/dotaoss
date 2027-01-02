pub const WINDRUNNER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_WINDRUNNER,
    300,
);
pub const SHACKLESHOT: AbilityDef = ability_from_data(
        AbilityId::SHACKLESHOT,
        &data::WINDRUNNER_SHACKLESHOT,
    )
    .with_block(BlockTiming::Impact);
pub const POWERSHOT: AbilityDef = ability_from_data(
    AbilityId::POWERSHOT,
    &data::WINDRUNNER_POWERSHOT,
);
pub const WINDRUN: AbilityDef = ability_from_data(
    AbilityId::WINDRUN,
    &data::WINDRUNNER_WINDRUN,
);
pub const GALE_FORCE: AbilityDef = ability_from_data(
        AbilityId::GALE_FORCE,
        &data::WINDRUNNER_GALE_FORCE,
    )
    .with_shard(true)
    .with_hidden(false)
    .with_aim(dotaoss_proto::Aim::Vector);
pub const FOCUSFIRE_CANCEL: AbilityDef = ability_from_data(
        AbilityId::FOCUSFIRE_CANCEL,
        &data::WINDRUNNER_FOCUSFIRE_CANCEL,
    )
    .with_bar(crate::BarRule::InParentButton);
pub const FOCUSFIRE: AbilityDef = ability_from_data(
        AbilityId::FOCUSFIRE,
        &data::WINDRUNNER_FOCUSFIRE,
    )
    .with_targets(crate::TargetFilter::of(
        &[
            dotaoss_proto::UnitKind::Hero,
            dotaoss_proto::UnitKind::CreepHero,
            dotaoss_proto::UnitKind::CreepMelee,
            dotaoss_proto::UnitKind::CreepRanged,
            dotaoss_proto::UnitKind::CreepSiege,
            dotaoss_proto::UnitKind::CreepFlagbearer,
            dotaoss_proto::UnitKind::CreepNeutral,
            dotaoss_proto::UnitKind::Roshan,
            dotaoss_proto::UnitKind::Tormentor,
            dotaoss_proto::UnitKind::TargetDummy,
            dotaoss_proto::UnitKind::Courier,
            dotaoss_proto::UnitKind::Tower,
            dotaoss_proto::UnitKind::Barracks,
            dotaoss_proto::UnitKind::Filler,
            dotaoss_proto::UnitKind::Ancient,
        ],
        false,
    ))
    .with_block(BlockTiming::Cast);
pub const TAILWIND: AbilityDef = ability_from_data(
    AbilityId::TAILWIND,
    &data::WINDRUNNER_TAILWIND,
);
pub const ABILITIES: &[AbilityDef] = &[
    SHACKLESHOT,
    POWERSHOT,
    WINDRUN,
    GALE_FORCE,
    FOCUSFIRE_CANCEL,
    FOCUSFIRE,
    TAILWIND,
];
pub const EFFECTS: &[EffectDef] = &[
    strong_debuff(EffectId::SHACKLESHOT.0, "modifier_windrunner_shackle_shot", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::POWERSHOT_SLOW.0, "modifier_windrunner_powershot_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::powershot_slow),
    fleeting(EffectId::WINDRUN.0, "modifier_windrunner_windrun", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::windrun),
    buff(EffectId::FOCUSFIRE.0, "modifier_windrunner_focusfire", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::TAILWIND.0, "modifier_windrunner_tailwind_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::tailwind),
    debuff(EffectId::WINDRUNNER_GALE_FORCE.0, "modifier_windrunner_gale_force", crate::EffectPolicy {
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
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WINDRUNNER,
    key: "npc_dota_hero_windrunner",
    unit: &WINDRUNNER,
    abilities: &[
        AbilityId::SHACKLESHOT,
        AbilityId::POWERSHOT,
        AbilityId::WINDRUN,
        AbilityId::GALE_FORCE,
        AbilityId::FOCUSFIRE_CANCEL,
        AbilityId::FOCUSFIRE,
        AbilityId::TAILWIND,
    ],
    innate: Some(AbilityId::TAILWIND),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WINDRUNNER,
    ability_data: data::ABILITY_ROWS,
};
