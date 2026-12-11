unit!(500);

abilities!(
    MIRROR_IMAGE,
    ENSNARE
        .with_block(BlockTiming::Impact)
        .with_cast_range(CastRange::Value(
            &data::NAGA_SIREN_ENSNARE_V.ability_cast_range,
        )),
    RIP_TIDE,
    REEL_IN.with_hidden(false),
);

const REEL_IN_AD: AbilityDef = AbilityDef {
    key: "naga_siren_reel_in_ad",
    ..ability_from_data(AbilityId::REEL_IN_AD, &data::NAGA_SIREN_REEL_IN)
        .with_hidden(true)
        .with_behavior_flags(crate::Behavior::ALT_CASTABLE)
};

abilities!(
    EELSKIN.with_granted_at(1),
    SONG_OF_THE_SIREN,
    SONG_OF_THE_SIREN_CANCEL,
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, EELSKIN, None);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, NAGA_EELSKIN),
    effect!(buff, MIRROR_IMAGE_INVULN),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, ENSNARE)
    },
    effect!(debuff, REEL_IN),
    effect!(dispellable_debuff, RIP_TIDE).with_stat(stats::rip_tide),
    effect!(buff, SONG_OF_THE_SIREN_AURA),
    EffectDef {
        per_source: true,
        ..effect!(debuff, SONG_OF_THE_SIREN)
    },
    EffectDef {
        per_source: true,
        ..effect!(buff, SONG_OF_THE_SIREN_HEALING)
    },
];

hero_entry!(
    HERO_DEF,
    &[
        MIRROR_IMAGE,
        ENSNARE,
        RIP_TIDE,
        REEL_IN,
        REEL_IN_AD,
        EELSKIN,
        SONG_OF_THE_SIREN,
        SONG_OF_THE_SIREN_CANCEL,
    ],
    EFFECTS,
);
