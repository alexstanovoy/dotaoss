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
    fleeting(
            EffectId::OVERWHELMING_ODDS.0,
            "modifier_legion_commander_overwhelming_odds",
        )
        .with_stat(stats::overwhelming_odds),
    fleeting(
        EffectId::OVERWHELMING_ODDS_SHIELD.0,
        "modifier_legion_commander_overwhelming_odds_shield",
    ),
    dispellable_debuff(
            EffectId::OVERWHELMING_ODDS_SLOW.0,
            "modifier_legion_commander_intimidate_slow",
        )
        .with_stat(stats::overwhelming_odds_slow),
    fleeting(EffectId::PRESS_THE_ATTACK.0, "modifier_legion_commander_press_the_attack")
        .with_stack_policy(crate::StackPolicy::Multiple)
        .with_stat(stats::press_the_attack),
    fleeting(
            EffectId::PRESS_THE_ATTACK_IMMUNITY.0,
            "modifier_legion_commander_press_the_attack_immunity",
        )
        .with_stat(stats::press_the_attack_immunity),
    buff(EffectId::MOMENT_OF_COURAGE.0, "modifier_legion_commander_moment_of_courage"),
    fleeting(
        EffectId::MOMENT_OF_COURAGE_LIFESTEAL.0,
        "modifier_legion_commander_moment_of_courage_lifesteal",
    ),
    fleeting(
            EffectId::OUTFIGHT_THEM_BUFF.0,
            "modifier_legion_commander_outfight_them_buff",
        )
        .with_stack_policy(crate::StackPolicy::Multiple)
        .with_stat(stats::outfight_them_buff),
    debuff(EffectId::DUEL.0, "modifier_legion_commander_duel"),
    gathered(
        EffectId::DUEL_DAMAGE_BOOST.0,
        "modifier_legion_commander_duel_damage_boost",
    ),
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
