unit!(400);

abilities!(
    imported,
    WISP_TETHER.with_targets(TargetFilter::HEROES_AND_BASIC),
    WISP_SPIRITS_IN.with_hidden(false),
    WISP_SPIRITS_OUT.with_hidden(false),
    WISP_RELOCATE
        .with_range(0)
        .with_teleport(true)
        .with_root_disables(true),
    WISP_TETHER_BREAK
        .with_hidden(false)
        .with_immediate(true)
        .with_ignores_channel(true),
    WISP_EQUILIBRIUM.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, WISP_EQUILIBRIUM, None);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, WISP_TETHER),
    effect!(buff, WISP_TETHER_HASTE),
    effect!(dispellable_debuff, WISP_TETHER_SLOW),
    effect!(buff, WISP_SPIRITS),
    effect!(dispellable_debuff, WISP_SPIRITS_SLOW),
    effect!(buff, WISP_OVERCHARGE),
    effect!(buff, WISP_RELOCATE_RETURN),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
