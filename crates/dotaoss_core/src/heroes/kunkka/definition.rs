unit!(300);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, ADMIRALS_RUM, None);

abilities!(
    imported,
    X_MARKS_THE_SPOT
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::KUNKKA_X_MARKS_THE_SPOT.cast_range)),
    ADMIRALS_RUM.with_hidden(false),
    TIDAL_WAVE.with_hidden(false).with_shard(true),
    KUNKKA_RETURN
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileCompanionReady)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
);

pub const ABILITIES: &[AbilityDef] = &[
    TORRENT,
    TIDEBRINGER,
    X_MARKS_THE_SPOT,
    ADMIRALS_RUM,
    TIDAL_WAVE,
    GHOSTSHIP,
    KUNKKA_RETURN,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TORRENT_STUN)
    },
    effect!(dispellable_debuff, TORRENT_SLOW).with_stat(stats::torrent_slow),
    effect!(dispellable_debuff, TIDEBRINGER_SLOW).with_stat(stats::tidebringer_slow),
    effect!(debuff, TIDEBRINGER_ARMOR_PIERCE),
    effect!(debuff, X_MARKS_THE_SPOT),
    effect!(buff, GHOSTSHIP_RUM_ABSORB).with_stat(stats::ghostship_rum_absorb),
    effect!(debuff, GHOSTSHIP_RUM_DELAY),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TIDAL_WAVE_KNOCKBACK)
    },
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
