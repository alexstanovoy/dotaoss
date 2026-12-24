unit!(600);

abilities!(
    imported,
    COLD_FEET
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(
            data::ANCIENT_APPARITION_COLD_FEET.cast_range,
        )),
    CHILLING_TOUCH.with_attack_windup(),
    ICE_BLAST_RELEASE
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileCompanionReady)
        .with_procs_magic_stick(false),
);

pub const ABILITIES: &[AbilityDef] = &[
    COLD_FEET,
    ICE_VORTEX,
    CHILLING_TOUCH,
    ICE_BLAST,
    ICE_BLAST_RELEASE,
    BONE_CHILL,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef { stack: crate::StackPolicy::Multiple, ..effect!(dispellable_debuff, BONE_CHILL_DEBUFF).with_stat(stats::bone_chill) },
    effect!(dispellable_debuff, COLD_FEET).with_fixed_duration().with_stat(stats::cold_feet),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, COLD_FEET_FREEZE)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    effect!(debuff, ICE_VORTEX).with_stat(stats::ice_vortex),
    effect!(dispellable_debuff, CHILLING_TOUCH_SLOW).with_stat(stats::chilling_touch_slow),
    effect!(debuff, ICE_BLAST).with_immunity(crate::ImmunityPolicy::Pierces),
];

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        COLD_FEET,
        ICE_VORTEX,
        CHILLING_TOUCH,
        ICE_BLAST,
        ICE_BLAST_RELEASE,
        BONE_CHILL
    ],
    BONE_CHILL,
    None,
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
