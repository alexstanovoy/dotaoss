unit!(640);

abilities!(imported, DUEL.with_block(BlockTiming::Cast),);

pub const ABILITIES: &[AbilityDef] = &[
    OVERWHELMING_ODDS,
    PRESS_THE_ATTACK,
    MOMENT_OF_COURAGE,
    OUTFIGHT_THEM,
    DUEL,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(fleeting, OVERWHELMING_ODDS).with_stat(stats::overwhelming_odds),
    effect!(fleeting, OVERWHELMING_ODDS_SHIELD),
    effect!(dispellable_debuff, OVERWHELMING_ODDS_SLOW).with_stat(stats::overwhelming_odds_slow),
    effect!(fleeting, PRESS_THE_ATTACK)
        .with_stack_policy(crate::StackPolicy::Multiple)
        .with_stat(stats::press_the_attack),
    effect!(fleeting, PRESS_THE_ATTACK_IMMUNITY).with_stat(stats::press_the_attack_immunity),
    effect!(buff, MOMENT_OF_COURAGE),
    effect!(fleeting, MOMENT_OF_COURAGE_LIFESTEAL),
    effect!(fleeting, OUTFIGHT_THEM_BUFF)
        .with_stack_policy(crate::StackPolicy::Multiple)
        .with_stat(stats::outfight_them_buff),
    effect!(debuff, DUEL),
    effect!(gathered, DUEL_DAMAGE_BOOST),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, OUTFIGHT_THEM, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
