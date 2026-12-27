use crate::{State, StateRow};
pub const BLADE_FURY_DATA: &AbilityData = &data::JUGGERNAUT_BLADE_FURY;
pub const HEALING_WARD_DATA: &AbilityData = &data::JUGGERNAUT_HEALING_WARD;
pub const BLADE_DANCE_DATA: &AbilityData = &data::JUGGERNAUT_BLADE_DANCE;
pub const BLADEFORM_DATA: &AbilityData = &data::JUGGERNAUT_BLADEFORM;
pub const OMNI_SLASH_DATA: &AbilityData = &data::JUGGERNAUT_OMNI_SLASH;
pub const JUGGERNAUT: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_JUGGERNAUT,
    840,
);
pub const HEALING_WARD_UNIT: UnitDef = crate::unit_data::JUGGERNAUT_HEALING_WARD_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(true)
    .with_attack_speed(0)
    .with_hit_count(Some(HitCount::pips(false)));
pub const BLADE_FURY: AbilityDef = ability_from_data(
    AbilityId::BLADE_FURY,
    &data::JUGGERNAUT_BLADE_FURY,
);
pub const HEALING_WARD: AbilityDef = ability_from_data(
    AbilityId::HEALING_WARD,
    &data::JUGGERNAUT_HEALING_WARD,
);
pub const BLADE_DANCE: AbilityDef = ability_from_data(
    AbilityId::BLADE_DANCE,
    &data::JUGGERNAUT_BLADE_DANCE,
);
pub const BLADEFORM: AbilityDef = ability_from_data(
    AbilityId::BLADEFORM,
    &data::JUGGERNAUT_BLADEFORM,
);
pub const OMNISLASH: AbilityDef = ability_from_data(
        AbilityId::OMNISLASH,
        &data::JUGGERNAUT_OMNI_SLASH,
    )
    .with_block(BlockTiming::Cast);
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::BLADE_FURY,
    AbilityId::HEALING_WARD,
    AbilityId::BLADE_DANCE,
    AbilityId::BLADEFORM,
    AbilityId::OMNISLASH,
];
const ABILITIES: &[AbilityDef] = &[
    BLADE_FURY,
    HEALING_WARD,
    BLADE_DANCE,
    BLADEFORM,
    OMNISLASH,
];
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::BLADE_FURY.0, "modifier_juggernaut_blade_fury", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::blade_fury).with_states(StateRow::always(State::MAGIC_IMMUNE.union(State::DEBUFF_IMMUNE))),
    buff(EffectId::HEALING_WARD_HEAL.0, "modifier_juggernaut_healing_ward_heal", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Aura { linger: dotaoss_proto::Ticks::new(75) },
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::healing_ward_heal),
    buff(EffectId::BLADEFORM.0, "modifier_juggernaut_bladeform", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bladeform),
    buff(EffectId::BLADEFORM_LINGER.0, "modifier_juggernaut_bladeform_linger", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::bladeform),
    buff(EffectId::OMNISLASH.0, "modifier_juggernaut_omnislash", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::omnislash).with_states(StateRow::always(
                State::ROOTED
                    .union(State::DISARMED)
                    .union(State::MAGIC_IMMUNE)
                    .union(State::INVULNERABLE)
                    .union(State::PHASED),
            ),),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::JUGGERNAUT,
        key: data::NPC_DOTA_HERO_JUGGERNAUT.key,
        unit: &JUGGERNAUT,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::BLADEFORM),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_JUGGERNAUT,
    ability_data: data::ABILITY_ROWS,
};
