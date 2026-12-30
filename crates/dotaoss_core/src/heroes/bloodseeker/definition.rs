pub const BLOODRAGE_DATA: &AbilityData = &data::BLOODSEEKER_BLOODRAGE;
pub const BLOOD_RITE_DATA: &AbilityData = &data::BLOODSEEKER_BLOOD_BATH;
pub const THIRST_DATA: &AbilityData = &data::BLOODSEEKER_THIRST;
pub const SANGUIVORE_DATA: &AbilityData = &data::BLOODSEEKER_SANGUIVORE;
pub const RUPTURE_DATA: &AbilityData = &data::BLOODSEEKER_RUPTURE;
pub const BLOODSEEKER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_BLOODSEEKER,
    740,
);
pub const BLOODRAGE: AbilityDef = ability_from_data(
        AbilityId::BLOODRAGE,
        &data::BLOODSEEKER_BLOODRAGE,
    )
    .with_procs_magic_stick(false);
pub const BLOOD_RITE: AbilityDef = ability_from_data(
    AbilityId::BLOOD_RITE,
    &data::BLOODSEEKER_BLOOD_BATH,
);
pub const THIRST: AbilityDef = ability_from_data(
    AbilityId::THIRST,
    &data::BLOODSEEKER_THIRST,
);
pub const SANGUIVORE: AbilityDef = ability_from_data(
    AbilityId::SANGUIVORE,
    &data::BLOODSEEKER_SANGUIVORE,
);
pub const RUPTURE: AbilityDef = ability_from_data(
        AbilityId::RUPTURE,
        &data::BLOODSEEKER_RUPTURE,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Value(&data::BLOODSEEKER_RUPTURE_V.ability_cast_range));
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::BLOODRAGE,
    AbilityId::BLOOD_RITE,
    AbilityId::THIRST,
    AbilityId::RUPTURE,
    AbilityId::SANGUIVORE,
];
const ABILITIES: &[AbilityDef] = &[BLOODRAGE, BLOOD_RITE, THIRST, RUPTURE, SANGUIVORE];
const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::BLOODRAGE.0, "modifier_bloodseeker_bloodrage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bloodrage),
    buff(EffectId::BLOODSEEKER_THIRST_SPEED.0, "modifier_bloodseeker_thirst_speed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::thirst_speed),
    debuff(EffectId::BLOODSEEKER_THIRST_VISION.0, "modifier_bloodseeker_thirst_vision", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(200, true),
    debuff(EffectId::BLOODSEEKER_RUPTURE.0, "modifier_bloodseeker_rupture", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::BLOODSEEKER,
        key: data::NPC_DOTA_HERO_BLOODSEEKER.key,
        unit: &BLOODSEEKER,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::SANGUIVORE),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BLOODSEEKER,
    ability_data: data::ABILITY_ROWS,
};
