pub const FURION: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_FURION, 600);
/// Base Treant summoned by Nature's Call (`npc_dota_furion_treant`).
/// Level-scaled HP, damage, armor, and move speed are applied via `StatBonus` / `StatMod` on spawn.
pub const TREANT_UNIT: UnitDef = crate::unit_data::FURION_TREANT_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_attack_backswing(533)
    .with_damage(crate::unit_data::FURION_TREANT_DEF.damage, 0)
    .with_tree_walking(true)
    .with_vision(
        data::FURION_FORCE_OF_NATURE_V.treant_vision_day.first().int(),
        data::FURION_FORCE_OF_NATURE_V.treant_vision_night.first().int(),
    )
    .with_bounty_gold(GoldRange {
        min: data::FURION_FORCE_OF_NATURE_V.treant_gold_bounty_min.first().int(),
        max: data::FURION_FORCE_OF_NATURE_V.treant_gold_bounty_max.first().int(),
    })
    .with_bounty_xp(data::FURION_FORCE_OF_NATURE_V.treant_xp_bounty.first().int());
pub const SPROUT: AbilityDef = ability_from_data(AbilityId::SPROUT, &data::FURION_SPROUT)
    .with_cast_range(CastRange::Levels(data::FURION_SPROUT.cast_range));
pub const TELEPORTATION: AbilityDef = ability_from_data(
    AbilityId::TELEPORTATION,
    &data::FURION_TELEPORTATION,
);
pub const FORCE_OF_NATURE: AbilityDef = ability_from_data(
    AbilityId::FORCE_OF_NATURE,
    &data::FURION_FORCE_OF_NATURE,
);
pub const CURSE_OF_THE_FOREST: AbilityDef = ability_from_data(
        AbilityId::CURSE_OF_THE_FOREST,
        &data::FURION_CURSE_OF_THE_FOREST,
    )
    .with_shard(true)
    .with_hidden(false);
pub const WRATH_OF_NATURE: AbilityDef = ability_from_data(
    AbilityId::WRATH_OF_NATURE,
    &data::FURION_WRATH_OF_NATURE,
);
pub const SPIRIT_OF_THE_FOREST: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_OF_THE_FOREST,
    &data::FURION_SPIRIT_OF_THE_FOREST,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::FURION,
    key: "npc_dota_hero_furion",
    unit: &FURION,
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
    fleeting(EffectId::TELEPORTATION_SHIELD.0, "modifier_furion_teleport_shield", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::CURSE_OF_THE_FOREST.0, "modifier_furion_curse_of_the_forest", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::curse_of_the_forest),
    dispellable_debuff(EffectId::WRATH_OF_NATURE_ENTANGLE.0, "modifier_furion_sprout_entangle", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::WRATH_OF_NATURE_BUFF.0, "modifier_furion_wrathofnature_buff_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SPIRIT_OF_THE_FOREST.0, "modifier_furion_spirit_of_the_forest", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_FURION,
    ability_data: data::ABILITY_ROWS,
};
