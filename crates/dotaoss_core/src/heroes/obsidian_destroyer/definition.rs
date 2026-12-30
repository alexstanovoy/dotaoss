pub const OBSIDIAN_DESTROYER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_OBSIDIAN_DESTROYER,
    540,
);
pub const ARCANE_ORB: AbilityDef = ability_from_data(
        AbilityId::ARCANE_ORB,
        &data::OBSIDIAN_DESTROYER_ARCANE_ORB,
    )
    .with_procs_magic_stick(false)
    .with_attack_windup();
pub const ASTRAL_IMPRISONMENT: AbilityDef = ability_from_data(
        AbilityId::ASTRAL_IMPRISONMENT,
        &data::OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(
        CastRange::Value(
            &data::OBSIDIAN_DESTROYER_ASTRAL_IMPRISONMENT_V.ability_cast_range,
        ),
    );
pub const OBJURGATION: AbilityDef = ability_from_data(
    AbilityId::OBJURGATION,
    &data::OBSIDIAN_DESTROYER_OBJURGATION,
);
pub const EQUILIBRIUM: AbilityDef = ability_from_data(
    AbilityId::EQUILIBRIUM,
    &data::OBSIDIAN_DESTROYER_EQUILIBRIUM,
);
pub const SANITY_ECLIPSE: AbilityDef = ability_from_data(
    AbilityId::SANITY_ECLIPSE,
    &data::OBSIDIAN_DESTROYER_SANITY_ECLIPSE,
);
pub const ABILITIES: &[AbilityDef] = &[
    ARCANE_ORB,
    ASTRAL_IMPRISONMENT,
    OBJURGATION,
    SANITY_ECLIPSE,
    EQUILIBRIUM,
];
pub const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::ASTRAL_IMPRISONMENT_PRISON.0, "modifier_obsidian_destroyer_astral_imprisonment_prison", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::astral_imprisonment_prison).with_states(crate::StateRow::always(
                    crate::State::OUT_OF_GAME.union(crate::State::INVULNERABLE),
                ),),
    debuff(EffectId::ASTRAL_MANA_STEAL_DEBUFF.0, "modifier_obsidian_destroyer_equilibrium_debuff_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::ASTRAL_MANA_STEAL_BUFF.0, "modifier_obsidian_destroyer_equilibrium_buff_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::OBJURGATION_BARRIER.0, "modifier_obsidian_destroyer_equilibrium_barrier", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(
        EffectId::OBJURGATION_CD.0,
        "modifier_obsidian_destroyer_objurgation_cd",
        crate::EffectPolicy {
            stack: crate::StackPolicy::Replace,
            count: crate::Count::None,
            clock: crate::Clock::Unverified,
            illusions: crate::Inherit::No,
            breaks: crate::BreakPolicy::GateTrigger,
            resist: crate::Resist::Fixed,
            immunity: crate::ImmunityPolicy::AsInflictor,
            beat: crate::TickSchedule::AfterInterval,
        },
    ),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::OBSIDIAN_DESTROYER,
    key: data::NPC_DOTA_HERO_OBSIDIAN_DESTROYER.key,
    unit: &OBSIDIAN_DESTROYER,
    abilities: &[
        AbilityId::ARCANE_ORB,
        AbilityId::ASTRAL_IMPRISONMENT,
        AbilityId::OBJURGATION,
        AbilityId::SANITY_ECLIPSE,
        AbilityId::EQUILIBRIUM,
    ],
    innate: Some(AbilityId::EQUILIBRIUM),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_OBSIDIAN_DESTROYER,
    ability_data: data::ABILITY_ROWS,
};
