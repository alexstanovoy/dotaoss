data_refs!(
    ETHER_SHOCK_DATA = SHADOW_SHAMAN_ETHER_SHOCK,
    VOODOO_DATA = SHADOW_SHAMAN_VOODOO,
    SHACKLES_DATA = SHADOW_SHAMAN_SHACKLES,
    FOWL_PLAY_DATA = SHADOW_SHAMAN_FOWL_PLAY,
    URNACONDA_DATA = SHADOW_SHAMAN_URNACONDA,
    MASS_SERPENT_WARD_DATA = SHADOW_SHAMAN_MASS_SERPENT_WARD,
);

unit!(500);

/// Immobile Serpent Ward summoned by Mass Serpent Ward (and scaled 4x by Urnaconda),
/// imported from `npc_dota_shadow_shaman_ward_1` with hit-count pips from `shadow_shaman_mass_serpent_ward`.
pub const SERPENT_WARD_UNIT: UnitDef = crate::unit_data::SHADOW_SHAMAN_WARD_1_DEF
    .with_facing_class(Some(crate::UnitFacingClass::SerpentWard))
    .with_kind(UnitKind::Ward)
    .with_max_hp(
        data::SHADOW_SHAMAN_MASS_SERPENT_WARD_V
            .ward_health
            .first()
            .int()
            * crate::QUARTERS_A_PIP,
    )
    .with_damage(
        data::SHADOW_SHAMAN_MASS_SERPENT_WARD_V
            .ward_damage_tooltip
            .first()
            .int(),
        0,
    )
    .with_attack_backswing(500)
    .with_hit_count(Some(HitCount::pips(false)));

abilities!(
    ETHER_SHOCK.with_block(BlockTiming::Cast),
    SHADOW_SHAMAN_VOODOO.with_block(BlockTiming::Cast),
);

pub const SHACKLES: AbilityDef = AbilityDef {
    resisted_channel: true,
    ..ability_from_data(AbilityId::SHACKLES, &data::SHADOW_SHAMAN_SHACKLES)
        .with_block(BlockTiming::Cast)
}
.with_cast_range(CastRange::Value(
    &data::SHADOW_SHAMAN_SHACKLES_V.ability_cast_range,
));

abilities!(FOWL_PLAY, URNACONDA.with_shard(true), MASS_SERPENT_WARD,);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::ETHER_SHOCK,
    AbilityId::SHADOW_SHAMAN_VOODOO,
    AbilityId::SHACKLES,
    AbilityId::FOWL_PLAY,
    AbilityId::URNACONDA,
    AbilityId::MASS_SERPENT_WARD,
];

const ABILITIES: &[AbilityDef] = &[
    ETHER_SHOCK,
    SHADOW_SHAMAN_VOODOO,
    SHACKLES,
    FOWL_PLAY,
    URNACONDA,
    MASS_SERPENT_WARD,
];

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, SHADOW_SHAMAN_VOODOO)
    },
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, SHADOW_SHAMAN_SHACKLES)
    },
    effect!(buff, FOWL_PLAY_CHICKEN)
        .with_stat(stats::fowl_play_chicken)
        .with_states(crate::StateRow::always(crate::State::HEXED)),
    effect!(buff, FOWL_PLAY_DAMAGE_REDUCTION).with_stat(stats::fowl_play_damage_reduction),
    effect!(buff, FOWL_PLAY_INVULN),
    effect!(buff, SERPENT_WARD).with_stat(stats::serpent_ward),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, FOWL_PLAY, None),
    ABILITIES,
    EFFECTS
);
