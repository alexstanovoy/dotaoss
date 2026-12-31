pub const ENIGMA: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ENIGMA, 770);
/// Ranged Eidolon base stats by Demonic Summoning rank (Lesser / Eidolon / Greater / Dire),
/// imported from `npc_dota_{lesser_,greater_,dire_,}eidolon` with `enigma_demonic_conversion`
/// per-rank overrides.
const fn eidolon_unit(base: UnitDef, level: usize) -> UnitDef {
    let v = &data::ENIGMA_DEMONIC_CONVERSION_V;
    let spread_half = v.eidolon_damage_spread.at(level).int();
    let base_dmg = v.eidelon_base_damage.at(level).int();
    base.with_kind(UnitKind::CreepNeutral)
        .with_max_hp(v.eidelon_max_health.at(level).int())
        .with_damage(base_dmg - spread_half, spread_half * 2)
        .with_attack_range(v.eidolon_attack_range.at(level).int())
        .with_attack_backswing(400)
        .with_move_speed(v.eidelon_base_movespeed.at(level).int())
        .with_bounty_gold(
            GoldRange::new(
                v.eidolon_gold_bounty_min.at(level).int(),
                v.eidolon_gold_bounty_max.at(level).int(),
            ),
        )
        .with_bounty_xp(v.eidolon_xp_bounty.at(level).int())
}
/// Ranged Eidolon unit definitions by Demonic Summoning rank (`0..=3`).
pub const EIDOLON_UNITS: [UnitDef; 4] = [
    eidolon_unit(crate::unit_data::LESSER_EIDOLON_DEF, 0),
    eidolon_unit(crate::unit_data::EIDOLON_DEF, 1),
    eidolon_unit(crate::unit_data::GREATER_EIDOLON_DEF, 2),
    eidolon_unit(crate::unit_data::DIRE_EIDOLON_DEF, 3),
];
/// Rank-1 Eidolon definition for generic unit registry tables.
pub const EIDOLON_UNIT: UnitDef = EIDOLON_UNITS[0];
pub const MALEFICE: AbilityDef = ability_from_data(
        AbilityId::MALEFICE,
        &data::ENIGMA_MALEFICE,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::ENIGMA_MALEFICE.cast_range));
/// Flat `AbilityHealthCost` by level.
pub const DEMONIC_CONVERSION_HEALTH_COST: [i32; 4] = [75, 100, 125, 150];
/// `vision_cone` from Event Horizon, kept in hundred-thousandths for its angular cutoff.
pub const EVENT_HORIZON_VISION_CONE: i128 = 8_715;
pub const DEMONIC_CONVERSION: AbilityDef = ability_from_data(
    AbilityId::DEMONIC_CONVERSION,
    &data::ENIGMA_DEMONIC_CONVERSION,
);
pub const MIDNIGHT_PULSE: AbilityDef = ability_from_data(
    AbilityId::MIDNIGHT_PULSE,
    &data::ENIGMA_MIDNIGHT_PULSE,
);
pub const BLACK_HOLE: AbilityDef = ability_from_data(
    AbilityId::BLACK_HOLE,
    &data::ENIGMA_BLACK_HOLE,
);
pub const EVENT_HORIZON: AbilityDef = ability_from_data(
    AbilityId::EVENT_HORIZON,
    &data::ENIGMA_EVENT_HORIZON,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MALEFICE,
    AbilityId::DEMONIC_CONVERSION,
    AbilityId::MIDNIGHT_PULSE,
    AbilityId::BLACK_HOLE,
    AbilityId::EVENT_HORIZON,
];
const ABILITIES: &[AbilityDef] = &[
    MALEFICE,
    DEMONIC_CONVERSION,
    MIDNIGHT_PULSE,
    BLACK_HOLE,
    EVENT_HORIZON,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::ENIGMA_MALEFICE.0, "modifier_enigma_malefice", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_on_death_remove(),
    buff(EffectId::ENIGMA_EIDOLON.0, "modifier_demonic_conversion", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::eidolon),
    debuff(EffectId::ENIGMA_MIDNIGHT_PULSE.0, "modifier_enigma_midnight_pulse_damage", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::ENIGMA_EVENT_HORIZON.0, "modifier_enigma_event_horizon_aura_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::event_horizon),
    debuff(EffectId::ENIGMA_BLACK_HOLE.0, "modifier_enigma_black_hole_pull", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::ENIGMA_BLACK_HOLE_SCEPTER_PULL.0, "modifier_enigma_black_hole_pull_scepter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(15) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::ENIGMA,
        key: data::NPC_DOTA_HERO_ENIGMA.key,
        unit: &ENIGMA,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::EVENT_HORIZON),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ENIGMA,
    ability_data: data::ABILITY_ROWS,
};
