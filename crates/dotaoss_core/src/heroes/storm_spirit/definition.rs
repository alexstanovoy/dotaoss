use crate::{State, StateRow};

const BALL_LIGHTNING_GLOBAL_RANGE: i32 = 25_000;

unit!(600);

/// How much farther than its caster attacks an Overload attack bounces.
pub const OVERLOAD_BOUNCE_RANGE_BONUS: i32 = 200;

abilities!(
    imported,
    STATIC_REMNANT.with_aim(Aim::Point).with_behavior_flags(crate::Behavior::NO_TARGET),
    ELECTRIC_VORTEX.with_block(BlockTiming::Cast),
    BALL_LIGHTNING.with_range(BALL_LIGHTNING_GLOBAL_RANGE),
);

pub const ABILITIES: &[AbilityDef] = &[
    STATIC_REMNANT,
    ELECTRIC_VORTEX,
    OVERLOAD,
    BALL_LIGHTNING,
    GALVANIZED,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(gathered, GALVANIZED).with_stat(stats::galvanized),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, ELECTRIC_VORTEX_PULL)
            .with_states(StateRow::always(State::STUNNED.union(State::PHASED)))
    },
    effect!(fleeting, OVERLOAD),
    effect!(dispellable_debuff, OVERLOAD_DEBUFF).with_stat(stats::overload_debuff),
    effect!(fleeting, ELECTRIC_RAVE),
    effect!(buff, BALL_LIGHTNING).with_states(StateRow::always(State::INVULNERABLE)),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, GALVANIZED, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
