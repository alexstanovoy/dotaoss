pub const RATTLETRAP: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_RATTLETRAP,
    560,
);
/// Immobile Power Cog (`npc_dota_rattletrap_cog`) summoned in a ring around Clockwerk.
pub static POWER_COG_UNIT: UnitDef = crate::unit_data::RATTLETRAP_COG_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_max_hp(
        data::RATTLETRAP_POWER_COGS_V.attacks_to_destroy.first().int()
            * crate::QUARTERS_A_PIP,
    )
    .with_hit_count(Some(HitCount::pips(false)))
    .with_takes_orders(false);
pub const BATTERY_ASSAULT: AbilityDef = ability_from_data(
    AbilityId::BATTERY_ASSAULT,
    &data::RATTLETRAP_BATTERY_ASSAULT,
);
pub const POWER_COGS: AbilityDef = ability_from_data(
    AbilityId::POWER_COGS,
    &data::RATTLETRAP_POWER_COGS,
);
pub const ROCKET_FLARE: AbilityDef = ability_from_data(
    AbilityId::ROCKET_FLARE,
    &data::RATTLETRAP_ROCKET_FLARE,
);
pub const OVERCLOCKING: AbilityDef = ability_from_data(
        AbilityId::OVERCLOCKING,
        &data::RATTLETRAP_OVERCLOCKING,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const JETPACK: AbilityDef = ability_from_data(
        AbilityId::JETPACK,
        &data::RATTLETRAP_JETPACK,
    )
    .with_shard(true)
    .with_hidden(false);
pub const HOOKSHOT: AbilityDef = ability_from_data(
        AbilityId::HOOKSHOT,
        &data::RATTLETRAP_HOOKSHOT,
    )
    .with_cast_range(CastRange::Levels(data::RATTLETRAP_HOOKSHOT.cast_range));
pub const ARMOR_POWER: AbilityDef = ability_from_data(
    AbilityId::ARMOR_POWER,
    &data::RATTLETRAP_ARMOR_POWER,
);
pub const JETPACK_TOGGLE: AbilityDef = ability_from_data(
        AbilityId::JETPACK_TOGGLE,
        &data::RATTLETRAP_JETPACK_TOGGLE,
    )
    .with_hidden(false);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::RATTLETRAP,
    key: "npc_dota_hero_rattletrap",
    unit: &RATTLETRAP,
    abilities: &[
        AbilityId::BATTERY_ASSAULT,
        AbilityId::POWER_COGS,
        AbilityId::ROCKET_FLARE,
        AbilityId::OVERCLOCKING,
        AbilityId::JETPACK,
        AbilityId::HOOKSHOT,
        AbilityId::ARMOR_POWER,
        AbilityId::JETPACK_TOGGLE,
    ],
    innate: Some(AbilityId::ARMOR_POWER),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::BATTERY_ASSAULT.0, "modifier_rattletrap_battery_assault", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::POWER_COG.0, "modifier_rattletrap_cog", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    EffectDef {
    strong_dispellable: true,
    states: crate::StateRow::always(crate::State::STUNNED),
    ..debuff(EffectId::POWER_COG_PUSH.0, "modifier_rattletrap_cog_push", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    dispellable_debuff(EffectId::ROCKET_FLARE_SLOW.0, "modifier_rattletrap_rocket_flare_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::rocket_flare_slow),
    buff(EffectId::OVERCLOCKING.0, "modifier_rattletrap_overclocking", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::OVERCLOCKING_DEBUFF.0, "modifier_rattletrap_overheated", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::overclocking_debuff),
    fleeting(EffectId::JETPACK.0, "modifier_rattletrap_jetpack", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::jetpack),
    buff(EffectId::HOOKSHOT.0, "modifier_rattletrap_hookshot", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::PHASED)),
    gathered(EffectId::ARMOR_POWER_CHAINMAIL.0, "modifier_rattletrap_junk_mail", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::armor_power_chainmail),
    buff(EffectId::JETPACK_TRACKER.0, "modifier_rattletrap_jetpack_tracker", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        BATTERY_ASSAULT,
        POWER_COGS,
        ROCKET_FLARE,
        OVERCLOCKING,
        JETPACK,
        HOOKSHOT,
        ARMOR_POWER,
        JETPACK_TOGGLE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_RATTLETRAP,
    ability_data: data::ABILITY_ROWS,
};
/// Armor Power damage amplification in hundred-thousandths of a percent per armor point.
pub const ARMOR_POWER_PER_ARMOR: i64 = 55_845;
