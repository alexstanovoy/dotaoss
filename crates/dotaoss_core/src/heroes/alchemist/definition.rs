pub const ALCHEMIST: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ALCHEMIST, 650);
pub const ACID_SPRAY: AbilityDef = ability_from_data(
        AbilityId::ACID_SPRAY,
        &data::ALCHEMIST_ACID_SPRAY,
    )
    .with_pierces(crate::Pierces::Yes);
pub const UNSTABLE_CONCOCTION: AbilityDef = ability_from_data(
    AbilityId::UNSTABLE_CONCOCTION,
    &data::ALCHEMIST_UNSTABLE_CONCOCTION,
);
pub const CORROSIVE_WEAPONRY: AbilityDef = ability_from_data(
    AbilityId::CORROSIVE_WEAPONRY,
    &data::ALCHEMIST_CORROSIVE_WEAPONRY,
);
pub const BERSERK_POTION: AbilityDef = ability_from_data(
        AbilityId::BERSERK_POTION,
        &data::ALCHEMIST_BERSERK_POTION,
    )
    .with_shard(true)
    .with_hidden(false);
pub const CHEMICAL_RAGE: AbilityDef = ability_from_data(
    AbilityId::CHEMICAL_RAGE,
    &data::ALCHEMIST_CHEMICAL_RAGE,
);
pub const UNSTABLE_CONCOCTION_THROW: AbilityDef = ability_from_data(
        AbilityId::UNSTABLE_CONCOCTION_THROW,
        &data::ALCHEMIST_UNSTABLE_CONCOCTION_THROW,
    )
    .with_hidden(false)
    .with_block(BlockTiming::Impact);
pub const GOBLINS_GREED: AbilityDef = ability_from_data(
    AbilityId::GOBLINS_GREED,
    &data::ALCHEMIST_GOBLINS_GREED,
);
pub const ABILITIES: &[AbilityDef] = &[
    ACID_SPRAY,
    UNSTABLE_CONCOCTION,
    CORROSIVE_WEAPONRY,
    BERSERK_POTION,
    CHEMICAL_RAGE,
    UNSTABLE_CONCOCTION_THROW,
    GOBLINS_GREED,
];
pub const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::ACID_SPRAY.0, "modifier_alchemist_acid_spray", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::HeldOff,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::acid_spray),
    buff(EffectId::UNSTABLE_CONCOCTION_BREW.0, "modifier_alchemist_unstable_concoction", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::unstable_concoction_brew),
    dispellable_debuff(EffectId::CORROSIVE_WEAPONRY.0, "modifier_alchemist_corrosive_weaponry_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::corrosive_weaponry).with_stats_read_source(),
    buff(EffectId::BERSERK_POTION.0, "modifier_alchemist_berserk_potion", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::berserk_potion),
    buff(EffectId::GOBLINS_GREED.0, "modifier_alchemist_goblins_greed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Hidden,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::goblins_greed),
    buff(EffectId::CHEMICAL_RAGE.0, "modifier_alchemist_chemical_rage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::chemical_rage),
    buff(EffectId::CHEMICAL_RAGE_TRANSFORM.0, "modifier_alchemist_chemical_rage_transform", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::STUNNED)),
    gathered(EffectId::ALCHEMIST_SCEPTER_SYNTH.0, "modifier_alchemist_scepter_bonus_damage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::scepter_bonus_damage),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ALCHEMIST,
    key: "npc_dota_hero_alchemist",
    unit: &ALCHEMIST,
    abilities: &[
        AbilityId::ACID_SPRAY,
        AbilityId::UNSTABLE_CONCOCTION,
        AbilityId::CORROSIVE_WEAPONRY,
        AbilityId::BERSERK_POTION,
        AbilityId::CHEMICAL_RAGE,
        AbilityId::UNSTABLE_CONCOCTION_THROW,
        AbilityId::GOBLINS_GREED,
    ],
    innate: Some(AbilityId::GOBLINS_GREED),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ALCHEMIST,
    ability_data: data::ABILITY_ROWS,
};
