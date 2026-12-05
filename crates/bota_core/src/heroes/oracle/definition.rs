unit!(500);

abilities!(
    imported,
    FORTUNES_END
        .with_block(BlockTiming::Cast)
        .with_duration(
            data::ORACLE_FORTUNES_END
                .value("channel_time")
                .at(0)
                .secs()
                .ticks(),
        )
        .with_targets(TargetFilter::HEROES_AND_BASIC),
    FATES_EDICT
        .with_block(BlockTiming::Cast)
        .with_targets(TargetFilter::HEROES_AND_BASIC),
    PURIFYING_FLAMES
        .with_block(BlockTiming::Cast)
        .with_targets(TargetFilter::HEROES_AND_BASIC),
    RAIN_OF_DESTINY.with_shard(true).with_hidden(false),
    DIVINERS_DECK.with_scepter(true).with_granted_at(1).with_hidden(false),
    FALSE_PROMISE
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
        .with_cast_range(CastRange::Levels(data::ORACLE_FALSE_PROMISE.cast_range)),
    PROGNOSTICATE.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, PROGNOSTICATE, None);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, ORACLE_FORTUNES_END),
    effect!(dispellable_debuff, ORACLE_FATES_EDICT),
    EffectDef {
        dispellable: true,
        ..effect!(buff, ORACLE_FATES_EDICT_RESISTANCE)
    },
    EffectDef {
        dispellable: true,
        stack: crate::StackPolicy::Multiple,
        ..effect!(buff, ORACLE_PURIFYING_FLAMES)
    },
    effect!(debuff, ORACLE_RAIN_OF_DESTINY),
    effect!(buff, ORACLE_FALSE_PROMISE),
    effect!(buff, ORACLE_PROGNOSTICATE),
    effect!(buff, ORACLE_DECK_DEATH),
    effect!(buff, ORACLE_DECK_THE_FOOL),
    effect!(buff, ORACLE_DECK_THE_WORLD),
    effect!(buff, ORACLE_DECK_THE_LOVERS),
    effect!(buff, ORACLE_DECK_THE_TOWER),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
