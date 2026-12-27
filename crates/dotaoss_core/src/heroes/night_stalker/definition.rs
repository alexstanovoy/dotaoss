pub const NIGHT_STALKER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_NIGHT_STALKER,
    550,
);
pub const VOID: AbilityDef = ability_from_data(
        AbilityId::VOID,
        &data::NIGHT_STALKER_VOID,
    )
    .with_block(BlockTiming::Cast);
pub const CRIPPLING_FEAR: AbilityDef = ability_from_data(
    AbilityId::CRIPPLING_FEAR,
    &data::NIGHT_STALKER_CRIPPLING_FEAR,
);
pub const MIDNIGHT_FEAST: AbilityDef = ability_from_data(
        AbilityId::MIDNIGHT_FEAST,
        &data::NIGHT_STALKER_MIDNIGHT_FEAST,
    )
    .with_passive(false)
    .with_aim(Aim::Unit)
    .with_at_an_enemy(true)
    .with_targets(
        crate::TargetFilter::of(
            &[
                dotaoss_proto::UnitKind::CreepMelee,
                dotaoss_proto::UnitKind::CreepFlagbearer,
                dotaoss_proto::UnitKind::CreepRanged,
                dotaoss_proto::UnitKind::CreepSiege,
                dotaoss_proto::UnitKind::CreepNeutral,
            ],
            false,
        ),
    );
pub const HUNTER_IN_THE_NIGHT: AbilityDef = ability_from_data(
        AbilityId::HUNTER_IN_THE_NIGHT,
        &data::NIGHT_STALKER_HUNTER_IN_THE_NIGHT,
    )
    .with_granted_at(1);
pub const DARK_ASCENSION: AbilityDef = ability_from_data(
    AbilityId::DARK_ASCENSION,
    &data::NIGHT_STALKER_DARKNESS,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::NIGHT_STALKER,
    key: data::NPC_DOTA_HERO_NIGHT_STALKER.key,
    unit: &NIGHT_STALKER,
    abilities: &[
        AbilityId::VOID,
        AbilityId::CRIPPLING_FEAR,
        AbilityId::MIDNIGHT_FEAST,
        AbilityId::HUNTER_IN_THE_NIGHT,
        AbilityId::DARK_ASCENSION,
    ],
    innate: Some(AbilityId::HUNTER_IN_THE_NIGHT),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::NIGHT_STALKER_VOID.0, "modifier_night_stalker_void", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::void),
    buff(EffectId::CRIPPLING_FEAR_AURA.0, "modifier_night_stalker_crippling_fear_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::CRIPPLING_FEAR.0, "modifier_night_stalker_crippling_fear", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::DARK_ASCENSION.0, "modifier_night_stalker_darkness", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::dark_ascension),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        VOID,
        CRIPPLING_FEAR,
        MIDNIGHT_FEAST,
        HUNTER_IN_THE_NIGHT,
        DARK_ASCENSION,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_NIGHT_STALKER,
    ability_data: data::ABILITY_ROWS,
};
