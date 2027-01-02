pub const UNDYING: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_UNDYING, 300);
const fn tombstone(base: UnitDef) -> UnitDef {
    base.with_facing_class(Some(crate::UnitFacingClass::Tombstone))
        .with_kind(UnitKind::Ward)
        .with_ancient(false)
        .with_hit_count(Some(HitCount::pips(false)))
}
/// Undying's Tombstone summons (`npc_dota_unit_tombstone1` through `4`).
pub static TOMBSTONE_UNITS: [UnitDef; 4] = [
    tombstone(crate::unit_data::UNDYING_TOMBSTONE_1_DEF),
    tombstone(crate::unit_data::UNDYING_TOMBSTONE_2_DEF),
    tombstone(crate::unit_data::UNDYING_TOMBSTONE_3_DEF),
    tombstone(crate::unit_data::UNDYING_TOMBSTONE_4_DEF),
];
/// Undying's Tombstone Zombie (`npc_dota_unit_undying_zombie`).
pub static TOMBSTONE_ZOMBIE_UNIT: UnitDef = crate::unit_data::UNDYING_TOMBSTONE_ZOMBIE_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_attack_backswing(300)
    .with_spell_immune(true)
    .with_hit_count(Some(HitCount::pips(false)))
    .with_takes_orders(false);
pub const DECAY: AbilityDef = ability_from_data(AbilityId::DECAY, &data::UNDYING_DECAY);
pub const SOUL_RIP: AbilityDef = ability_from_data(
        AbilityId::SOUL_RIP,
        &data::UNDYING_SOUL_RIP,
    )
    .with_at_an_enemy(false)
    .with_targets(TargetFilter::ANY);
pub const TOMBSTONE: AbilityDef = ability_from_data(
    AbilityId::TOMBSTONE,
    &data::UNDYING_TOMBSTONE,
);
pub const UNDYING_BITE: AbilityDef = ability_from_data(
        AbilityId::UNDYING_BITE,
        &data::UNDYING_BITE,
    )
    .with_shard(true)
    .with_hidden(false);
pub const CEASELESS_DIRGE: AbilityDef = ability_from_data(
    AbilityId::CEASELESS_DIRGE,
    &data::UNDYING_CEASELESS_DIRGE,
);
pub const FLESH_GOLEM: AbilityDef = ability_from_data(
    AbilityId::FLESH_GOLEM,
    &data::UNDYING_FLESH_GOLEM,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::UNDYING,
    key: "npc_dota_hero_undying",
    unit: &UNDYING,
    abilities: &[
        AbilityId::DECAY,
        AbilityId::SOUL_RIP,
        AbilityId::TOMBSTONE,
        AbilityId::UNDYING_BITE,
        AbilityId::CEASELESS_DIRGE,
        AbilityId::FLESH_GOLEM,
    ],
    innate: Some(AbilityId::CEASELESS_DIRGE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    debuff(EffectId::DECAY_DEBUFF.0, "modifier_undying_decay_debuff_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::decay_debuff),
    buff(EffectId::DECAY_BUFF.0, "modifier_undying_decay_buff_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::decay_buff),
    dispellable_debuff(EffectId::TOMBSTONE_ZOMBIE_DEATHLUST.0, "modifier_undying_tombstone_zombie_deathstrike_slow_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::tombstone_zombie_deathlust),
    buff(EffectId::TOMBSTONE_ZOMBIE_HASTE.0, "modifier_undying_tombstone_zombie_deathlust", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::tombstone_zombie_haste),
    strong_debuff(EffectId::UNDYING_BITE.0, "modifier_undying_bite", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::undying_bite).with_states(crate::StateRow::always(crate::State::SILENCED)),
    buff(EffectId::FLESH_GOLEM.0, "modifier_undying_flesh_golem", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::flesh_golem),
    dispellable_debuff(EffectId::FLESH_GOLEM_PLAGUE.0, "modifier_undying_flesh_golem_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::flesh_golem_plague),
    buff(EffectId::CEASELESS_DIRGE_BUFF.0, "modifier_undying_ceaseless_dirge_buff", crate::EffectPolicy {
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
    def: HERO_DEF,
    abilities: &[DECAY, SOUL_RIP, TOMBSTONE, UNDYING_BITE, CEASELESS_DIRGE, FLESH_GOLEM],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_UNDYING,
    ability_data: data::ABILITY_ROWS,
};
