unit!(500);

/// Immobile Nether Ward (`npc_dota_pugna_nether_ward`) summoned by `pugna_nether_ward`.
pub const NETHER_WARD_UNIT: UnitDef = crate::unit_data::PUGNA_NETHER_WARD_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(data::PUGNA_NETHER_WARD_V.attacks_to_destroy.first().int())
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_hit_count(Some(HitCount::pips(false)));

abilities!(NETHER_BLAST);

pub const DECREPIFY: AbilityDef = AbilityDef {
    targets: TargetFilter::HEROES_AND_BASIC,
    at_an_enemy: false,
    ..ability_from_data(AbilityId::DECREPIFY, &data::PUGNA_DECREPIFY).with_block(BlockTiming::Cast)
}
.with_cast_range(CastRange::Levels(data::PUGNA_DECREPIFY.cast_range));

abilities!(
    NETHER_WARD.with_cast_range(CastRange::Value(
        &data::PUGNA_NETHER_WARD_V.ability_cast_range
    ),),
    OBLIVION_SAVANT.with_bar(crate::BarRule::WithUpgrade(crate::HeroUpgrade::Scepter)),
);

pub const LIFE_DRAIN: AbilityDef = AbilityDef {
    targets: TargetFilter::HEROES_AND_BASIC,
    at_an_enemy: false,
    duration: data::PUGNA_LIFE_DRAIN
        .value("AbilityDuration")
        .at(0)
        .secs()
        .ticks(),
    ..ability_from_data(AbilityId::LIFE_DRAIN, &data::PUGNA_LIFE_DRAIN)
        .with_block(BlockTiming::Cast)
};

pub const ABILITIES: &[AbilityDef] = &[
    NETHER_BLAST,
    DECREPIFY,
    NETHER_WARD,
    LIFE_DRAIN,
    OBLIVION_SAVANT,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, PUGNA_DECREPIFY).with_stat(stats::decrepify),
    effect!(buff, PUGNA_NETHER_WARD),
    effect!(debuff, PUGNA_NETHER_WARD_AURA),
    effect!(buff, PUGNA_LIFE_DRAIN_CASTER),
    EffectDef {
        per_source: true,
        ..effect!(debuff, PUGNA_LIFE_DRAIN).with_caster_sight(1, false)
    },
    EffectDef {
        dispellable: true,
        ..effect!(buff, PUGNA_DECREPIFY_ALLY).with_stat(stats::decrepify_ally)
    },
];

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        NETHER_BLAST,
        DECREPIFY,
        NETHER_WARD,
        LIFE_DRAIN,
        OBLIVION_SAVANT
    ],
    OBLIVION_SAVANT,
    None,
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
