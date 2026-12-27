use crate::{State, StateRow};
pub const PUCK: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_PUCK, 550);
pub const ILLUSORY_ORB: AbilityDef = ability_from_data(
        AbilityId::ILLUSORY_ORB,
        &data::PUCK_ILLUSORY_ORB,
    )
    .with_aim(dotaoss_proto::Aim::Vector)
    .with_behavior_flags(crate::Behavior::POINT)
    .with_recast(crate::Recast::SubAbility(AbilityId::ETHEREAL_JAUNT));
pub const WANING_RIFT: AbilityDef = ability_from_data(
    AbilityId::WANING_RIFT,
    &data::PUCK_WANING_RIFT,
);
pub const PHASE_SHIFT: AbilityDef = ability_from_data(
    AbilityId::PHASE_SHIFT,
    &data::PUCK_PHASE_SHIFT,
);
pub const ETHEREAL_JAUNT: AbilityDef = ability_from_data(
        AbilityId::ETHEREAL_JAUNT,
        &data::PUCK_ETHEREAL_JAUNT,
    )
    .with_hidden(false);
pub const PUCKISH: AbilityDef = ability_from_data(
        AbilityId::PUCKISH,
        &data::PUCK_PUCKISH,
    )
    .with_max_level(1)
    .with_granted_at(1);
pub const DREAM_COIL: AbilityDef = ability_from_data(
    AbilityId::DREAM_COIL,
    &data::PUCK_DREAM_COIL,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PUCK,
    key: "npc_dota_hero_puck",
    unit: &PUCK,
    abilities: &[
        AbilityId::ILLUSORY_ORB,
        AbilityId::WANING_RIFT,
        AbilityId::PHASE_SHIFT,
        AbilityId::ETHEREAL_JAUNT,
        AbilityId::DREAM_COIL,
        AbilityId::PUCKISH,
    ],
    innate: Some(AbilityId::PUCKISH),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::PHASE_SHIFT.0, "modifier_puck_phase_shift", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                State::INVULNERABLE
                    .union(State::OUT_OF_GAME)
                    .union(State::HIDDEN_BODY)
                    .union(State::CONCEALED)
                    .union(State::TRUESIGHT_IMMUNE),
            ),),
    debuff(EffectId::DREAM_COIL.0, "modifier_puck_coiled", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::LEASHED)),
    debuff(EffectId::DREAM_COIL_BREAK_STUN.0, "modifier_puck_coil_break_stun", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::STUNNED)),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ILLUSORY_ORB,
        WANING_RIFT,
        PHASE_SHIFT,
        ETHEREAL_JAUNT,
        DREAM_COIL,
        PUCKISH,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_PUCK,
    ability_data: data::ABILITY_ROWS,
};
