unit!(560);

pub const BACKTRACK_TALENT: &str = "special_bonus_unique_faceless_void_4";
pub const BACKTRACK_ABILITY: AbilityId = AbilityId::TIME_WALK;

abilities!(
    imported,
    TIME_WALK_REVERSE.with_hidden(false).with_scepter(true),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, DISTORTION_FIELD, None,);

const ABILITIES: &[AbilityDef] = &[
    TIME_WALK,
    TIME_DILATION,
    TIME_LOCK,
    TIME_WALK_REVERSE,
    DISTORTION_FIELD,
    CHRONOSPHERE,
];

const EFFECTS: &[EffectDef] = &[
    effect!(buff, TIME_WALK).with_states(crate::StateRow::always(
        crate::State::INVULNERABLE
            .union(crate::State::MAGIC_IMMUNE)
            .union(crate::State::PHASED),
    )),
    effect!(buff, TIME_WALK_REVERSE_READY),
    effect!(dispellable_debuff, TIME_DILATION_SLOW)
        .with_stat(stats::time_dilation_slow)
        .with_stack_policy(crate::StackPolicy::Multiple),
    effect!(fleeting, TIME_DILATION_SELFBUFF).with_stat(stats::time_dilation_selfbuff),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, TIME_LOCK_FREEZE)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    effect!(debuff, CHRONOSPHERE_FREEZE)
        .with_states(crate::StateRow::always(crate::State::STUNNED)),
    effect!(buff, CHRONOSPHERE_SELFBUFF)
        .with_stat(stats::chronosphere_selfbuff)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
