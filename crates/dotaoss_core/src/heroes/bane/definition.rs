unit!(700);

abilities!(
    ENFEEBLE
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::BANE_ENFEEBLE.cast_range)),
    BRAIN_SAP
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Value(&data::BANE_BRAIN_SAP_V.ability_cast_range)),
    NIGHTMARE.with_aim(dotaoss_proto::Aim::Vector)
        .with_block(BlockTiming::Cast)
        .with_at_an_enemy(false)
        .with_cast_range(CastRange::Levels(data::BANE_NIGHTMARE.cast_range)),
);

pub const NIGHTMARE_END: AbilityDef = AbilityDef {
    behavior: (ability_from_data(AbilityId::NIGHTMARE_END, &data::BANE_NIGHTMARE_END)
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_cast_while_stunned(true)).behavior.without(crate::Behavior::TOGGLE),
    ..ability_from_data(AbilityId::NIGHTMARE_END, &data::BANE_NIGHTMARE_END)
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileCompanionReady)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_cast_while_stunned(true)
};

pub const FIENDS_GRIP: AbilityDef = AbilityDef {
    resisted_channel: true,
    ..ability_from_data(AbilityId::FIENDS_GRIP, &data::BANE_FIENDS_GRIP)
        .with_block(BlockTiming::Cast)
};

abilities!(ICHOR_OF_NYCTASHA);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        ENFEEBLE,
        BRAIN_SAP,
        NIGHTMARE,
        NIGHTMARE_END,
        FIENDS_GRIP,
        ICHOR_OF_NYCTASHA
    ],
    ICHOR_OF_NYCTASHA,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, BANE_ENFEEBLE)
        .with_stat(stats::enfeeble)
        .with_tick_schedule(crate::TickSchedule::ImmediateAndFinal),
    effect!(dispellable_debuff, BANE_NIGHTMARE_INVULN)
        .with_states(crate::StateRow::always(crate::State::INVULNERABLE)),
    effect!(dispellable_debuff, BANE_NIGHTMARE).with_states(crate::StateRow::always(
        crate::State::STUNNED
            .union(crate::State::ROOTED)
            .union(crate::State::DISARMED)
            .union(crate::State::PHASED),
    )),
    EffectDef {
        strong_dispellable: true,
        per_source: true,
        ..effect!(debuff, BANE_FIENDS_GRIP)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    EffectDef {
        harmful: true,
        per_source: true,
        ..effect!(gathered, BANE_ICHOR_DEBUFF)
    },
];

hero_entry!(HERO_DEF, declared, EFFECTS);
