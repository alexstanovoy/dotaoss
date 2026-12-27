pub const INNER_FIRE_DATA: &AbilityData = &data::HUSKAR_INNER_FIRE;
pub const BURNING_SPEAR_DATA: &AbilityData = &data::HUSKAR_BURNING_SPEAR;
pub const BERSERKERS_BLOOD_DATA: &AbilityData = &data::HUSKAR_BERSERKERS_BLOOD;
pub const BLOOD_MAGIC_DATA: &AbilityData = &data::HUSKAR_BLOOD_MAGIC;
pub const LIFE_BREAK_DATA: &AbilityData = &data::HUSKAR_LIFE_BREAK;
pub const HUSKAR: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_HUSKAR, 500);
pub const INNER_FIRE: AbilityDef = ability_from_data(
    AbilityId::INNER_FIRE,
    &data::HUSKAR_INNER_FIRE,
);
pub const BURNING_SPEAR: AbilityDef = ability_from_data(
        AbilityId::BURNING_SPEAR,
        &data::HUSKAR_BURNING_SPEAR,
    )
    .with_attack_windup();
pub const BERSERKERS_BLOOD: AbilityDef = AbilityDef {
    passive: false,
    aim: Aim::Own,
    ..ability_from_data(AbilityId::BERSERKERS_BLOOD, &data::HUSKAR_BERSERKERS_BLOOD)
};
pub const LIFE_BREAK: AbilityDef = ability_from_data(
        AbilityId::LIFE_BREAK,
        &data::HUSKAR_LIFE_BREAK,
    )
    .with_block(crate::BlockTiming::Impact);
pub const BLOOD_MAGIC: AbilityDef = ability_from_data(
    AbilityId::BLOOD_MAGIC,
    &data::HUSKAR_BLOOD_MAGIC,
);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::INNER_FIRE,
    AbilityId::BURNING_SPEAR,
    AbilityId::BERSERKERS_BLOOD,
    AbilityId::LIFE_BREAK,
    AbilityId::BLOOD_MAGIC,
];
const ABILITIES: &[AbilityDef] = &[
    INNER_FIRE,
    BURNING_SPEAR,
    BERSERKERS_BLOOD,
    LIFE_BREAK,
    BLOOD_MAGIC,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::HUSKAR_INNER_FIRE_DISARM.0, "modifier_huskar_inner_fire_disarm", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::SILENCED)),
    debuff(EffectId::HUSKAR_BURNING_SPEAR.0, "modifier_huskar_burning_spear_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::HUSKAR_BERSERKERS_BLOOD_SHARD.0, "modifier_huskar_berserkers_blood_shard", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::HUSKAR_LIFE_BREAK_CHARGE.0, "modifier_huskar_life_break_charge", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::life_break_charge).with_states(crate::StateRow::always(
                crate::State::DEBUFF_IMMUNE
                    .union(crate::State::MAGIC_IMMUNE)
                    .union(crate::State::DISARMED)
                    .union(crate::State::PHASED),
            ),),
    dispellable_debuff(EffectId::HUSKAR_LIFE_BREAK_SLOW.0, "modifier_huskar_life_break_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::life_break_slow),
    debuff(EffectId::HUSKAR_LIFE_BREAK_TAUNT.0, "modifier_huskar_life_break_taunt", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::TAUNTED)),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::HUSKAR,
        key: data::NPC_DOTA_HERO_HUSKAR.key,
        unit: &HUSKAR,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::BLOOD_MAGIC),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_HUSKAR,
    ability_data: data::ABILITY_ROWS,
};
