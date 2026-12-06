unit!(600);

abilities!(
    imported,
    DEMON_ZEAL.with_shard(true).with_hidden(false),
    TERROR_WAVE.with_scepter(true).with_hidden(false),
    SUNDER
        .with_block(BlockTiming::Cast)
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::of(
            &[UnitKind::Hero, UnitKind::CreepHero],
            true,
        ))
        .refusing_debuff_immune(),
    DARK_UNITY.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, DARK_UNITY, None,);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, REFLECTION_SLOW)
    },
    effect!(buff, REFLECTION_ILLUSION),
    effect!(buff, METAMORPHOSIS),
    effect!(buff, DEMON_ZEAL),
    effect!(dispellable_debuff, TERROR_WAVE_FEAR),
    effect!(buff, DARK_UNITY),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
