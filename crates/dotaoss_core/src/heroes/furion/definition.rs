unit!(600);

/// Base Treant summoned by Nature's Call (`npc_dota_furion_treant`).
/// Level-scaled HP, damage, armor, and move speed are applied via `StatBonus` / `StatMod` on spawn.
pub const TREANT_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_furion_treant"),
    kind: UnitKind::CreepNeutral,
    max_hp: 550,
    hp_regen: crate::hero_data::per_tick_of(crate::Dec::of("2.5")),
    damage: 15,
    damage_spread: 3,
    attack_range: 125,
    acquisition: 500,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 467,
    attack_backswing: 533,
    armor: 0,
    magic_resist_pct: 25,
    tree_walking: true,
    move_speed: 300,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 500,
    night_vision: 500,
    collision: 16,
    bound: 16,
    bounty_gold: GoldRange {
        min: data::FURION_FORCE_OF_NATURE_V
            .treant_gold_bounty_min
            .at(0)
            .int(),
        max: data::FURION_FORCE_OF_NATURE_V
            .treant_gold_bounty_max
            .at(0)
            .int(),
    },
    bounty_xp: data::FURION_FORCE_OF_NATURE_V.treant_xp_bounty.at(0).int(),
    ..BARE_UNIT
};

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
    effect!(buff, TELEPORTATION_SHIELD),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, CURSE_OF_THE_FOREST).with_stat(stats::curse_of_the_forest)
    },
    effect!(dispellable_debuff, WRATH_OF_NATURE_ENTANGLE),
    effect!(buff, WRATH_OF_NATURE_BUFF),
    effect!(buff, SPIRIT_OF_THE_FOREST),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
