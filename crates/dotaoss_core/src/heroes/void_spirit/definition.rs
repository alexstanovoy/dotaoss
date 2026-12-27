use crate::{State, StateRow};
pub const VOID_SPIRIT: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_VOID_SPIRIT,
    650,
);
pub const AETHER_REMNANT: AbilityDef = AbilityDef {
    aim: dotaoss_proto::Aim::Vector,
    ..ability_from_data(AbilityId::AETHER_REMNANT, &data::VOID_SPIRIT_AETHER_REMNANT)
        .with_aim(dotaoss_proto::Aim::Vector)
};
pub const DISSIMILATE: AbilityDef = ability_from_data(
    AbilityId::DISSIMILATE,
    &data::VOID_SPIRIT_DISSIMILATE,
);
pub const RESONANT_PULSE: AbilityDef = ability_from_data(
    AbilityId::RESONANT_PULSE,
    &data::VOID_SPIRIT_RESONANT_PULSE,
);
pub const ASTRAL_STEP: AbilityDef = ability_from_data(
    AbilityId::ASTRAL_STEP,
    &data::VOID_SPIRIT_ASTRAL_STEP,
);
pub const INTRINSIC_EDGE: AbilityDef = ability_from_data(
    AbilityId::INTRINSIC_EDGE,
    &data::VOID_SPIRIT_INTRINSIC_EDGE,
);
/// Hidden innate (`INTRINSIC_EDGE`) sits at the tail so shown slot indices stay contiguous.
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::AETHER_REMNANT,
    AbilityId::DISSIMILATE,
    AbilityId::RESONANT_PULSE,
    AbilityId::ASTRAL_STEP,
    AbilityId::INTRINSIC_EDGE,
];
const ABILITIES: &[AbilityDef] = &[
    AETHER_REMNANT,
    DISSIMILATE,
    RESONANT_PULSE,
    ASTRAL_STEP,
    INTRINSIC_EDGE,
];
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::AETHER_REMNANT_PULL.0, "modifier_void_spirit_aether_remnant_pull", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::SILENCED)),
    buff(EffectId::DISSIMILATE_PHASE.0, "modifier_void_spirit_dissimilate_phase", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                State::SILENCED
                    .union(State::MUTED)
                    .union(State::ROOTED)
                    .union(State::DISARMED)
                    .union(State::INVULNERABLE)
                    .union(State::OUT_OF_GAME)
                    .union(State::HIDDEN_BODY)
                    .union(State::CONCEALED)
                    .union(State::TRUESIGHT_IMMUNE),
            ),),
    dispellable_debuff(EffectId::DISSIMILATE_ROOT.0, "modifier_void_spirit_dissimilate_root", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::ROOTED)),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::RESONANT_PULSE_BARRIER.0, "modifier_void_spirit_resonant_pulse_physical_buff", crate::EffectPolicy {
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
    dispellable_debuff(EffectId::RESONANT_PULSE_SILENCE.0, "modifier_void_spirit_resonant_pulse_silence", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::SILENCED)),
    dispellable_debuff(EffectId::ASTRAL_STEP_DEBUFF.0, "modifier_void_spirit_astral_step_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::astral_step_debuff),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HeroDef {
        id: HeroId::VOID_SPIRIT,
        key: data::NPC_DOTA_HERO_VOID_SPIRIT.key,
        unit: &VOID_SPIRIT,
        abilities: ABILITY_IDS,
        innate: Some(AbilityId::INTRINSIC_EDGE),
        talents: None,
    },
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_VOID_SPIRIT,
    ability_data: data::ABILITY_ROWS,
};
