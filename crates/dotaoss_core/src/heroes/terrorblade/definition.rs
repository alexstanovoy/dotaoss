unit!(600);

/// Room for the Conjure Images of one Terrorblade: more than can be in play at once.
pub const CONJURE_IMAGE_ROOM: usize = pool_room(
    32,
    &[Supply {
        per_cast: 1,
        // 34 s, and 8 more with the talent.
        lifetime_ms: 42_000,
        // Half of the 14 s that the talent leaves.
        recast_ms: 7_000,
        spare_casts: 4,
    }],
);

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
        ..effect!(dispellable_debuff, REFLECTION_SLOW).with_stat(stats::reflection_slow)
    },
    effect!(buff, REFLECTION_ILLUSION),
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(buff, METAMORPHOSIS).with_stat(stats::metamorphosis)
    },
    effect!(buff, DEMON_ZEAL).with_stat(stats::demon_zeal),
    effect!(dispellable_debuff, TERROR_WAVE_FEAR),
    effect!(buff, DARK_UNITY).with_stat(stats::dark_unity),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
