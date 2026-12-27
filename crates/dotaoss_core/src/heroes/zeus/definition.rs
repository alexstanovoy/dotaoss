pub const ZUUS_ARC_LIGHTNING: &AbilityData = &data::ZUUS_ARC_LIGHTNING;
pub const ZUUS_LIGHTNING_BOLT: &AbilityData = &data::ZUUS_LIGHTNING_BOLT;
pub const ZUUS_HEAVENLY_JUMP: &AbilityData = &data::ZUUS_HEAVENLY_JUMP;
pub const ZUUS_CLOUD: &AbilityData = &data::ZUUS_CLOUD;
pub const ZUUS_LIGHTNING_HANDS: &AbilityData = &data::ZUUS_LIGHTNING_HANDS;
pub const ZUUS_THUNDERGODS_WRATH: &AbilityData = &data::ZUUS_THUNDERGODS_WRATH;
pub const ZUUS_STATIC_FIELD: &AbilityData = &data::ZUUS_STATIC_FIELD;
/// Zeus: ranged intelligence hero at Dota 7.42's numbers (attack backswing 0.55s).
pub const ZEUS: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ZUUS, 550);
/// Scepter Nimbus storm cloud unit (`npc_dota_zeus_cloud`: 32 quarter-pips = 8 ranged hero hits /
/// 4 melee hero hits / 16 creep hits, 500/500 vision, 125 gold, 0 XP; build 7029 live probe:
/// `hull=8, pad=18, NoUnitCollision=false`, heroes detour around it so VPK hull is preserved).
pub const NIMBUS_UNIT: UnitDef = crate::unit_data::ZEUS_CLOUD_DEF
    .with_kind(UnitKind::Ward)
    .with_neutral_ward_target(true)
    .with_blocks_camp(false)
    .with_hit_count(Some(HitCount::pips(true)));
/// Ticks into the hop that Heavenly Jump shocks: 0.1 s, which no value of the ability says.
pub const HEAVENLY_JUMP_SHOCK_TICKS: u16 = 3;
pub const ARC_LIGHTNING: AbilityDef = ability_from_data(
        AbilityId::ARC_LIGHTNING,
        &data::ZUUS_ARC_LIGHTNING,
    )
    .with_block(BlockTiming::Cast);
pub const LIGHTNING_BOLT: AbilityDef = ability_from_data(
        AbilityId::LIGHTNING_BOLT,
        &data::ZUUS_LIGHTNING_BOLT,
    )
    .with_cast_range(CastRange::EddaLevels(data::ZUUS_LIGHTNING_BOLT.cast_range));
pub const HEAVENLY_JUMP: AbilityDef = ability_from_data(
    AbilityId::HEAVENLY_JUMP,
    &data::ZUUS_HEAVENLY_JUMP,
);
pub const NIMBUS: AbilityDef = ability_from_data(AbilityId::NIMBUS, &data::ZUUS_CLOUD)
    .with_scepter(true)
    .with_hidden(false)
    .with_range(25_000);
pub const LIGHTNING_HANDS: AbilityDef = ability_from_data(
        AbilityId::LIGHTNING_HANDS,
        &data::ZUUS_LIGHTNING_HANDS,
    )
    .with_shard(true)
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
    .with_procs_magic_stick(false);
pub const THUNDERGODS_WRATH: AbilityDef = ability_from_data(
    AbilityId::THUNDERGODS_WRATH,
    &data::ZUUS_THUNDERGODS_WRATH,
);
pub const STATIC_FIELD: AbilityDef = ability_from_data(
    AbilityId::STATIC_FIELD,
    &data::ZUUS_STATIC_FIELD,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ZEUS,
    key: data::NPC_DOTA_HERO_ZUUS.key,
    unit: &ZEUS,
    abilities: &[
        AbilityId::ARC_LIGHTNING,
        AbilityId::LIGHTNING_BOLT,
        AbilityId::HEAVENLY_JUMP,
        AbilityId::NIMBUS,
        AbilityId::LIGHTNING_HANDS,
        AbilityId::THUNDERGODS_WRATH,
    ],
    innate: Some(AbilityId::STATIC_FIELD),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::ZEUS_HEAVENLY_JUMP.0, "modifier_zuus_heavenly_jump", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::PHASED)),
    dispellable_debuff(EffectId::ZEUS_STATIC_FIELD_SLOW.0, "modifier_zuus_static_field_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::static_field_slow),
    gathered(EffectId::ZEUS_LIGHTNING_HANDS.0, "modifier_zuus_lightning_hands", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::lightning_hands),
    buff(EffectId::ZEUS_CLOUD.0, "modifier_zuus_cloud", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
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
        ARC_LIGHTNING,
        LIGHTNING_BOLT,
        HEAVENLY_JUMP,
        NIMBUS,
        LIGHTNING_HANDS,
        THUNDERGODS_WRATH,
        STATIC_FIELD,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ZUUS,
    ability_data: data::ABILITY_ROWS,
};
