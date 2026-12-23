unit!(500);

abilities!(
    imported,
    FORTUNES_END
        .with_block(BlockTiming::Impact)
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
    effect!(dispellable_debuff, ORACLE_FORTUNES_END)
        .with_states(crate::StateRow::always(crate::State::ROOTED)),
    // A debuff on an enemy, a buff on an ally.
    EffectDef {
        dynamic_allegiance: true,
        ..effect!(dispellable_debuff, ORACLE_FATES_EDICT)
    }
    .with_immunity(crate::ImmunityPolicy::HeldOff)
        .with_stat(stats::fates_edict)
        .with_states(crate::StateRow::always(crate::State::DISARMED)),
    EffectDef {
        dispellable: true,
        ..effect!(buff, ORACLE_FATES_EDICT_RESISTANCE)
            .with_stat(stats::fates_edict)
            .with_states(crate::StateRow::always(crate::State::DISARMED))
    },
    EffectDef {
        dispellable: true,
        stack: crate::StackPolicy::Multiple,
        ..effect!(buff, ORACLE_PURIFYING_FLAMES)
    },
    effect!(debuff, ORACLE_RAIN_OF_DESTINY).with_stat(stats::rain_of_destiny),
    effect!(buff, ORACLE_FALSE_PROMISE).with_stat(stats::false_promise),
    effect!(buff, ORACLE_PROGNOSTICATE),
    effect!(buff, ORACLE_DECK_DEATH).with_stat(stats::deck_death),
    effect!(buff, ORACLE_DECK_THE_FOOL),
    effect!(buff, ORACLE_DECK_THE_WORLD),
    effect!(buff, ORACLE_DECK_THE_LOVERS).with_stat(stats::deck_the_lovers),
    effect!(buff, ORACLE_DECK_THE_TOWER),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
