data_refs!(
    VENOMOUS_GALE_DATA = VENOMANCER_VENOMOUS_GALE,
    SNAKEBITE_DATA = VENOMANCER_SNAKEBITE,
    PLAGUE_WARD_DATA = VENOMANCER_PLAGUE_WARD,
    POISON_STING_DATA = VENOMANCER_POISON_STING,
    NOXIOUS_PLAGUE_DATA = VENOMANCER_NOXIOUS_PLAGUE,
);

unit!(700);

/// Immobile magic-immune Plague Ward (`npc_dota_venomancer_plague_ward`) summoned by
/// `venomancer_plague_ward` (and Gale Shard).
pub const PLAGUE_WARD_UNIT: UnitDef = crate::unit_data::VENOMANCER_PLAGUE_WARD_DEF
    .with_facing_class(Some(crate::UnitFacingClass::PlagueWard))
    .with_kind(UnitKind::Ward)
    .with_hp_regen(crate::fixed(crate::Dec::of("0.25")))
    .with_damage(
        data::VENOMANCER_PLAGUE_WARD_V.ward_base_damage.first().int(),
        data::VENOMANCER_PLAGUE_WARD_V
            .ward_damage_spread
            .first()
            .int(),
    )
    .with_attack_backswing(500);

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
