unit!(400);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, HOODWINK_MISTWOODS_WAYFARER, None);

abilities!(
    imported,
    HOODWINK_ACORN_SHOT
        .with_aim(Aim::Point)
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_targets(TargetFilter::HEROES_AND_BASIC)
        .with_cast_range(CastRange::Levels(data::HOODWINK_ACORN_SHOT.cast_range)),
    HOODWINK_DECOY.with_scepter(true).with_hidden(false),
    HOODWINK_HUNTERS_BOOMERANG
        .with_shard(true)
        .with_hidden(false)
        .with_aim(Aim::Point)
        .with_behavior_flags(crate::Behavior::UNIT_TARGET),
    HOODWINK_SHARPSHOOTER_RELEASE
        .with_hidden(false)
        .with_ultimate(true)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    HOODWINK_MISTWOODS_WAYFARER.with_hidden(false),
);

pub const ABILITIES: &[AbilityDef] = &[
    HOODWINK_ACORN_SHOT,
    HOODWINK_BUSHWHACK,
    HOODWINK_SCURRY,
    HOODWINK_DECOY,
    HOODWINK_HUNTERS_BOOMERANG,
    HOODWINK_SHARPSHOOTER,
    HOODWINK_SHARPSHOOTER_RELEASE,
    HOODWINK_MISTWOODS_WAYFARER,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, HOODWINK_ACORN_SHOT_SLOW).with_stat(stats::acorn_shot_slow),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, HOODWINK_BUSHWHACK_TRAP)
    },
    effect!(fleeting, HOODWINK_SCURRY_ACTIVE).with_stat(stats::scurry_active),
    effect!(fleeting, HOODWINK_DECOY_INVIS).with_stat(stats::decoy_invis),
    effect!(buff, HOODWINK_DECOY_ILLUSION),
    effect!(dispellable_debuff, HOODWINK_BOOMERANG_MARK),
    effect!(buff, HOODWINK_SHARPSHOOTER_WINDUP),
    effect!(dispellable_debuff, HOODWINK_SHARPSHOOTER_DEBUFF).with_stat(stats::sharpshooter_debuff),
    effect!(buff, HOODWINK_SHARPSHOOTER_RECOIL),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
