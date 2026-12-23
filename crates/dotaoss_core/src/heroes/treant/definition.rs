unit!(400);

/// How often Nature's Grasp damages whoever stands in the vines (Dota 7.42a, build 7029).
pub const NATURES_GRASP_INTERVAL: crate::Ms = crate::Ms(250);

abilities!(
    NATURES_GRASP,
    LEECH_SEED.with_attack_windup(),
    LIVING_ARMOR
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::ANY),
    EYES_IN_THE_FOREST.with_shard(true).with_hidden(false),
);
pub const NATURES_GUISE: AbilityDef = AbilityDef {
    passive: false,
    ..ability_from_data(AbilityId::NATURES_GUISE, &data::TREANT_NATURES_GUISE)
};
abilities!(OVERGROWTH);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, NATURES_GUISE, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, NATURES_GUISE).with_stat(stats::natures_guise),
    effect!(debuff, NATURES_GUISE_CD),
    effect!(dispellable_debuff, NATURES_GRASP).with_stat(stats::natures_grasp),
    effect!(dispellable_debuff, LEECH_SEED).with_states(crate::StateRow::always(
        crate::State::ROOTED.union(crate::State::DISARMED),
    )),
    EffectDef {
        dispellable: true,
        ..effect!(buff, LIVING_ARMOR).with_stat(stats::living_armor)
    },
    effect!(dispellable_debuff, OVERGROWTH).with_states(crate::StateRow::always(
        crate::State::ROOTED.union(crate::State::DISARMED),
    )),
    effect!(buff, SUPER_BLOOM).with_states(crate::StateRow::always(crate::State::PHASED)),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
