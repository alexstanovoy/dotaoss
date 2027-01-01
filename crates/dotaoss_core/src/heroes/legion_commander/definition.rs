pub const LEGION_COMMANDER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_LEGION_COMMANDER,
    640,
);
pub const OVERWHELMING_ODDS: AbilityDef = ability_from_data(
    AbilityId::OVERWHELMING_ODDS,
    &data::LEGION_COMMANDER_OVERWHELMING_ODDS,
);
pub const PRESS_THE_ATTACK: AbilityDef = ability_from_data(
    AbilityId::PRESS_THE_ATTACK,
    &data::LEGION_COMMANDER_PRESS_THE_ATTACK,
);
pub const MOMENT_OF_COURAGE: AbilityDef = ability_from_data(
    AbilityId::MOMENT_OF_COURAGE,
    &data::LEGION_COMMANDER_MOMENT_OF_COURAGE,
);
pub const OUTFIGHT_THEM: AbilityDef = ability_from_data(
    AbilityId::OUTFIGHT_THEM,
    &data::LEGION_COMMANDER_OUTFIGHT_THEM,
);
pub const DUEL: AbilityDef = ability_from_data(
        AbilityId::DUEL,
        &data::LEGION_COMMANDER_DUEL,
    )
    .with_block(BlockTiming::Cast);
pub const ABILITIES: &[AbilityDef] = &[
    OVERWHELMING_ODDS,
    PRESS_THE_ATTACK,
    MOMENT_OF_COURAGE,
    OUTFIGHT_THEM,
    DUEL,
];
pub const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::OVERWHELMING_ODDS.0, "modifier_legion_commander_overwhelming_odds", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::overwhelming_odds),
    fleeting(EffectId::OVERWHELMING_ODDS_SHIELD.0, "modifier_legion_commander_overwhelming_odds_shield", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::OVERWHELMING_ODDS_SLOW.0, "modifier_legion_commander_intimidate_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::overwhelming_odds_slow),
    fleeting(EffectId::PRESS_THE_ATTACK.0, "modifier_legion_commander_press_the_attack", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::press_the_attack),
    fleeting(EffectId::PRESS_THE_ATTACK_IMMUNITY.0, "modifier_legion_commander_press_the_attack_immunity", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::press_the_attack_immunity),
    buff(EffectId::MOMENT_OF_COURAGE.0, "modifier_legion_commander_moment_of_courage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::MOMENT_OF_COURAGE_LIFESTEAL.0, "modifier_legion_commander_moment_of_courage_lifesteal", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::OUTFIGHT_THEM_BUFF.0, "modifier_legion_commander_outfight_them_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::outfight_them_buff),
    debuff(EffectId::DUEL.0, "modifier_legion_commander_duel", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_steers_movement(),
    gathered(EffectId::DUEL_DAMAGE_BOOST.0, "modifier_legion_commander_duel_damage_boost", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LEGION_COMMANDER,
    key: "npc_dota_hero_legion_commander",
    unit: &LEGION_COMMANDER,
    abilities: &[
        AbilityId::OVERWHELMING_ODDS,
        AbilityId::PRESS_THE_ATTACK,
        AbilityId::MOMENT_OF_COURAGE,
        AbilityId::OUTFIGHT_THEM,
        AbilityId::DUEL,
    ],
    innate: Some(AbilityId::OUTFIGHT_THEM),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LEGION_COMMANDER,
    ability_data: data::ABILITY_ROWS,
};
