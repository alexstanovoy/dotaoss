pub const TECHIES: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_TECHIES, 500);
/// Invisible destroyable Proximity Mine (`npc_dota_techies_land_mine`, 4 quarter-pips = 1 hero hit).
/// Build 7029 live probe: `hull=8, pad=18, NoUnitCollision=true` (`modifier_techies_land_mine`),
/// so `collision` is zeroed while preserving VPK `bound`.
pub const PROXIMITY_MINE_UNIT: UnitDef = crate::unit_data::TECHIES_LAND_MINE_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_collision(0)
    .with_hit_count(Some(HitCount::pips(false)));
/// Destroyable Mutually Assured Destruction barrel (`npc_dota_techies_innate_mine`: 12 quarter-pips
/// = 3 hero attacks, 700/700 vision, 10 gold, 6 XP). Build 7029 live probe: `hull=24, pad=27,
/// NoUnitCollision=true` (`modifier_phased`), so `collision` is zeroed while preserving VPK `bound`.
pub const MAD_BARREL_UNIT: UnitDef = crate::unit_data::TECHIES_INNATE_MINE_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_collision(0)
    .with_hit_count(Some(HitCount::pips(false)));
pub const STICKY_BOMB: AbilityDef = ability_from_data(
    AbilityId::STICKY_BOMB,
    &data::TECHIES_STICKY_BOMB,
);
pub const REACTIVE_TAZER: AbilityDef = ability_from_data(
    AbilityId::REACTIVE_TAZER,
    &data::TECHIES_REACTIVE_TAZER,
);
pub const BLAST_OFF: AbilityDef = ability_from_data(
    AbilityId::BLAST_OFF,
    &data::TECHIES_SUICIDE,
);
pub const MINEFIELD_SIGN: AbilityDef = ability_from_data(
        AbilityId::MINEFIELD_SIGN,
        &data::TECHIES_MINEFIELD_SIGN,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const PROXIMITY_MINES: AbilityDef = ability_from_data(
    AbilityId::PROXIMITY_MINES,
    &data::TECHIES_LAND_MINES,
);
pub const REACTIVE_TAZER_STOP: AbilityDef = ability_from_data(
        AbilityId::REACTIVE_TAZER_STOP,
        &data::TECHIES_REACTIVE_TAZER_STOP,
    )
    .with_hidden(false);
pub const FOCUSED_DETONATE: AbilityDef = ability_from_data(
        AbilityId::FOCUSED_DETONATE,
        &data::TECHIES_FOCUSED_DETONATE,
    )
    .with_shard(true)
    .with_hidden(false);
pub const MUTUALLY_ASSURED_DESTRUCTION: AbilityDef = AbilityDef {
    passive: false,
    hidden: false,
    aim: Aim::Point,
    ..ability_from_data(
            AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
            &data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
        )
        .with_bar(crate::BarRule::WithUpgrade(crate::HeroUpgrade::Shard))
};
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::STICKY_BOMB,
    AbilityId::REACTIVE_TAZER,
    AbilityId::BLAST_OFF,
    AbilityId::MINEFIELD_SIGN,
    AbilityId::PROXIMITY_MINES,
    AbilityId::REACTIVE_TAZER_STOP,
    AbilityId::FOCUSED_DETONATE,
    AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
];
const ABILITIES: &[AbilityDef] = &[
    STICKY_BOMB,
    REACTIVE_TAZER,
    BLAST_OFF,
    MINEFIELD_SIGN,
    PROXIMITY_MINES,
    REACTIVE_TAZER_STOP,
    FOCUSED_DETONATE,
    MUTUALLY_ASSURED_DESTRUCTION,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::STICKY_BOMB_SLOW.0, "modifier_techies_sticky_bomb_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::sticky_bomb_slow),
    dispellable_debuff(EffectId::STICKY_BOMB_SLOW_SECONDARY.0, "modifier_techies_sticky_bomb_slow_secondary", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::sticky_bomb_slow_secondary),
    EffectDef {
    on_death_remove: true,
    ..fleeting(EffectId::REACTIVE_TAZER.0, "modifier_techies_reactive_tazer", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::reactive_tazer),
    dispellable_debuff(EffectId::REACTIVE_TAZER_DISARMED.0, "modifier_techies_reactive_tazer_disarmed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::BLAST_OFF_LEAP.0, "modifier_techies_suicide_leap", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::PROXIMITY_MINE.0, "modifier_techies_land_mine", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::PROXIMITY_MINE_BURN.0, "modifier_techies_land_mine_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::proximity_mine_burn),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::TECHIES,
        key: data::NPC_DOTA_HERO_TECHIES.key,
        unit: &TECHIES,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::MUTUALLY_ASSURED_DESTRUCTION),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_TECHIES,
    ability_data: data::ABILITY_ROWS,
};
