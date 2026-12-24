unit!(500);

/// How many beats of Fireball's burn whoever steps into it takes at once, before the first interval
/// has run. The script has no value for it (Dota 7.42a, build 7029).
pub const FIREBALL_ENTRY_BEATS: i32 = 2;

abilities!(
    imported,
    DRAGON_TAIL.with_block(BlockTiming::Impact),
    FIREBALL.with_shard(true).with_hidden(false),
    DRAGON_BLOOD.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, DRAGON_BLOOD, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, BREATHE_FIRE_REDUCTION).with_stat(stats::breathe_fire_reduction),
    // Dota 7.42a (build 7029): neither a basic nor a strong dispel takes it off.
    effect!(debuff, FIREBALL_BURN),
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(buff, ELDER_DRAGON_FORM).with_stat(stats::elder_dragon_form)
    },
    effect!(dispellable_debuff, CORROSIVE_BREATH_DOT),
    effect!(dispellable_debuff, FROST_BREATH_SLOW).with_stat(stats::frost_breath_slow),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
