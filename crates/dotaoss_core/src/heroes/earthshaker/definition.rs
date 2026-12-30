use crate::{State, StateRow};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[FISSURE, ENCHANT_TOTEM, AFTERSHOCK, ECHO_SLAM, SLUGGER],
    effects: &[
        EffectDef {
    states: StateRow::always(State::STUNNED),
    strong_dispellable: true,
    ..debuff(236, "modifier_earthshaker_fissure_stun", crate::EffectPolicy {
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
        EffectDef {
    dispellable: false,
    ..buff(237, "modifier_earthshaker_fissure_shard_pathing", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
        fleeting(238, "modifier_earthshaker_enchant_totem", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::enchant_totem),
        EffectDef {
    dispellable: false,
    ..buff(239, "modifier_earthshaker_enchant_totem_leap", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
        EffectDef {
    states: StateRow::always(State::STUNNED),
    strong_dispellable: true,
    ..debuff(240, "modifier_earthshaker_aftershock", crate::EffectPolicy {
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
        EffectDef {
    dispellable: false,
    kept_through_death: true,
    ..buff(241, "modifier_earthshaker_slugger", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
],
    data: &data::NPC_DOTA_HERO_EARTHSHAKER,
    ability_data: data::ABILITY_ROWS,
};
