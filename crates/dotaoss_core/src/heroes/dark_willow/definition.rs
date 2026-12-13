unit!(500);

abilities!(
    imported,
    BRAMBLE_MAZE.with_cast_range(CastRange::Levels(data::DARK_WILLOW_BRAMBLE_MAZE.cast_range)),
    CURSED_CROWN.with_block(BlockTiming::Cast),
);

pub const ABILITIES: &[AbilityDef] = &[
    BRAMBLE_MAZE,
    SHADOW_REALM,
    CURSED_CROWN,
    BEDLAM,
    PIXIE_DUST,
    TERRORIZE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, BRAMBLE_MAZE_ROOT)
        .with_caster_sight(0, true)
        .with_states(crate::StateRow::always(crate::State::ROOTED)),
    effect!(buff, SHADOW_REALM_BUFF)
        .with_stat(stats::shadow_realm_buff)
        .with_states(crate::StateRow::always(crate::State::UNTARGETABLE)),
    EffectDef {
        per_source: true,
        resist: crate::Resist::Fixed,
        ..effect!(dispellable_debuff, CURSED_CROWN)
    },
    effect!(buff, DARK_WILLOW_BEDLAM),
    effect!(dispellable_debuff, DARK_WILLOW_FEAR)
        .with_caster_sight(1, false)
        .with_states(crate::StateRow::always(crate::State::FEARED)),
];

pub const HERO_DEF: HeroDef = hero_def!(data, imported, PIXIE_DUST, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
