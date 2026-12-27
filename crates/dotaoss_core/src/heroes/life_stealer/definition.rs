pub const LIFE_STEALER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_LIFE_STEALER,
    440,
);
/// How often the health of an infested creep drains, from the moment it is infested; the script
/// gives the share of a second alone.
pub const INFEST_DRAIN_PERIOD: Period = Period::of_millis::<100>();
pub const RAGE: AbilityDef = ability_from_data(
    AbilityId::RAGE,
    &data::LIFE_STEALER_RAGE,
);
pub const OPEN_WOUNDS: AbilityDef = ability_from_data(
        AbilityId::OPEN_WOUNDS,
        &data::LIFE_STEALER_OPEN_WOUNDS,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::LIFE_STEALER_OPEN_WOUNDS.cast_range));
pub const FEAST: AbilityDef = ability_from_data(
    AbilityId::FEAST,
    &data::LIFE_STEALER_FEAST,
);
pub const GHOUL_FRENZY: AbilityDef = ability_from_data(
    AbilityId::GHOUL_FRENZY,
    &data::LIFE_STEALER_GHOUL_FRENZY,
);
pub const INFEST: AbilityDef = ability_from_data(
        AbilityId::INFEST,
        &data::LIFE_STEALER_INFEST,
    )
    .with_reflect(crate::ReflectPolicy::BlockOnly)
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_at_an_enemy(false)
    .with_cast_range(CastRange::Value(&data::LIFE_STEALER_INFEST_V.ability_cast_range));
pub const CONSUME: AbilityDef = ability_from_data(
        AbilityId::CONSUME,
        &data::LIFE_STEALER_CONSUME,
    )
    .with_hidden(false)
    .with_bar(
        crate::BarRule::WhileAnyEffect(
            &[dotaoss_proto::EffectId::INFEST, dotaoss_proto::EffectId::INFEST_EFFECT],
        ),
    )
    .with_cast_while_stunned(true)
    .with_behavior_flags(crate::Behavior::IGNORE_SILENCE);
pub const ABILITIES: &[AbilityDef] = &[
    RAGE,
    OPEN_WOUNDS,
    FEAST,
    INFEST,
    CONSUME,
    GHOUL_FRENZY,
];
pub const EFFECTS: &[EffectDef] = &[
    buff(EffectId::RAGE.0, "modifier_life_stealer_rage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::rage).with_states(crate::StateRow::always(
                crate::State::DEBUFF_IMMUNE.union(crate::State::MAGIC_IMMUNE),
            ),),
    dispellable_debuff(EffectId::OPEN_WOUNDS.0, "modifier_life_stealer_open_wounds", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::open_wounds),
    gathered(EffectId::FEAST.0, "modifier_life_stealer_feast", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::INFEST.0, "modifier_life_stealer_infest", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::infest).with_states(crate::StateRow::always(
                crate::State::INVULNERABLE
                    .union(crate::State::ROOTED)
                    .union(crate::State::ETHEREAL)
                    .union(crate::State::OUT_OF_GAME)
                    .union(crate::State::HIDDEN_BODY)
                    .union(crate::State::CONCEALED)
                    .union(crate::State::TRUESIGHT_IMMUNE)
                    .union(crate::State::PHASED),
            ),),
    EffectDef {
    audience: crate::EffectAudience::WearerOrCasterSide,
    ..buff(EffectId::INFEST_EFFECT.0, "modifier_life_stealer_infest_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::infest_effect),
    crate::effect::debuff(EffectId::INFEST_DOT.0, "modifier_life_stealer_infest_dot", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::HeldOff,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LIFE_STEALER,
    key: "npc_dota_hero_life_stealer",
    unit: &LIFE_STEALER,
    abilities: &[
        AbilityId::RAGE,
        AbilityId::OPEN_WOUNDS,
        AbilityId::FEAST,
        AbilityId::INFEST,
        AbilityId::CONSUME,
        AbilityId::GHOUL_FRENZY,
    ],
    innate: Some(AbilityId::GHOUL_FRENZY),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LIFE_STEALER,
    ability_data: data::ABILITY_ROWS,
};
