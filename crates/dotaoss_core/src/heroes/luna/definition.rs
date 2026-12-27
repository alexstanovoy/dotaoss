pub const LUNA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LUNA, 540);
/// Where the first glaive of Lunar Orbit starts, due north. This and what follows are measured on
/// Dota 7.42a (build 7029); the script gives the nominal radius and speed alone.
pub const LUNAR_ORBIT_START: Angle = Angle::from_brads(1 << 14);
/// How wide the glaives orbit, in percent of the script's radius: 252 of 225.
pub const LUNAR_ORBIT_RADIUS_PERCENT: i32 = 112;
/// How fast they spread out, in percent of their speed times the script's scale of it: 448 units
/// a second at 160 degrees a second.
pub const LUNAR_ORBIT_EXPANSION_PERCENT: i32 = 70;
/// The part of the script's speed they turn at once they have spread: 119.5 degrees a second of
/// 160.
pub const LUNAR_ORBIT_SETTLED_TURN: (u32, u32) = (56, 75);
/// The most Eclipses that go on at once in a match.
pub const MAX_ECLIPSES: usize = 16;
pub const LUCENT_BEAM: AbilityDef = ability_from_data(
        AbilityId::LUCENT_BEAM,
        &data::LUNA_LUCENT_BEAM,
    )
    .with_block(BlockTiming::Cast);
pub const LUNAR_ORBIT: AbilityDef = ability_from_data(
    AbilityId::LUNAR_ORBIT,
    &data::LUNA_LUNAR_ORBIT,
);
pub const MOON_GLAIVE: AbilityDef = ability_from_data(
    AbilityId::MOON_GLAIVE,
    &data::LUNA_MOON_GLAIVE,
);
pub const LUNAR_BLESSING: AbilityDef = ability_from_data(
    AbilityId::LUNAR_BLESSING,
    &data::LUNA_LUNAR_BLESSING,
);
pub const ECLIPSE: AbilityDef = ability_from_data(
        AbilityId::ECLIPSE,
        &data::LUNA_ECLIPSE,
    )
    .with_cast_range(CastRange::Value(&data::LUNA_ECLIPSE_V.ability_cast_range));
pub const ABILITIES: &[AbilityDef] = &[
    LUCENT_BEAM,
    LUNAR_ORBIT,
    MOON_GLAIVE,
    LUNAR_BLESSING,
    ECLIPSE,
];
pub const EFFECTS: &[EffectDef] = &[
    buff(EffectId::LUNAR_ORBIT.0, "modifier_luna_moon_glaive_shield", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::lunar_orbit),
    buff(EffectId::LUNAR_BLESSING.0, "modifier_luna_lunar_blessing_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::lunar_blessing),
    buff(EffectId::ECLIPSE.0, "modifier_luna_eclipse", crate::EffectPolicy {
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
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LUNA,
    key: "npc_dota_hero_luna",
    unit: &LUNA,
    abilities: &[
        AbilityId::LUCENT_BEAM,
        AbilityId::LUNAR_ORBIT,
        AbilityId::MOON_GLAIVE,
        AbilityId::LUNAR_BLESSING,
        AbilityId::ECLIPSE,
    ],
    innate: Some(AbilityId::LUNAR_BLESSING),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LUNA,
    ability_data: data::ABILITY_ROWS,
};
