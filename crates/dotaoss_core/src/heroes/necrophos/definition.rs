use crate::{State, StateRow};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        DEATH_PULSE,
        GHOST_SHROUD,
        HEARTSTOPPER_AURA,
        DEATH_SEEKER,
        SADIST,
        REAPERS_SCYTHE,
    ],
    effects: &[
        EffectDef {
    dispellable: true,
    states: StateRow::always(State::ETHEREAL),
    ..buff(242, "modifier_necrolyte_ghost_shroud_active", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::ghost_shroud),
        debuff(243, "modifier_necrolyte_ghost_shroud_aura_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ghost_shroud_aura),
        debuff(244, "modifier_necrolyte_heartstopper_aura_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::heartstopper_aura),
        EffectDef {
    states: StateRow::always(State::STUNNED),
    ..debuff(245, "modifier_necrolyte_reapers_scythe", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
        gathered(dotaoss_proto::EffectId::NECROPHOS_REAPERS_SCYTHE_KILL_COUNTER.0, "modifier_necrolyte_reapers_scythe_respawn_time", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::reapers_scythe_kill_counter),
        buff(247, "modifier_necrolyte_sadist_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Multiple,
    count: crate::Count::Rows,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::sadist_counter),
        buff(dotaoss_proto::EffectId::NECROPHOS_DEATH_SEEKER_HIDE.0, "modifier_death_seeker_out_of_world", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                    State::STUNNED
                        .union(State::OUT_OF_GAME)
                        .union(State::INVULNERABLE)
                        .union(State::PHASED)
                        .union(State::HIDDEN_BODY)
                        .union(State::CONCEALED)
                        .union(State::TRUESIGHT_IMMUNE),
                ),),
],
    data: &data::NPC_DOTA_HERO_NECROLYTE,
    ability_data: data::ABILITY_ROWS,
};
