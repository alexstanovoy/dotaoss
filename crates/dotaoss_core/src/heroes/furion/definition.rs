unit!(600);

/// Base Treant summoned by Nature's Call (`npc_dota_furion_treant`).
/// Level-scaled HP, damage, armor, and move speed are applied via `StatBonus` / `StatMod` on spawn.
pub const TREANT_UNIT: UnitDef = crate::unit_data::FURION_TREANT_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_attack_backswing(533)
    // The spell gives its Treants one damage, so the spread of their own script never shows.
    .with_damage(crate::unit_data::FURION_TREANT_DEF.damage, 0)
    .with_tree_walking(true)
    .with_vision(
        data::FURION_FORCE_OF_NATURE_V
            .treant_vision_day
            .first()
            .int(),
        data::FURION_FORCE_OF_NATURE_V
            .treant_vision_night
            .first()
            .int(),
    )
    .with_bounty_gold(GoldRange {
        min: data::FURION_FORCE_OF_NATURE_V
            .treant_gold_bounty_min
            .first()
            .int(),
        max: data::FURION_FORCE_OF_NATURE_V
            .treant_gold_bounty_max
            .first()
            .int(),
    })
    .with_bounty_xp(
        data::FURION_FORCE_OF_NATURE_V
            .treant_xp_bounty
            .first()
            .int(),
    );

abilities!(
    SPROUT.with_cast_range(CastRange::Levels(data::FURION_SPROUT.cast_range)),
    TELEPORTATION,
    FORCE_OF_NATURE,
    CURSE_OF_THE_FOREST.with_shard(true).with_hidden(false),
    WRATH_OF_NATURE,
    SPIRIT_OF_THE_FOREST,
);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::FURION,
    key: "npc_dota_hero_furion",
    unit: &FURION,
    // Hidden innate `SPIRIT_OF_THE_FOREST` is placed at the tail after all shown abilities.
    abilities: &[
        AbilityId::SPROUT,
        AbilityId::TELEPORTATION,
        AbilityId::FORCE_OF_NATURE,
        AbilityId::CURSE_OF_THE_FOREST,
        AbilityId::WRATH_OF_NATURE,
        AbilityId::SPIRIT_OF_THE_FOREST,
    ],
    innate: Some(AbilityId::SPIRIT_OF_THE_FOREST),
    talents: None,
};

const ABILITIES: &[AbilityDef] = &[
    SPROUT,
    TELEPORTATION,
    FORCE_OF_NATURE,
    CURSE_OF_THE_FOREST,
    WRATH_OF_NATURE,
    SPIRIT_OF_THE_FOREST,
];

const EFFECTS: &[EffectDef] = &[
    effect!(fleeting, TELEPORTATION_SHIELD),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, CURSE_OF_THE_FOREST).with_stat(stats::curse_of_the_forest)
    },
    effect!(dispellable_debuff, WRATH_OF_NATURE_ENTANGLE),
    effect!(buff, WRATH_OF_NATURE_BUFF),
    effect!(buff, SPIRIT_OF_THE_FOREST),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
