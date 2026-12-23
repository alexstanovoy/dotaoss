unit!(470);

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        BURROWSTRIKE,
        SAND_STORM,
        SCORPION_STRIKE,
        EPICENTER,
        CAUSTIC_FINALE
    ],
    CAUSTIC_FINALE,
    None,
);

abilities!(
    BURROWSTRIKE.with_cast_range(CastRange::Value(
        &data::SANDKING_BURROWSTRIKE_V.ability_cast_range,
    )),
    SAND_STORM,
    SCORPION_STRIKE,
    EPICENTER,
    CAUSTIC_FINALE,
);

pub const ABILITIES: &[AbilityDef] = &[
    BURROWSTRIKE,
    SAND_STORM,
    SCORPION_STRIKE,
    EPICENTER,
    CAUSTIC_FINALE,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, BURROWSTRIKE_STUN)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    effect!(buff, SAND_STORM)
        .with_states(crate::StateRow::NONE.after_fade(crate::State::INVISIBLE)),
    effect!(dispellable_debuff, SAND_STORM_SLOW).with_stat(stats::sand_storm_slow),
    effect!(dispellable_debuff, SCORPION_STRIKE_SLOW)
        .with_fixed_duration()
        .with_stat(stats::scorpion_strike_slow),
    effect!(dispellable_debuff, CAUSTIC_FINALE_ORB),
    effect!(buff, EPICENTER),
    effect!(dispellable_debuff, EPICENTER_SLOW).with_stat(stats::epicenter_slow),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
