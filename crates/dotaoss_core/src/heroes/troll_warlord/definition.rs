unit!(300);

abilities!(
    imported,
    SWITCH_STANCE
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_SILENCE),
    WHIRLING_AXES_RANGED.with_behavior_flags(crate::Behavior::ALT_CASTABLE),
    WHIRLING_AXES_MELEE
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::ALT_CASTABLE),
    BATTLE_TRANCE.with_behavior_flags(crate::Behavior::IMMEDIATE),
);

pub const ABILITIES: &[AbilityDef] = &[
    SWITCH_STANCE,
    WHIRLING_AXES_RANGED,
    WHIRLING_AXES_MELEE,
    FERVOR,
    BERSERKERS_RAGE,
    BATTLE_TRANCE,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(buff, TROLL_MELEE_STANCE)
    },
    effect!(dispellable_debuff, BERSERKERS_RAGE_ENSNARE)
        .with_states(crate::StateRow::always(crate::State::ROOTED)),
    effect!(dispellable_debuff, BERSERKERS_RAGE_MAIM).with_stat(stats::berserkers_rage_maim),
    effect!(dispellable_debuff, WHIRLING_AXES_SLOW).with_stat(stats::whirling_axes_slow),
    effect!(dispellable_debuff, WHIRLING_AXES_BLIND).with_stat(stats::whirling_axes_blind),
    effect!(buff, FERVOR_STACKS)
        .with_break_policy(crate::BreakPolicy::SuppressEffect)
        .with_stat(stats::fervor),
    effect!(buff, BATTLE_TRANCE).with_stat(stats::battle_trance),
    EffectDef {
        per_source: true,
        dispellable: true,
        ..effect!(buff, BATTLE_TRANCE_ALLY).with_stat(stats::battle_trance_ally)
    },
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, SWITCH_STANCE, None);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
