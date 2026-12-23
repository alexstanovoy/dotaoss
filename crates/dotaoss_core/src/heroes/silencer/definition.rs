unit!(500);

abilities!(
    imported,
    GLAIVES_OF_WISDOM.with_attack_windup(),
    LAST_WORD.with_block(BlockTiming::Cast),
    BRAIN_DRAIN.with_hidden(false),
);

pub const ABILITIES: &[AbilityDef] = &[
    ARCANE_CURSE,
    GLAIVES_OF_WISDOM,
    LAST_WORD,
    BRAIN_DRAIN,
    GLOBAL_SILENCE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, ARCANE_CURSE).with_immunity(crate::ImmunityPolicy::HeldOff).with_stat(stats::arcane_curse),
    effect!(buff, GLAIVES_INT_BUFF),
    effect!(debuff, GLAIVES_INT_DEBUFF),
    effect!(dispellable_debuff, LAST_WORD).with_fixed_duration(),
    effect!(dispellable_debuff, LAST_WORD_SILENCE),
    effect!(gathered, BRAIN_DRAIN_GAIN),
    EffectDef {
        kept_through_death: true,
        ..effect!(debuff, BRAIN_DRAIN_LOSS)
    },
    effect!(dispellable_debuff, GLOBAL_SILENCE),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, BRAIN_DRAIN, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
