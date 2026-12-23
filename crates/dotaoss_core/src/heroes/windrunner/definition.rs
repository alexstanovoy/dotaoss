unit!(300);

abilities!(
    imported,
    SHACKLESHOT.with_block(BlockTiming::Impact),
    GALE_FORCE
        .with_shard(true)
        .with_hidden(false)
        .with_aim(dotaoss_proto::Aim::Vector),
    // Dota keeps this button hidden even while Focus Fire lasts.
    FOCUSFIRE_CANCEL.with_bar(crate::BarRule::InParentButton),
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
    effect!(fleeting, TAILWIND)
        .with_stat(stats::tailwind)
        .with_stack_policy(crate::StackPolicy::Multiple),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, TAILWIND, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
