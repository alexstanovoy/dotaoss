unit!(500);

/// Immobile Nether Ward summoned by `pugna_nether_ward`.
pub const NETHER_WARD_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_pugna_nether_ward"),
    kind: UnitKind::Ward,
    max_hp: 3,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 1000,
    attack_speed: 100,
    attack_point: 0,
    attack_backswing: 0,
    projectile_speed: None,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 600,
    night_vision: 600,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 20, max: 20 },
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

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
