data_refs!(
    SCATTERBLAST_DATA = SNAPFIRE_SCATTERBLAST,
    FIRESNAP_COOKIE_DATA = SNAPFIRE_FIRESNAP_COOKIE,
    LIL_SHREDDER_DATA = SNAPFIRE_LIL_SHREDDER,
    GOBBLE_UP_DATA = SNAPFIRE_GOBBLE_UP,
    SPIT_CREEP_DATA = SNAPFIRE_SPIT_CREEP,
    MORTIMER_KISSES_DATA = SNAPFIRE_MORTIMER_KISSES,
    BOOMSTICK_DATA = SNAPFIRE_BOOMSTICK,
);

unit!(400);

abilities!(SCATTERBLAST.with_range(0), FIRESNAP_COOKIE, LIL_SHREDDER,);

pub const GOBBLE_UP: AbilityDef = AbilityDef {
    at_an_enemy: false,
    targets: TargetFilter::ANY,
    ..ability_from_data(AbilityId::GOBBLE_UP, &data::SNAPFIRE_GOBBLE_UP)
        .with_scepter(true)
        .with_hidden(false)
};

abilities!(SPIT_CREEP.with_scepter(true).with_hidden(false),);

pub const MORTIMER_KISSES: AbilityDef = AbilityDef {
    duration: ticks_of_ms(5500),
    channel: crate::ChannelPolicy {
        move_speed_pct: 1,
        allows_items: false,
    },
    ..ability_from_data(AbilityId::MORTIMER_KISSES, &data::SNAPFIRE_MORTIMER_KISSES)
};

abilities!(BOOMSTICK);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SCATTERBLAST,
    AbilityId::FIRESNAP_COOKIE,
    AbilityId::LIL_SHREDDER,
    AbilityId::GOBBLE_UP,
    AbilityId::SPIT_CREEP,
    AbilityId::MORTIMER_KISSES,
    AbilityId::BOOMSTICK,
];

const ABILITIES: &[AbilityDef] = &[
    SCATTERBLAST,
    FIRESNAP_COOKIE,
    LIL_SHREDDER,
    GOBBLE_UP,
    SPIT_CREEP,
    MORTIMER_KISSES,
    BOOMSTICK,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, SNAPFIRE_SCATTERBLAST_SLOW).with_stat(stats::scatterblast_slow),
    EffectDef {
        dispellable: true,
        ..effect!(buff, SNAPFIRE_LIL_SHREDDER_BUFF).with_stat(stats::lil_shredder_buff)
    },
    effect!(dispellable_debuff, SNAPFIRE_LIL_SHREDDER_DEBUFF).with_stat(stats::lil_shredder_debuff),
    effect!(debuff, SNAPFIRE_GOBBLE_UP_UNIT).with_states(crate::StateRow::always(
        crate::State::OUT_OF_GAME
            .union(crate::State::HIDDEN_BODY)
            .union(crate::State::INVULNERABLE)
            .union(crate::State::INVISIBLE)
            .union(crate::State::PHASED)
            .union(crate::State::SILENCED)
            .union(crate::State::ROOTED)
            .union(crate::State::MUTED)
            .union(crate::State::DISARMED)
            .union(crate::State::ETHEREAL),
    )),
    effect!(buff, SNAPFIRE_GOBBLE_UP_BELLY),
    effect!(buff, SNAPFIRE_MORTIMER_KISSES)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(dispellable_debuff, SNAPFIRE_MAGMA_BURN_SLOW)
        .with_stat(stats::magma_burn_slow)
        .with_tick_schedule(crate::TickSchedule::ImmediateNoFinal),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, BOOMSTICK, None),
    ABILITIES,
    EFFECTS
);
