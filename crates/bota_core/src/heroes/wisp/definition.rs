unit!(400);

abilities!(
    imported,
    WISP_TETHER.with_targets(TargetFilter::HEROES_AND_BASIC),
    WISP_SPIRITS_IN
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileCompanionReady),
    WISP_SPIRITS_OUT
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileCompanionReady),
    WISP_RELOCATE
        .with_range(0)
        .with_teleport(true)
        .with_behavior_flags(crate::Behavior::ROOT_DISABLES),
    WISP_TETHER_BREAK
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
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
