unit!(500);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, SHADOW_DEMON_MENACE, None);

abilities!(
    imported,
    DISRUPTION
        .with_block(BlockTiming::Cast)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true)),
    DISSEMINATE
        .with_block(BlockTiming::Cast)
        .with_targets(TargetFilter::HEROES_AND_BASIC)
        .with_cast_range(CastRange::Levels(data::SHADOW_DEMON_DISSEMINATE.cast_range)),
    SHADOW_POISON.with_behavior_flags(crate::Behavior::ALT_CASTABLE),
    SHADOW_POISON_RELEASE.with_hidden(false),
    DEMONIC_CLEANSE
        .with_max_level(data::SHADOW_DEMON_DEMONIC_PURGE.max_level)
        .with_shard(true)
        .with_hidden(false)
        .with_targets(TargetFilter::HEROES_AND_BASIC),
    DEMONIC_PURGE.with_block(BlockTiming::Cast),
);

pub const ABILITIES: &[AbilityDef] = &[
    DISRUPTION,
    DISSEMINATE,
    SHADOW_POISON,
    SHADOW_POISON_RELEASE,
    DEMONIC_CLEANSE,
    DEMONIC_PURGE,
    SHADOW_DEMON_MENACE,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        resist: crate::Resist::Fixed,
        ..effect!(debuff, SHADOW_DEMON_DISRUPTION)
    },
    effect!(dispellable_debuff, SHADOW_DEMON_DISSEMINATE),
    EffectDef {
        per_source: true,
        ..effect!(debuff, SHADOW_DEMON_SHADOW_POISON)
    },
    effect!(buff, SHADOW_DEMON_DEMONIC_CLEANSE),
    effect!(debuff, SHADOW_DEMON_PURGE_SLOW).with_stat(stats::purge_slow),
    effect!(dispellable_debuff, SHADOW_DEMON_MENACE).with_stat(stats::menace),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
