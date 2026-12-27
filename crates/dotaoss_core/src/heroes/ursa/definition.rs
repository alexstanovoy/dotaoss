pub const URSA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_URSA, 300);
pub const EARTHSHOCK: AbilityDef = ability_from_data(
    AbilityId::EARTHSHOCK,
    &data::URSA_EARTHSHOCK,
);
pub const OVERPOWER: AbilityDef = ability_from_data(
    AbilityId::OVERPOWER,
    &data::URSA_OVERPOWER,
);
pub const FURY_SWIPES: AbilityDef = ability_from_data(
    AbilityId::FURY_SWIPES,
    &data::URSA_FURY_SWIPES,
);
pub const MAUL: AbilityDef = ability_from_data(AbilityId::MAUL, &data::URSA_MAUL);
pub const URSA_ENRAGE: AbilityDef = ability_from_data(
    AbilityId::URSA_ENRAGE,
    &data::URSA_ENRAGE,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::EARTHSHOCK,
    AbilityId::OVERPOWER,
    AbilityId::FURY_SWIPES,
    AbilityId::URSA_ENRAGE,
    AbilityId::MAUL,
];
pub const ABILITIES: &[AbilityDef] = &[
    EARTHSHOCK,
    OVERPOWER,
    FURY_SWIPES,
    URSA_ENRAGE,
    MAUL,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::EARTHSHOCK_SLOW.0, "modifier_ursa_earthshock", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::earthshock_slow),
    buff(EffectId::EARTHSHOCK_MOVE.0, "modifier_ursa_earthshock_move", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::OVERPOWER.0, "modifier_ursa_overpower", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::overpower),
    debuff(EffectId::FURY_SWIPES.0, "modifier_ursa_fury_swipes_damage_increase", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::URSA_ENRAGE.0, "modifier_ursa_enrage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::enrage),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::URSA,
    key: data::NPC_DOTA_HERO_URSA.key,
    unit: &URSA,
    abilities: ABILITY_IDS,
    innate: Some(AbilityId::MAUL),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_URSA,
    ability_data: data::ABILITY_ROWS,
};
