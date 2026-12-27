pub const TERRORBLADE: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_TERRORBLADE,
    600,
);
/// Room for the Conjure Images of one Terrorblade: more than can be in play at once.
pub const CONJURE_IMAGE_ROOM: usize = pool_room(
    32,
    &[
        Supply {
            per_cast: 1,
            lifetime_ms: 42_000,
            recast_ms: 7_000,
            spare_casts: 4,
        },
    ],
);
pub const REFLECTION: AbilityDef = ability_from_data(
    AbilityId::REFLECTION,
    &data::TERRORBLADE_REFLECTION,
);
pub const CONJURE_IMAGE: AbilityDef = ability_from_data(
    AbilityId::CONJURE_IMAGE,
    &data::TERRORBLADE_CONJURE_IMAGE,
);
pub const METAMORPHOSIS: AbilityDef = ability_from_data(
    AbilityId::METAMORPHOSIS,
    &data::TERRORBLADE_METAMORPHOSIS,
);
pub const DEMON_ZEAL: AbilityDef = ability_from_data(
        AbilityId::DEMON_ZEAL,
        &data::TERRORBLADE_DEMON_ZEAL,
    )
    .with_shard(true)
    .with_hidden(false);
pub const TERROR_WAVE: AbilityDef = ability_from_data(
        AbilityId::TERROR_WAVE,
        &data::TERRORBLADE_TERROR_WAVE,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const SUNDER: AbilityDef = ability_from_data(
        AbilityId::SUNDER,
        &data::TERRORBLADE_SUNDER,
    )
    .with_block(BlockTiming::Cast)
    .with_at_an_enemy(false)
    .with_targets(TargetFilter::of(&[UnitKind::Hero, UnitKind::CreepHero], true))
    .refusing_debuff_immune();
pub const DARK_UNITY: AbilityDef = ability_from_data(
        AbilityId::DARK_UNITY,
        &data::TERRORBLADE_DARK_UNITY,
    )
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::TERRORBLADE,
    key: data::NPC_DOTA_HERO_TERRORBLADE.key,
    unit: &TERRORBLADE,
    abilities: &[
        AbilityId::REFLECTION,
        AbilityId::CONJURE_IMAGE,
        AbilityId::METAMORPHOSIS,
        AbilityId::DEMON_ZEAL,
        AbilityId::TERROR_WAVE,
        AbilityId::SUNDER,
        AbilityId::DARK_UNITY,
    ],
    innate: Some(AbilityId::DARK_UNITY),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::REFLECTION_SLOW.0, "modifier_terrorblade_reflection_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::reflection_slow),
    buff(EffectId::REFLECTION_ILLUSION.0, "modifier_terrorblade_reflection_invulnerability", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::METAMORPHOSIS.0, "modifier_terrorblade_metamorphosis", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::metamorphosis),
    buff(EffectId::DEMON_ZEAL.0, "modifier_terrorblade_demon_zeal", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::demon_zeal),
    dispellable_debuff(EffectId::TERROR_WAVE_FEAR.0, "modifier_terrorblade_fear", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::DARK_UNITY.0, "modifier_terrorblade_dark_unity", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::dark_unity),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        REFLECTION,
        CONJURE_IMAGE,
        METAMORPHOSIS,
        DEMON_ZEAL,
        TERROR_WAVE,
        SUNDER,
        DARK_UNITY,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TERRORBLADE,
    ability_data: data::ABILITY_ROWS,
};
