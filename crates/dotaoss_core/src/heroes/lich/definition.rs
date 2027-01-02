pub const LICH_FROST_NOVA: &AbilityData = &data::LICH_FROST_NOVA;
pub const LICH_FROST_SHIELD: &AbilityData = &data::LICH_FROST_SHIELD;
pub const LICH_SINISTER_GAZE: &AbilityData = &data::LICH_SINISTER_GAZE;
pub const LICH_ICE_SPIRE: &AbilityData = &data::LICH_ICE_SPIRE;
pub const LICH_DEATH_CHARGE: &AbilityData = &data::LICH_DEATH_CHARGE;
pub const LICH_CHAIN_FROST: &AbilityData = &data::LICH_CHAIN_FROST;
/// Lich: ranged intelligence hero at Dota 7.42's numbers (attack backswing 0.54s).
pub const LICH: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_LICH, 540);
/// Shard Ice Spire unit (`npc_dota_lich_ice_spire`: `4` hero hits / `16` creep hits to destroy).
/// Build 7029 live probe: `hull=16, pad=36, NoUnitCollision=false` (heroes detour around it),
/// so both VPK `collision` and `bound` are preserved directly.
pub const ICE_SPIRE_UNIT: UnitDef = crate::unit_data::LICH_ICE_SPIRE_DEF
    .with_kind(UnitKind::Ward)
    .with_neutral_ward_target(true)
    .with_max_hp(data::LICH_ICE_SPIRE_V.max_hero_attacks.first().int() * QUARTERS_A_PIP)
    .with_hit_count(Some(HitCount::pips(false)))
    .with_takes_orders(false);
/// How often Sinister Gaze drains mana, from the moment it takes hold; no value of it says so.
pub const SINISTER_GAZE_DRAIN_PERIOD: Period = Period::of_millis::<100>();
pub const FROST_BLAST: AbilityDef = ability_from_data(
        AbilityId::FROST_BLAST,
        &data::LICH_FROST_NOVA,
    )
    .with_block(BlockTiming::Cast);
pub const FROST_SHIELD: AbilityDef = ability_from_data(
        AbilityId::FROST_SHIELD,
        &data::LICH_FROST_SHIELD,
    )
    .with_targets(
        TargetFilter::of(
            &[
                UnitKind::Hero,
                UnitKind::CreepMelee,
                UnitKind::CreepRanged,
                UnitKind::CreepSiege,
                UnitKind::CreepFlagbearer,
                UnitKind::CreepNeutral,
                UnitKind::Tower,
                UnitKind::Barracks,
                UnitKind::Filler,
                UnitKind::Ancient,
            ],
            true,
        ),
    );
pub const SINISTER_GAZE: AbilityDef = ability_from_data(
        AbilityId::SINISTER_GAZE,
        &data::LICH_SINISTER_GAZE,
    )
    .with_block(BlockTiming::Cast);
pub const ICE_SPIRE: AbilityDef = ability_from_data(
        AbilityId::ICE_SPIRE,
        &data::LICH_ICE_SPIRE,
    )
    .with_shard(true)
    .with_hidden(false);
pub const DEATH_CHARGE: AbilityDef = ability_from_data(
    AbilityId::DEATH_CHARGE,
    &data::LICH_DEATH_CHARGE,
);
pub const CHAIN_FROST: AbilityDef = ability_from_data(
        AbilityId::CHAIN_FROST,
        &data::LICH_CHAIN_FROST,
    )
    .with_block(BlockTiming::Impact);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LICH,
    key: data::NPC_DOTA_HERO_LICH.key,
    unit: &LICH,
    abilities: &[
        AbilityId::FROST_BLAST,
        AbilityId::FROST_SHIELD,
        AbilityId::SINISTER_GAZE,
        AbilityId::ICE_SPIRE,
        AbilityId::DEATH_CHARGE,
        AbilityId::CHAIN_FROST,
    ],
    innate: Some(AbilityId::DEATH_CHARGE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::LICH_FROSTNOVA_SLOW.0, "modifier_lich_frostnova_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::frost_nova_slow),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::LICH_FROST_SHIELD.0, "modifier_lich_frost_shield", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::frost_shield).with_hit_time_incoming_damage(),
    dispellable_debuff(EffectId::LICH_FROST_SHIELD_SLOW.0, "modifier_lich_frost_shield_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::frost_shield_slow),
    dispellable_debuff(EffectId::LICH_SINISTER_GAZE.0, "modifier_lich_sinister_gaze", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_steers_movement().with_states(crate::StateRow::always(
                crate::State::SILENCED
                    .union(crate::State::MUTED)
                    .union(crate::State::DISARMED)
                    .union(crate::State::PHASED),
            ),),
    dispellable_debuff(EffectId::LICH_CHAINFROST_SLOW.0, "modifier_lich_chainfrost_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::chain_frost_slow),
    buff(EffectId::LICH_ICE_SPIRE.0, "modifier_lich_ice_spire", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    crate::effect::debuff(EffectId::LICH_ICE_SPIRE_DEBUFF.0, "modifier_lich_ice_spire_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ice_spire_debuff),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        FROST_BLAST,
        FROST_SHIELD,
        SINISTER_GAZE,
        ICE_SPIRE,
        DEATH_CHARGE,
        CHAIN_FROST,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LICH,
    ability_data: data::ABILITY_ROWS,
};
