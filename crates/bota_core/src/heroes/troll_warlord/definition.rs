unit!(300);

abilities!(
    imported,
    SWITCH_STANCE
        .with_immediate(true)
        .with_cast_while_silenced(true),
    WHIRLING_AXES_RANGED.with_alt_cast(true),
    WHIRLING_AXES_MELEE
        .with_hidden(false)
        .with_immediate(true)
        .with_alt_cast(true),
    BATTLE_TRANCE.with_immediate(true),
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
    effect!(buff, TROLL_MELEE_STANCE),
    effect!(dispellable_debuff, BERSERKERS_RAGE_ENSNARE),
    effect!(dispellable_debuff, BERSERKERS_RAGE_MAIM),
    effect!(dispellable_debuff, WHIRLING_AXES_SLOW),
    effect!(dispellable_debuff, WHIRLING_AXES_BLIND),
    effect!(buff, FERVOR_STACKS),
    effect!(buff, BATTLE_TRANCE),
    EffectDef {
        per_source: true,
        ..effect!(buff, BATTLE_TRANCE_ALLY)
    },
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, SWITCH_STANCE, None);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
