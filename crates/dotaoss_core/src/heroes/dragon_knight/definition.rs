unit!(500);

abilities!(
    imported,
    DRAGON_TAIL.with_block(BlockTiming::Impact),
    FIREBALL.with_shard(true).with_hidden(false),
    DRAGON_BLOOD.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, DRAGON_BLOOD, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, BREATHE_FIRE_REDUCTION).with_stat(stats::breathe_fire_reduction),
    effect!(dispellable_debuff, FIREBALL_BURN),
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(buff, ELDER_DRAGON_FORM).with_stat(stats::elder_dragon_form)
    },
    effect!(dispellable_debuff, CORROSIVE_BREATH_DOT),
    effect!(dispellable_debuff, FROST_BREATH_SLOW).with_stat(stats::frost_breath_slow),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
