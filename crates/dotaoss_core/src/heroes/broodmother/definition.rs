pub const BROODMOTHER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_BROODMOTHER,
    500,
);
const fn spiderling_unit(level: usize) -> UnitDef {
    let base = crate::unit_data::BROODMOTHER_SPIDERLING_DEF;
    let base_hp = data::BROODMOTHER_SPAWN_SPIDERLINGS_V
        .tooltip_spiderling_hp
        .first()
        .int();
    let dmg_bonus = data::BROODMOTHER_SPAWN_SPIDERLINGS_V.damage_bonus.at(level).int();
    base.with_kind(UnitKind::CreepNeutral)
        .with_max_hp(base_hp)
        .with_damage(base.damage + dmg_bonus, base.damage_spread)
        .with_attack_backswing(500)
        .with_abilities(&[
            AbilityId::BROODMOTHER_POISON_STING,
            AbilityId::BROODMOTHER_SPAWN_SPIDERITE,
        ])
}
pub const SPIDERLING_UNITS: [UnitDef; 3] = [
    spiderling_unit(0),
    spiderling_unit(1),
    spiderling_unit(2),
];
/// Legacy `npc_dota_broodmother_spiderite` VPK unit row (retained for registry completeness;
/// in Dota 7.42a build 7029 `broodmother_spawn_spiderite` spawns `SPIDERLING_UNITS`, verified live).
pub const SPIDERITE_UNIT: UnitDef = crate::unit_data::BROODMOTHER_SPIDERITE_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_attack_backswing(500);
pub const INSATIABLE_HUNGER: AbilityDef = ability_from_data(
    AbilityId::INSATIABLE_HUNGER,
    &data::BROODMOTHER_INSATIABLE_HUNGER,
);
pub const WEB_UNIT: UnitDef = crate::unit_data::BROODMOTHER_WEB_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_max_hp(1)
    .with_hull(0, 0)
    .with_invulnerable(true);
const DESTROY_SPIN_WEB: AbilityDef = AbilityDef {
    behavior: crate::ability::BARE_ABILITY.behavior.and(crate::Behavior::IMMEDIATE),
    id: AbilityId::DESTROY_SPIN_WEB,
    key: "broodmother_spin_web_destroy",
    passive: false,
    max_level: 1,
    granted_at: Some(1),
    ..crate::ability::BARE_ABILITY
};
pub const SPIN_WEB: AbilityDef = ability_from_data(
    AbilityId::SPIN_WEB,
    &data::BROODMOTHER_SPIN_WEB,
);
pub const INCAPACITATING_BITE: AbilityDef = ability_from_data(
    AbilityId::INCAPACITATING_BITE,
    &data::BROODMOTHER_INCAPACITATING_BITE,
);
pub const STICKY_SNARE: AbilityDef = ability_from_data(
        AbilityId::STICKY_SNARE,
        &data::BROODMOTHER_STICKY_SNARE,
    )
    .with_aim(Aim::Vector)
    .with_scepter(true)
    .with_hidden(false);
pub const SPIDERS_MILK: AbilityDef = ability_from_data(
        AbilityId::SPIDERS_MILK,
        &data::BROODMOTHER_SPIDERS_MILK,
    )
    .with_granted_at(1);
pub const SPAWN_SPIDERLINGS: AbilityDef = ability_from_data(
        AbilityId::SPAWN_SPIDERLINGS,
        &data::BROODMOTHER_SPAWN_SPIDERLINGS,
    )
    .with_block(BlockTiming::Impact);
const POISON_STING: AbilityDef = ability_from_data(
    AbilityId::BROODMOTHER_POISON_STING,
    &data::BROODMOTHER_POISON_STING,
);
const SPAWN_SPIDERITE: AbilityDef = ability_from_data(
    AbilityId::BROODMOTHER_SPAWN_SPIDERITE,
    &data::BROODMOTHER_SPAWN_SPIDERITE,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BROODMOTHER,
    key: data::NPC_DOTA_HERO_BROODMOTHER.key,
    unit: &BROODMOTHER,
    abilities: &[
        AbilityId::INSATIABLE_HUNGER,
        AbilityId::SPIN_WEB,
        AbilityId::INCAPACITATING_BITE,
        AbilityId::STICKY_SNARE,
        AbilityId::SPAWN_SPIDERLINGS,
        AbilityId::SPIDERS_MILK,
    ],
    innate: Some(AbilityId::SPIDERS_MILK),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    EffectDef {
    kept_through_death: true,
    ..buff(EffectId::INSATIABLE_HUNGER.0, "modifier_broodmother_insatiable_hunger", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::insatiable_hunger),
    buff(EffectId::SPIN_WEB.0, "modifier_broodmother_spin_web", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spin_web).with_states(crate::StateRow::always(crate::State::PHASED)),
    dispellable_debuff(EffectId::INCAPACITATING_BITE.0, "modifier_broodmother_incapacitating_bite_orb", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::incapacitating_bite),
    dispellable_debuff(EffectId::STICKY_SNARE_ROOT.0, "modifier_broodmother_sticky_snare_root", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateNoFinal,
}).with_states(crate::StateRow::always(crate::State::ROOTED)),
    buff(EffectId::SPIDERS_MILK_HEAL.0, "modifier_broodmother_spiders_milk_heal", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::SPAWN_SPIDERLINGS.0, "modifier_broodmother_spawn_spiderlings", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::SPAWN_SPIDERLINGS_SLOW.0, "modifier_broodmother_spawn_spiderlings_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spawn_spiderlings_slow),
    dispellable_debuff(EffectId::SPIDERLING_POISON_STING.0, "modifier_broodmother_poison_sting_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spiderling_poison_sting),
    dispellable_debuff(EffectId::SPAWN_SPIDERITE_DEBUFF.0, "modifier_broodmother_spawn_spiderite_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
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
    abilities: &[
        INSATIABLE_HUNGER,
        SPIN_WEB,
        INCAPACITATING_BITE,
        STICKY_SNARE,
        SPAWN_SPIDERLINGS,
        SPIDERS_MILK,
        DESTROY_SPIN_WEB,
        POISON_STING,
        SPAWN_SPIDERITE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BROODMOTHER,
    ability_data: data::ABILITY_ROWS,
};
