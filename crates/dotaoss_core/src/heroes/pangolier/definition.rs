pub const PANGOLIER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_PANGOLIER, 670);
/// Its reach is the dash range the world reads with the caster's talents, not a script table.
pub const SWASHBUCKLE: AbilityDef = AbilityDef {
    aim: dotaoss_proto::Aim::Vector,
    cast_range: crate::CastRange::Base,
    ..ability_from_data(AbilityId::SWASHBUCKLE, &data::PANGOLIER_SWASHBUCKLE)
};
pub const SHIELD_CRASH: AbilityDef = ability_from_data(
    AbilityId::SHIELD_CRASH,
    &data::PANGOLIER_SHIELD_CRASH,
);
pub const LUCKY_SHOT: AbilityDef = ability_from_data(
    AbilityId::LUCKY_SHOT,
    &data::PANGOLIER_LUCKY_SHOT,
);
pub const ROLLUP: AbilityDef = ability_from_data(
        AbilityId::ROLLUP,
        &data::PANGOLIER_ROLLUP,
    )
    .with_shard(true)
    .with_hidden(false);
pub const GYROSHELL: AbilityDef = ability_from_data(
    AbilityId::GYROSHELL,
    &data::PANGOLIER_GYROSHELL,
);
pub const GYROSHELL_STOP: AbilityDef = ability_from_data(
        AbilityId::GYROSHELL_STOP,
        &data::PANGOLIER_GYROSHELL_STOP,
    )
    .with_hidden(false)
    .with_ultimate(true)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const ROLLUP_STOP: AbilityDef = ability_from_data(
        AbilityId::ROLLUP_STOP,
        &data::PANGOLIER_ROLLUP_STOP,
    )
    .with_shard(true)
    .with_hidden(false)
    .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::ROLLUP))
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const FORTUNE_FAVORS_THE_BOLD: AbilityDef = ability_from_data(
    AbilityId::FORTUNE_FAVORS_THE_BOLD,
    &data::PANGOLIER_FORTUNE_FAVORS_THE_BOLD,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PANGOLIER,
    key: "npc_dota_hero_pangolier",
    unit: &PANGOLIER,
    abilities: &[
        AbilityId::SWASHBUCKLE,
        AbilityId::SHIELD_CRASH,
        AbilityId::LUCKY_SHOT,
        AbilityId::ROLLUP,
        AbilityId::GYROSHELL,
        AbilityId::FORTUNE_FAVORS_THE_BOLD,
    ],
    innate: Some(AbilityId::FORTUNE_FAVORS_THE_BOLD),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::SWASHBUCKLE_SLOW.0, "modifier_pangolier_swashbuckle_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::swashbuckle_slow),
    buff(EffectId::SHIELD_CRASH_JUMP.0, "modifier_pangolier_shield_crash_jump", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::FLYING_MOVEMENT
                    .union(crate::State::PHASED)
                    .union(crate::State::STUNNED),
            ),),
    EffectDef {
    dispellable: true,
    strong_dispellable: true,
    ..buff(EffectId::SHIELD_CRASH_BUFF.0, "modifier_pangolier_shield_crash_buff", crate::EffectPolicy {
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
    dispellable_debuff(EffectId::LUCKY_SHOT.0, "modifier_pangolier_luckyshot_disarm", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::lucky_shot),
    buff(EffectId::GYROSHELL.0, "modifier_pangolier_gyroshell", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::gyroshell).with_states(crate::StateRow::always(
                crate::State::DEBUFF_IMMUNE
                    .union(crate::State::MAGIC_IMMUNE)
                    .union(crate::State::PHASED)
                    .union(crate::State::DISARMED),
            ),),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::GYROSHELL_STUNNED.0, "modifier_pangolier_gyroshell_stunned", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(crate::State::STUNNED)),
    buff(EffectId::ROLLUP.0, "modifier_pangolier_rollup", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::rollup).with_states(crate::StateRow::always(
                crate::State::DEBUFF_IMMUNE
                    .union(crate::State::MAGIC_IMMUNE)
                    .union(crate::State::DISARMED)
                    .union(crate::State::PHASED),
            ),),
    debuff(EffectId::FORTUNE_FAVORS_THE_BOLD.0, "modifier_pangolier_fortune_favors_the_bold_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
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
        SWASHBUCKLE,
        SHIELD_CRASH,
        LUCKY_SHOT,
        ROLLUP,
        GYROSHELL,
        GYROSHELL_STOP,
        ROLLUP_STOP,
        FORTUNE_FAVORS_THE_BOLD,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_PANGOLIER,
    ability_data: data::ABILITY_ROWS,
};
