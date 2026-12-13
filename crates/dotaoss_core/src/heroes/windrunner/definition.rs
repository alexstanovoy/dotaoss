unit!(300);

abilities!(
    imported,
    SHACKLESHOT.with_block(BlockTiming::Impact),
    GALE_FORCE
        .with_shard(true)
        .with_hidden(false)
        .with_aim(dotaoss_proto::Aim::Vector),
    FOCUSFIRE_CANCEL
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::FOCUSFIRE)),
    FOCUSFIRE.with_block(BlockTiming::Cast),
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
    effect!(strong_debuff, SHACKLESHOT),
    effect!(dispellable_debuff, POWERSHOT_SLOW).with_stat(stats::powershot_slow),
    effect!(fleeting, WINDRUN).with_stat(stats::windrun),
    effect!(buff, FOCUSFIRE),
    effect!(fleeting, TAILWIND).with_stat(stats::tailwind),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, TAILWIND, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
