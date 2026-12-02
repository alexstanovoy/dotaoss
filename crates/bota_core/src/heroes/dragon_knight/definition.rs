unit!(500);

abilities!(
    imported,
    DRAGON_TAIL.with_block(BlockTiming::Impact),
    FIREBALL.with_shard(true).with_hidden(false),
    DRAGON_BLOOD.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, DRAGON_BLOOD, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, BREATHE_FIRE_REDUCTION),
    effect!(dispellable_debuff, FIREBALL_BURN),
    effect!(buff, ELDER_DRAGON_FORM),
    effect!(dispellable_debuff, CORROSIVE_BREATH_DOT),
    effect!(dispellable_debuff, FROST_BREATH_SLOW),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
