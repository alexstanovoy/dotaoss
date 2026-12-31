pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[MEAT_HOOK, ROT, FLESH_HEAP, DISMEMBER, MEAT_SHIELD],
    effects: &[
        gathered(
            10,
            "modifier_pudge_innate_graft_flesh",
            crate::EffectPolicy {
                stack: crate::StackPolicy::Replace,
                count: crate::Count::Stacks { most: u16::MAX },
                clock: crate::Clock::Endless,
                illusions: crate::Inherit::Yes,
                breaks: crate::BreakPolicy::GateTrigger,
                resist: crate::Resist::Scaled,
                immunity: crate::ImmunityPolicy::AsInflictor,
                beat: crate::TickSchedule::AfterInterval,
            },
        ),
        debuff(
            16,
            "modifier_pudge_rot",
            crate::EffectPolicy {
                stack: crate::StackPolicy::Replace,
                count: crate::Count::None,
                clock: crate::Clock::Unverified,
                illusions: crate::Inherit::No,
                breaks: crate::BreakPolicy::GateTrigger,
                resist: crate::Resist::Fixed,
                immunity: crate::ImmunityPolicy::AsInflictor,
                beat: crate::TickSchedule::AfterInterval,
            },
        )
        .with_stat(stats::rot),
        buff(
            57,
            "modifier_pudge_flesh_heap_block",
            crate::EffectPolicy {
                stack: crate::StackPolicy::Replace,
                count: crate::Count::None,
                clock: crate::Clock::Timed,
                illusions: crate::Inherit::No,
                breaks: crate::BreakPolicy::GateTrigger,
                resist: crate::Resist::Scaled,
                immunity: crate::ImmunityPolicy::AsInflictor,
                beat: crate::TickSchedule::AfterInterval,
            },
        ),
        EffectDef {
            strong_dispellable: true,
            ..debuff(
                58,
                "modifier_pudge_dismember",
                crate::EffectPolicy {
                    stack: crate::StackPolicy::Replace,
                    count: crate::Count::None,
                    clock: crate::Clock::Timed,
                    illusions: crate::Inherit::No,
                    breaks: crate::BreakPolicy::GateTrigger,
                    resist: crate::Resist::Scaled,
                    immunity: crate::ImmunityPolicy::Pierces,
                    beat: crate::TickSchedule::AfterInterval,
                },
            )
        }
        .with_states(crate::StateRow::always(crate::State::STUNNED)),
        hidden(
            100,
            "modifier_pudge_meat_hook_followthrough",
            crate::EffectPolicy {
                stack: crate::StackPolicy::Replace,
                count: crate::Count::None,
                clock: crate::Clock::Timed,
                illusions: crate::Inherit::No,
                breaks: crate::BreakPolicy::GateTrigger,
                resist: crate::Resist::Scaled,
                immunity: crate::ImmunityPolicy::AsInflictor,
                beat: crate::TickSchedule::AfterInterval,
            },
        )
        .with_states(crate::StateRow::always(
            crate::State::ROOTED
                .union(crate::State::MUTED)
                .union(crate::State::DISARMED),
        )),
        buff(
            137,
            "modifier_pudge_swallow_hide",
            crate::EffectPolicy {
                stack: crate::StackPolicy::Replace,
                count: crate::Count::None,
                clock: crate::Clock::Unverified,
                illusions: crate::Inherit::No,
                breaks: crate::BreakPolicy::GateTrigger,
                resist: crate::Resist::Scaled,
                immunity: crate::ImmunityPolicy::AsInflictor,
                beat: crate::TickSchedule::AfterInterval,
            },
        ),
        debuff(
            dotaoss_proto::EffectId::MEAT_HOOK_CAUGHT.0,
            "modifier_pudge_meat_hook",
            crate::EffectPolicy {
                stack: crate::StackPolicy::Replace,
                count: crate::Count::None,
                clock: crate::Clock::Hidden,
                illusions: crate::Inherit::No,
                breaks: crate::BreakPolicy::GateTrigger,
                resist: crate::Resist::Fixed,
                immunity: crate::ImmunityPolicy::Pierces,
                beat: crate::TickSchedule::AfterInterval,
            },
        )
        .with_states(crate::StateRow::always(crate::State::STUNNED)),
    ],
    data: &data::NPC_DOTA_HERO_PUDGE,
    ability_data: data::ABILITY_ROWS,
};
