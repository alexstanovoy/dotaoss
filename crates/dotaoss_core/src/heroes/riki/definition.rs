pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        SMOKE_SCREEN,
        BLINK_STRIKE,
        TRICKS_OF_THE_TRADE,
        RIKI_INNATE_BACKSTAB_DEF,
        CLOAK_AND_DAGGER,
    ],
    effects: &[
        EffectDef {
            dispellable: false,
            ..debuff(
                272,
                "modifier_riki_smoke_screen",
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
        }
        .with_stat(stats::smoke_screen),
        dispellable_debuff(
            273,
            "modifier_riki_blinkstrike_slow",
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
        .with_stat(stats::blink_strike_slow),
        EffectDef {
            dispellable: false,
            ..buff(
                274,
                "modifier_riki_tricks_of_the_trade_phase",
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
        }
        .with_states(crate::StateRow::always(
            crate::State::INVULNERABLE
                .union(crate::State::OUT_OF_GAME)
                .union(crate::State::HIDDEN_BODY)
                .union(crate::State::CONCEALED)
                .union(crate::State::TRUESIGHT_IMMUNE)
                .union(crate::State::PHASED),
        )),
        EffectDef {
            dispellable: false,
            ..buff(
                275,
                "modifier_riki_tricks_of_the_trade_ally",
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
        }
        .with_stat(stats::tricks_of_the_trade_ally),
        EffectDef {
            dispellable: false,
            kept_through_death: true,
            ..buff(
                276,
                "modifier_riki_backstab",
                crate::EffectPolicy {
                    stack: crate::StackPolicy::Replace,
                    count: crate::Count::None,
                    clock: crate::Clock::Endless,
                    illusions: crate::Inherit::No,
                    breaks: crate::BreakPolicy::GateTrigger,
                    resist: crate::Resist::Scaled,
                    immunity: crate::ImmunityPolicy::AsInflictor,
                    beat: crate::TickSchedule::AfterInterval,
                },
            )
        },
        EffectDef {
            kept_through_death: true,
            ..hidden(
                277,
                "modifier_riki_innate_backstab",
                crate::EffectPolicy {
                    stack: crate::StackPolicy::Replace,
                    count: crate::Count::None,
                    clock: crate::Clock::Endless,
                    illusions: crate::Inherit::No,
                    breaks: crate::BreakPolicy::GateTrigger,
                    resist: crate::Resist::Scaled,
                    immunity: crate::ImmunityPolicy::AsInflictor,
                    beat: crate::TickSchedule::AfterInterval,
                },
            )
        },
    ],
    data: &data::NPC_DOTA_HERO_RIKI,
    ability_data: data::ABILITY_ROWS,
};
