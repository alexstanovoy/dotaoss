data_refs!(
    VENOMOUS_GALE_DATA = VENOMANCER_VENOMOUS_GALE,
    SNAKEBITE_DATA = VENOMANCER_SNAKEBITE,
    PLAGUE_WARD_DATA = VENOMANCER_PLAGUE_WARD,
    POISON_STING_DATA = VENOMANCER_POISON_STING,
    NOXIOUS_PLAGUE_DATA = VENOMANCER_NOXIOUS_PLAGUE,
);

unit!(700);

/// Immobile magic-immune Plague Ward summoned by `venomancer_plague_ward` (and Gale Shard).
pub const PLAGUE_WARD_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_venomancer_plague_ward"),
    facing_class: Some(crate::UnitFacingClass::PlagueWard),
    kind: UnitKind::Ward,
    max_hp: 150,
    hp_regen: crate::fixed(crate::Dec::of("0.25")),
    max_mana: 0,
    damage: 16,
    damage_spread: 2,
    attack_range: 600,
    acquisition: 600,
    attack_time: 1400,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 500,
    projectile_speed: Some(1900),
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 800,
    collision: crate::rules::HERO_COLLISION,
    bound: crate::rules::HERO_BOUND,
    bounty_gold: GoldRange { min: 10, max: 10 },
    bounty_xp: 20,
    ..crate::unit::BARE_UNIT
};

abilities!(
    imported,
    VENOMOUS_GALE.with_cast_range(CastRange::Value(
        &data::VENOMANCER_VENOMOUS_GALE_V.ability_cast_range
    ),),
    SNAKEBITE
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(SNAKEBITE_DATA.cast_range)),
    NOXIOUS_PLAGUE.with_block(BlockTiming::Impact),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::VENOMOUS_GALE,
    AbilityId::SNAKEBITE,
    AbilityId::PLAGUE_WARD,
    AbilityId::NOXIOUS_PLAGUE,
    AbilityId::POISON_STING,
];

const ABILITIES: &[AbilityDef] = &[
    VENOMOUS_GALE,
    SNAKEBITE,
    PLAGUE_WARD,
    POISON_STING,
    NOXIOUS_PLAGUE,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, VENOMANCER_VENOMOUS_GALE)
        .with_stat(stats::venomous_gale)
        .with_fixed_duration(),
    effect!(dispellable_debuff, VENOMANCER_SNAKEBITE),
    effect!(dispellable_debuff, VENOMANCER_POISON_STING)
        .with_stat(stats::poison_sting)
        .with_no_cancel(),
    effect!(dispellable_debuff, VENOMANCER_POISON_STING_WARD)
        .with_stat(stats::poison_sting_ward)
        .with_no_cancel(),
    effect!(buff, VENOMANCER_PLAGUE_WARD),
    effect!(debuff, VENOMANCER_NOXIOUS_PLAGUE_PRIMARY)
        .with_stat(stats::noxious_plague_primary)
        .with_tick_schedule(crate::TickSchedule::ImmediateNoFinal),
    effect!(dispellable_debuff, VENOMANCER_NOXIOUS_PLAGUE_CONTAGIOUS),
    effect!(debuff, VENOMANCER_NOXIOUS_PLAGUE_SECONDARY),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, POISON_STING, None),
    ABILITIES,
    EFFECTS
);
