pub const BREWMASTER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_BREWMASTER,
    650,
);
pub const THUNDER_CLAP: AbilityDef = ability_from_data(
    AbilityId::THUNDER_CLAP,
    &data::BREWMASTER_THUNDER_CLAP,
);
pub const CINDER_BREW: AbilityDef = ability_from_data(
    AbilityId::CINDER_BREW,
    &data::BREWMASTER_CINDER_BREW,
);
pub const DRUNKEN_BRAWLER: AbilityDef = ability_from_data(
    AbilityId::DRUNKEN_BRAWLER,
    &data::BREWMASTER_DRUNKEN_BRAWLER,
);
pub const LIQUID_COURAGE: AbilityDef = ability_from_data(
        AbilityId::LIQUID_COURAGE,
        &data::BREWMASTER_LIQUID_COURAGE,
    )
    .with_granted_at(1);
pub const PRIMAL_SPLIT: AbilityDef = ability_from_data(
    AbilityId::PRIMAL_SPLIT,
    &data::BREWMASTER_PRIMAL_SPLIT,
);
pub const HURL_BOULDER: AbilityDef = ability_from_data(
        AbilityId::HURL_BOULDER,
        &data::BREWMASTER_EARTH_HURL_BOULDER,
    )
    .with_block(BlockTiming::Impact);
pub const DEMOLISH: AbilityDef = ability_from_data(
    AbilityId::DEMOLISH,
    &data::BREWMASTER_EARTH_PULVERIZE,
);
pub const EARTH_ELEMENT: AbilityDef = ability_from_data(
    AbilityId::EARTH_ELEMENT,
    &data::BREWMASTER_EARTH_SPELL_IMMUNITY,
);
pub const DISPEL_MAGIC: AbilityDef = ability_from_data(
    AbilityId::DISPEL_MAGIC,
    &data::BREWMASTER_STORM_DISPEL_MAGIC,
);
pub const STORM_CYCLONE: AbilityDef = ability_from_data(
        AbilityId::STORM_CYCLONE,
        &data::BREWMASTER_STORM_CYCLONE,
    )
    .with_block(BlockTiming::Cast);
pub const WIND_WALK: AbilityDef = ability_from_data(
    AbilityId::WIND_WALK,
    &data::BREWMASTER_STORM_WIND_WALK,
);
pub const CINDER_DASH: AbilityDef = ability_from_data(
    AbilityId::CINDER_DASH,
    &data::BREWMASTER_FIRE_PULL,
);
pub const PERMANENT_IMMOLATION: AbilityDef = ability_from_data(
    AbilityId::PERMANENT_IMMOLATION,
    &data::BREWMASTER_FIRE_PERMANENT_IMMOLATION,
);
pub const PERMANENT_PHASE: AbilityDef = ability_from_data(
    AbilityId::PERMANENT_PHASE,
    &data::BREWMASTER_FIRE_PHASE,
);
/// Each Brewling's slot five: hidden and refused until a Scepter enables it.
pub const PRIMAL_SPLIT_CANCEL: AbilityDef = ability_from_data(
    AbilityId::PRIMAL_SPLIT_CANCEL,
    &data::BREWMASTER_PRIMAL_SPLIT_CANCEL,
);
/// The `Level` `npc_units.txt` gives the Brewlings of each Primal Split rank: 7 at the first,
/// 8 at the others (`npc_dota_brewmaster_earth_2` to `_4`, and so for Storm and Fire).
pub const BREWLING_LEVELS: [u8; 4] = [
    crate::unit_data::BREWMASTER_EARTH_1_DEF.base_level,
    crate::unit_data::BREWMASTER_EARTH_2_DEF.base_level,
    crate::unit_data::BREWMASTER_EARTH_3_DEF.base_level,
    crate::unit_data::BREWMASTER_EARTH_4_DEF.base_level,
];
const fn brewling(base: UnitDef) -> UnitDef {
    base.with_kind(UnitKind::CreepNeutral).with_attack_backswing(500)
}
/// The Earth, Storm and Fire Brewlings in their return priority, each at Primal Split's
/// levels one to three and the Scepter's fourth (imported from `npc_units.txt`).
pub const BREWLING_UNITS: [[UnitDef; 4]; 3] = [
    [
        brewling(crate::unit_data::BREWMASTER_EARTH_1_DEF),
        brewling(crate::unit_data::BREWMASTER_EARTH_2_DEF),
        brewling(crate::unit_data::BREWMASTER_EARTH_3_DEF),
        brewling(crate::unit_data::BREWMASTER_EARTH_4_DEF),
    ],
    [
        brewling(crate::unit_data::BREWMASTER_STORM_1_DEF),
        brewling(crate::unit_data::BREWMASTER_STORM_2_DEF),
        brewling(crate::unit_data::BREWMASTER_STORM_3_DEF),
        brewling(crate::unit_data::BREWMASTER_STORM_4_DEF),
    ],
    [
        brewling(crate::unit_data::BREWMASTER_FIRE_1_DEF),
        brewling(crate::unit_data::BREWMASTER_FIRE_2_DEF),
        brewling(crate::unit_data::BREWMASTER_FIRE_3_DEF),
        brewling(crate::unit_data::BREWMASTER_FIRE_4_DEF),
    ],
];
/// Each Brewling's three spells, in its HUD slots zero to two.
pub const BREWLING_KITS: [[AbilityId; 3]; 3] = [
    [AbilityId::HURL_BOULDER, AbilityId::DEMOLISH, AbilityId::EARTH_ELEMENT],
    [AbilityId::DISPEL_MAGIC, AbilityId::STORM_CYCLONE, AbilityId::WIND_WALK],
    [AbilityId::CINDER_DASH, AbilityId::PERMANENT_IMMOLATION, AbilityId::PERMANENT_PHASE],
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BREWMASTER,
    key: data::NPC_DOTA_HERO_BREWMASTER.key,
    unit: &BREWMASTER,
    abilities: &[
        AbilityId::THUNDER_CLAP,
        AbilityId::CINDER_BREW,
        AbilityId::DRUNKEN_BRAWLER,
        AbilityId::LIQUID_COURAGE,
        AbilityId::PRIMAL_SPLIT,
    ],
    innate: Some(AbilityId::LIQUID_COURAGE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::THUNDER_CLAP.0, "modifier_brewmaster_thunder_clap", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::thunder_clap),
    dispellable_debuff(EffectId::CINDER_BREW.0, "modifier_brewmaster_cinder_brew", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::OverPulses,
}).with_stat(stats::cinder_brew),
    dispellable_debuff(EffectId::CINDER_BREW_IGNITE.0, "modifier_brewmaster_cinder_brew_ignite", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::OverPulses,
}),
    buff(EffectId::DRUNKEN_BRAWLER.0, "modifier_brewmaster_drunken_brawler", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::drunken_brawler),
    buff(EffectId::BREWED_UP.0, "modifier_brewmaster_drunken_brawler_brewed_up", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LIQUID_COURAGE.0, "modifier_brewmaster_liquid_courage_passive", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::liquid_courage),
    buff(EffectId::EARTH_ELEMENT.0, "modifier_brewmaster_earth_spell_immunity", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::earth_element),
    dispellable_debuff(EffectId::STORM_CYCLONE.0, "modifier_brewmaster_storm_cyclone", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::WIND_WALK.0, "modifier_brewmaster_storm_wind_walk", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::wind_walk),
    buff(EffectId::PERMANENT_PHASE.0, "modifier_brewmaster_primal_split_fire_phase", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::permanent_phase),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        THUNDER_CLAP,
        CINDER_BREW,
        DRUNKEN_BRAWLER,
        LIQUID_COURAGE,
        PRIMAL_SPLIT,
        HURL_BOULDER,
        DEMOLISH,
        EARTH_ELEMENT,
        DISPEL_MAGIC,
        STORM_CYCLONE,
        WIND_WALK,
        CINDER_DASH,
        PERMANENT_IMMOLATION,
        PERMANENT_PHASE,
        PRIMAL_SPLIT_CANCEL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BREWMASTER,
    ability_data: data::ABILITY_ROWS,
};
