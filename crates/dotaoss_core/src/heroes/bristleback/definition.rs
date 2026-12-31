pub const VISCOUS_NASAL_GOO_DATA: &AbilityData = &data::BRISTLEBACK_VISCOUS_NASAL_GOO;
pub const QUILL_SPRAY_DATA: &AbilityData = &data::BRISTLEBACK_QUILL_SPRAY;
pub const BRISTLEBACK_DATA: &AbilityData = &data::BRISTLEBACK_BRISTLEBACK;
pub const HAIRBALL_DATA: &AbilityData = &data::BRISTLEBACK_HAIRBALL;
pub const WARPATH_DATA: &AbilityData = &data::BRISTLEBACK_WARPATH;
pub const PRICKLY_DATA: &AbilityData = &data::BRISTLEBACK_PRICKLY;
pub const BRISTLEBACK_HERO: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_BRISTLEBACK,
    300,
);
pub const VISCOUS_NASAL_GOO: AbilityDef = ability_from_data(
        AbilityId::VISCOUS_NASAL_GOO,
        &data::BRISTLEBACK_VISCOUS_NASAL_GOO,
    )
    .with_block(BlockTiming::Impact)
    .with_cast_range(
        CastRange::Value(&data::BRISTLEBACK_VISCOUS_NASAL_GOO_V.ability_cast_range),
    );
pub const QUILL_SPRAY: AbilityDef = ability_from_data(
    AbilityId::QUILL_SPRAY,
    &data::BRISTLEBACK_QUILL_SPRAY,
);
pub const BRISTLEBACK: AbilityDef = ability_from_data(
        AbilityId::BRISTLEBACK,
        &data::BRISTLEBACK_BRISTLEBACK,
    )
    .with_passive(false)
    .with_aim(Aim::Point)
    .with_range(0);
pub const HAIRBALL: AbilityDef = ability_from_data(
        AbilityId::HAIRBALL,
        &data::BRISTLEBACK_HAIRBALL,
    )
    .with_shard(true)
    .with_hidden(false);
pub const WARPATH: AbilityDef = ability_from_data(
    AbilityId::WARPATH,
    &data::BRISTLEBACK_WARPATH,
);
pub const PRICKLY: AbilityDef = ability_from_data(
    AbilityId::PRICKLY,
    &data::BRISTLEBACK_PRICKLY,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::VISCOUS_NASAL_GOO,
    AbilityId::QUILL_SPRAY,
    AbilityId::BRISTLEBACK,
    AbilityId::HAIRBALL,
    AbilityId::WARPATH,
    AbilityId::PRICKLY,
];
const ABILITIES: &[AbilityDef] = &[
    VISCOUS_NASAL_GOO,
    QUILL_SPRAY,
    BRISTLEBACK,
    HAIRBALL,
    WARPATH,
    PRICKLY,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::BRISTLEBACK_VISCOUS_NASAL_GOO.0, "modifier_bristleback_viscous_nasal_goo", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::viscous_nasal_goo),
    debuff(EffectId::BRISTLEBACK_QUILL_SPRAY.0, "modifier_bristleback_quill_spray", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::BRISTLEBACK_ACTIVE.0, "modifier_bristleback_active_conical_quill_spray", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bristleback_active),
    buff(EffectId::BRISTLEBACK_WARPATH.0, "modifier_bristleback_warpath", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::warpath),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::BRISTLEBACK,
        key: data::NPC_DOTA_HERO_BRISTLEBACK.key,
        unit: &BRISTLEBACK_HERO,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::PRICKLY),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BRISTLEBACK,
    ability_data: data::ABILITY_ROWS,
};
