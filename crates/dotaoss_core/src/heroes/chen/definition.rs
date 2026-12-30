pub const CHEN: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_CHEN, 510);
/// Chen's starting melee lane creep Zealot (`npc_dota_chen_zealot` from `npc_units.txt`).
/// Creep-hero status is granted dynamically while anointed (lost if Chen anoints another unit).
pub const CHEN_ZEALOT_UNIT: UnitDef = crate::unit_data::CHEN_ZEALOT_DEF
    .with_kind(UnitKind::CreepMelee)
    .with_attack_backswing(
        crate::unit_data::CHEN_ZEALOT_DEF.attack_time
            - crate::unit_data::CHEN_ZEALOT_DEF.attack_point,
    );
pub const PENITENCE: AbilityDef = ability_from_data(
        AbilityId::PENITENCE,
        &data::CHEN_PENITENCE,
    )
    .with_block(BlockTiming::Impact);
/// Chen can convert a creep, dismiss a convert or recall his army to himself.
pub const HOLY_PERSUASION: AbilityDef = ability_from_data(
        AbilityId::HOLY_PERSUASION,
        &data::CHEN_HOLY_PERSUASION,
    )
    .with_targets(TargetFilter::HEROES_AND_BASIC);
pub const DIVINE_FAVOR: AbilityDef = ability_from_data(
    AbilityId::DIVINE_FAVOR,
    &data::CHEN_DIVINE_FAVOR,
);
pub const ZEALOT: AbilityDef = ability_from_data(AbilityId::ZEALOT, &data::CHEN_ZEALOT)
    .with_granted_at(1);
pub const HAND_OF_GOD: AbilityDef = ability_from_data(
    AbilityId::HAND_OF_GOD,
    &data::CHEN_HAND_OF_GOD,
);
/// The buttons carried by Chen's converts (Anoint) and Anointed Zealot (Martyrdom).
pub const ANOINT: AbilityDef = ability_from_data(AbilityId::ANOINT, &data::CHEN_ANOINT)
    .with_procs_magic_stick(false)
    .with_granted_at(1);
pub const MARTYRDOM: AbilityDef = ability_from_data(
        AbilityId::MARTYRDOM,
        &data::CHEN_MARTYRDOM,
    )
    .with_block(BlockTiming::Impact)
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::CHEN,
    key: data::NPC_DOTA_HERO_CHEN.key,
    unit: &CHEN,
    abilities: &[
        AbilityId::PENITENCE,
        AbilityId::HOLY_PERSUASION,
        AbilityId::DIVINE_FAVOR,
        AbilityId::ZEALOT,
        AbilityId::HAND_OF_GOD,
    ],
    innate: Some(AbilityId::ZEALOT),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::PENITENCE.0, "modifier_chen_penitence", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::penitence),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::PENITENCE_ATTACK_SPEED.0, "modifier_chen_penitence_attack_speed_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::penitence_attack_speed),
    buff(EffectId::DIVINE_FAVOR_AURA.0, "modifier_chen_divine_favor_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::divine_favor_aura),
    buff(EffectId::DIVINE_FAVOR.0, "modifier_chen_divine_favor_armor", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::divine_favor),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::HAND_OF_GOD.0, "modifier_chen_hand_of_god", crate::EffectPolicy {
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
    buff(EffectId::HAND_OF_GOD_SCEPTER.0, "modifier_chen_hand_of_god_debuff_immune", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::hand_of_god_scepter),
    buff(EffectId::HOLY_PERSUASION.0, "modifier_chen_holy_persuasion", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::holy_persuasion),
    buff(EffectId::HOLY_PERSUASION_TELEPORT.0, "modifier_chen_holy_persuasion_teleport", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::ANOINT.0, "modifier_chen_anoint", crate::EffectPolicy {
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
        PENITENCE,
        HOLY_PERSUASION,
        DIVINE_FAVOR,
        ZEALOT,
        HAND_OF_GOD,
        ANOINT,
        MARTYRDOM,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_CHEN,
    ability_data: data::ABILITY_ROWS,
};
