pub const D_FIREBLAST: &AbilityData = &data::OGRE_MAGI_FIREBLAST;
pub const D_IGNITE: &AbilityData = &data::OGRE_MAGI_IGNITE;
pub const D_BLOODLUST: &AbilityData = &data::OGRE_MAGI_BLOODLUST;
pub const D_UNREFINED: &AbilityData = &data::OGRE_MAGI_UNREFINED_FIREBLAST;
pub const D_SHIELD: &AbilityData = &data::OGRE_MAGI_SMASH;
pub const D_DUMB_LUCK: &AbilityData = &data::OGRE_MAGI_DUMB_LUCK;
pub const D_MULTICAST: &AbilityData = &data::OGRE_MAGI_MULTICAST;
pub const OGRE_MAGI: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_OGRE_MAGI, 300);
pub const FIREBLAST: AbilityDef = ability_from_data(AbilityId::FIREBLAST, D_FIREBLAST)
    .with_block(BlockTiming::Cast);
pub const IGNITE: AbilityDef = ability_from_data(AbilityId::IGNITE, D_IGNITE)
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::Levels(D_IGNITE.cast_range));
pub const BLOODLUST: AbilityDef = ability_from_data(AbilityId::BLOODLUST, D_BLOODLUST);
pub const UNREFINED_FIREBLAST: AbilityDef = ability_from_data(
        AbilityId::UNREFINED_FIREBLAST,
        D_UNREFINED,
    )
    .with_block(BlockTiming::Cast)
    .with_scepter(true)
    .with_hidden(false);
pub const FIRE_SHIELD: AbilityDef = ability_from_data(AbilityId::FIRE_SHIELD, D_SHIELD)
    .with_shard(true)
    .with_hidden(false);
pub const DUMB_LUCK: AbilityDef = ability_from_data(AbilityId::DUMB_LUCK, D_DUMB_LUCK);
pub const MULTICAST: AbilityDef = ability_from_data(AbilityId::MULTICAST, D_MULTICAST);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::OGRE_MAGI,
    key: data::NPC_DOTA_HERO_OGRE_MAGI.key,
    unit: &OGRE_MAGI,
    abilities: &[
        AbilityId::FIREBLAST,
        AbilityId::IGNITE,
        AbilityId::BLOODLUST,
        AbilityId::UNREFINED_FIREBLAST,
        AbilityId::FIRE_SHIELD,
        AbilityId::MULTICAST,
        AbilityId::DUMB_LUCK,
    ],
    innate: Some(AbilityId::DUMB_LUCK),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::OGRE_IGNITE.0, "modifier_ogre_magi_ignite", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ignite),
    fleeting(EffectId::BLOODLUST.0, "modifier_ogre_magi_bloodlust", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bloodlust),
    fleeting(EffectId::FIRE_SHIELD.0, "modifier_ogre_magi_smash_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        FIREBLAST,
        IGNITE,
        BLOODLUST,
        UNREFINED_FIREBLAST,
        FIRE_SHIELD,
        DUMB_LUCK,
        MULTICAST,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_OGRE_MAGI,
    ability_data: data::ABILITY_ROWS,
};
