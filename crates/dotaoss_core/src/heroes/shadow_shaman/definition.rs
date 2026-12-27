pub const ETHER_SHOCK_DATA: &AbilityData = &data::SHADOW_SHAMAN_ETHER_SHOCK;
pub const VOODOO_DATA: &AbilityData = &data::SHADOW_SHAMAN_VOODOO;
pub const SHACKLES_DATA: &AbilityData = &data::SHADOW_SHAMAN_SHACKLES;
pub const FOWL_PLAY_DATA: &AbilityData = &data::SHADOW_SHAMAN_FOWL_PLAY;
pub const URNACONDA_DATA: &AbilityData = &data::SHADOW_SHAMAN_URNACONDA;
pub const MASS_SERPENT_WARD_DATA: &AbilityData = &data::SHADOW_SHAMAN_MASS_SERPENT_WARD;
pub const SHADOW_SHAMAN: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_SHADOW_SHAMAN,
    500,
);
/// Immobile Serpent Ward summoned by Mass Serpent Ward (and scaled 4x by Urnaconda),
/// imported from `npc_dota_shadow_shaman_ward_1` with hit-count pips from `shadow_shaman_mass_serpent_ward`.
pub const SERPENT_WARD_UNIT: UnitDef = crate::unit_data::SHADOW_SHAMAN_WARD_1_DEF
    .with_facing_class(Some(crate::UnitFacingClass::SerpentWard))
    .with_kind(UnitKind::Ward)
    .with_max_hp(
        data::SHADOW_SHAMAN_MASS_SERPENT_WARD_V.ward_health.first().int()
            * crate::QUARTERS_A_PIP,
    )
    .with_damage(
        data::SHADOW_SHAMAN_MASS_SERPENT_WARD_V.ward_damage_tooltip.first().int(),
        0,
    )
    .with_attack_backswing(500)
    .with_hit_count(Some(HitCount::pips(false)));
pub const ETHER_SHOCK: AbilityDef = ability_from_data(
        AbilityId::ETHER_SHOCK,
        &data::SHADOW_SHAMAN_ETHER_SHOCK,
    )
    .with_block(BlockTiming::Cast);
pub const SHADOW_SHAMAN_VOODOO: AbilityDef = ability_from_data(
        AbilityId::SHADOW_SHAMAN_VOODOO,
        &data::SHADOW_SHAMAN_VOODOO,
    )
    .with_block(BlockTiming::Cast);
pub const SHACKLES: AbilityDef = AbilityDef {
    resisted_channel: true,
    ..ability_from_data(AbilityId::SHACKLES, &data::SHADOW_SHAMAN_SHACKLES)
        .with_block(BlockTiming::Cast)
}
    .with_cast_range(
        CastRange::Value(&data::SHADOW_SHAMAN_SHACKLES_V.ability_cast_range),
    );
pub const FOWL_PLAY: AbilityDef = ability_from_data(
    AbilityId::FOWL_PLAY,
    &data::SHADOW_SHAMAN_FOWL_PLAY,
);
pub const URNACONDA: AbilityDef = ability_from_data(
        AbilityId::URNACONDA,
        &data::SHADOW_SHAMAN_URNACONDA,
    )
    .with_shard(true);
pub const MASS_SERPENT_WARD: AbilityDef = ability_from_data(
    AbilityId::MASS_SERPENT_WARD,
    &data::SHADOW_SHAMAN_MASS_SERPENT_WARD,
);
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
    ..debuff(EffectId::SHADOW_SHAMAN_VOODOO.0, "modifier_shadow_shaman_voodoo", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::SHADOW_SHAMAN_SHACKLES.0, "modifier_shadow_shaman_shackles", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    buff(EffectId::FOWL_PLAY_CHICKEN.0, "modifier_shadow_shaman_chicken_speed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::fowl_play_chicken).with_states(crate::StateRow::always(crate::State::HEXED)),
    buff(EffectId::FOWL_PLAY_DAMAGE_REDUCTION.0, "modifier_shadow_shaman_fowl_play_damage_reduction", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::fowl_play_damage_reduction),
    buff(EffectId::FOWL_PLAY_INVULN.0, "modifier_shadow_shaman_fowl_play_invuln", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SERPENT_WARD.0, "modifier_shadow_shaman_serpent_ward", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::serpent_ward),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::SHADOW_SHAMAN,
        key: data::NPC_DOTA_HERO_SHADOW_SHAMAN.key,
        unit: &SHADOW_SHAMAN,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::FOWL_PLAY),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_SHADOW_SHAMAN,
    ability_data: data::ABILITY_ROWS,
};
