pub const BATRIDER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_BATRIDER, 540);
pub const STICKY_NAPALM: AbilityDef = AbilityDef {
    behavior: (ability_from_data(
        AbilityId::STICKY_NAPALM,
        &data::BATRIDER_STICKY_NAPALM,
    ))
        .behavior
        .and(crate::Behavior::IGNORE_CAST_ANGLE),
    ..ability_from_data(AbilityId::STICKY_NAPALM, &data::BATRIDER_STICKY_NAPALM)
};
pub const FLAMEBREAK: AbilityDef = ability_from_data(
    AbilityId::FLAMEBREAK,
    &data::BATRIDER_FLAMEBREAK,
);
pub const FIREFLY: AbilityDef = ability_from_data(
    AbilityId::FIREFLY,
    &data::BATRIDER_FIREFLY,
);
pub const SMOLDERING_RESIN: AbilityDef = ability_from_data(
    AbilityId::SMOLDERING_RESIN,
    &data::BATRIDER_SMOLDERING_RESIN,
);
pub const FLAMING_LASSO: AbilityDef = ability_from_data(
        AbilityId::FLAMING_LASSO,
        &data::BATRIDER_FLAMING_LASSO,
    )
    .with_block(BlockTiming::Cast);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BATRIDER,
    key: "npc_dota_hero_batrider",
    unit: &BATRIDER,
    abilities: &[
        AbilityId::STICKY_NAPALM,
        AbilityId::FLAMEBREAK,
        AbilityId::FIREFLY,
        AbilityId::SMOLDERING_RESIN,
        AbilityId::FLAMING_LASSO,
    ],
    innate: Some(AbilityId::SMOLDERING_RESIN),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::STICKY_NAPALM.0, "modifier_batrider_sticky_napalm")
        .with_stat(stats::sticky_napalm)
        .with_fixed_duration(),
    crate::effect::debuff(
            EffectId::SMOLDERING_RESIN.0,
            "modifier_batrider_smoldering_resin_debuff",
        )
        .with_stack_policy(crate::StackPolicy::Multiple),
    dispellable_debuff(EffectId::FLAMEBREAK_BURN.0, "modifier_flamebreak_damage")
        .with_stat(stats::flamebreak_burn),
    buff(EffectId::FIREFLY.0, "modifier_batrider_firefly").with_stat(stats::firefly),
    EffectDef {
        per_source: true,
        strong_dispellable: true,
        ..strong_debuff(EffectId::FLAMING_LASSO.0, "modifier_batrider_flaming_lasso")
    },
    buff(EffectId::FLAMING_LASSO_SELF.0, "modifier_batrider_flaming_lasso_self"),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        STICKY_NAPALM,
        FLAMEBREAK,
        FIREFLY,
        SMOLDERING_RESIN,
        FLAMING_LASSO,
        AbilityDef {
            passive: true,
            ..ability_from_data(
                AbilityId::STICKY_NAPALM_APPLICATION_DAMAGE,
                &data::BATRIDER_STICKY_NAPALM_APPLICATION_DAMAGE,
            )
        },
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BATRIDER,
    ability_data: data::ABILITY_ROWS,
};
