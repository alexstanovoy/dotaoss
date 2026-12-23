data_refs!(
    VACUUM_DATA = DARK_SEER_VACUUM,
    ION_SHELL_DATA = DARK_SEER_ION_SHELL,
    SURGE_DATA = DARK_SEER_SURGE,
    NORMAL_PUNCH_DATA = DARK_SEER_NORMAL_PUNCH,
    AGGRANDIZE_DATA = DARK_SEER_AGGRANDIZE,
    WALL_OF_REPLICA_DATA = DARK_SEER_WALL_OF_REPLICA,
);

unit!(580);

abilities!(
    VACUUM,
    ION_SHELL.with_block(BlockTiming::Cast),
    SURGE,
    NORMAL_PUNCH.with_scepter(true).with_hidden(false),
    WALL_OF_REPLICA,
    AGGRANDIZE,
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::VACUUM,
    AbilityId::ION_SHELL,
    AbilityId::SURGE,
    AbilityId::NORMAL_PUNCH,
    AbilityId::WALL_OF_REPLICA,
    AbilityId::AGGRANDIZE,
];

const ABILITIES: &[AbilityDef] = &[
    VACUUM,
    ION_SHELL,
    SURGE,
    NORMAL_PUNCH,
    WALL_OF_REPLICA,
    AGGRANDIZE,
];

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, DARK_SEER_VACUUM)
    },
    EffectDef {
        dynamic_allegiance: true,
        ..effect!(dispellable_debuff, DARK_SEER_ION_SHELL)
    },
    effect!(fleeting, DARK_SEER_SURGE),
    effect!(dispellable_debuff, DARK_SEER_SURGE_TRAIL)
        .with_stat(stats::surge_trail)
        .with_tick_schedule(crate::TickSchedule::ImmediateNoFinal),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, DARK_SEER_NORMAL_PUNCH_STUN)
    },
    effect!(dispellable_debuff, DARK_SEER_WALL_SLOW).with_stat(stats::wall_slow),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, AGGRANDIZE, None),
    ABILITIES,
    EFFECTS
);
