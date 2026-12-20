unit!(633);

/// Phoenix's Supernova Sun egg (`npc_dota_phoenix_sun`), destroyed only by hero attacks.
pub const PHOENIX_SUN_UNIT: UnitDef = crate::unit_data::PHOENIX_SUN_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(data::PHOENIX_SUPERNOVA_V.max_hero_attacks.first().int() * crate::QUARTERS_A_PIP)
    .with_hit_count(Some(HitCount::pips(false)));

abilities!(
    ICARUS_DIVE,
    FIRE_SPIRITS,
    SUN_RAY,
    SUN_RAY_TOGGLE_MOVE
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    SUPERNOVA.with_targets(TargetFilter::of(&[UnitKind::Hero], true)),
    LAUNCH_FIRE_SPIRIT.with_hidden(false),
    ICARUS_DIVE_STOP
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    SUN_RAY_STOP
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    DYING_LIGHT,
);

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        ICARUS_DIVE,
        FIRE_SPIRITS,
        SUN_RAY,
        SUN_RAY_TOGGLE_MOVE,
        SUPERNOVA,
        DYING_LIGHT
    ],
    DYING_LIGHT,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, ICARUS_DIVE).with_states(crate::StateRow::always(
        crate::State::FLYING_MOVEMENT.union(crate::State::PHASED),
    )),
    effect!(dispellable_debuff, ICARUS_DIVE_BURN).with_stat(stats::icarus_dive_burn),
    effect!(buff, FIRE_SPIRIT_COUNT),
    effect!(dispellable_debuff, FIRE_SPIRIT_BURN).with_stat(stats::fire_spirit_burn),
    effect!(buff, SUN_RAY).with_states(crate::StateRow::always(
        crate::State::DISARMED
            .union(crate::State::FLYING_MOVEMENT)
            .union(crate::State::PHASED),
    )),
    effect!(debuff, DYING_LIGHT_DEBUFF),
    effect!(buff, SUPERNOVA_HIDING).with_states(crate::StateRow::always(
        crate::State::PHASED
            .union(crate::State::MUTED)
            .union(crate::State::ROOTED)
            .union(crate::State::DISARMED),
    )),
    effect!(buff, PHOENIX_SUN),
    effect!(debuff, PHOENIX_SUN_DEBUFF),
];

hero_entry!(
    HERO_DEF,
    &[
        ICARUS_DIVE,
        FIRE_SPIRITS,
        SUN_RAY,
        SUN_RAY_TOGGLE_MOVE,
        SUPERNOVA,
        ICARUS_DIVE_STOP,
        LAUNCH_FIRE_SPIRIT,
        SUN_RAY_STOP,
        DYING_LIGHT,
    ],
    EFFECTS,
);
