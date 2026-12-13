unit!(540);

abilities!(
    imported,
    LUCENT_BEAM.with_block(BlockTiming::Cast),
    ECLIPSE.with_cast_range(CastRange::Value(&data::LUNA_ECLIPSE_V.ability_cast_range)),
);

pub const ABILITIES: &[AbilityDef] = &[
    LUCENT_BEAM,
    LUNAR_ORBIT,
    MOON_GLAIVE,
    LUNAR_BLESSING,
    ECLIPSE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(buff, LUNAR_ORBIT).with_stat(stats::lunar_orbit),
    effect!(buff, LUNAR_BLESSING).with_stat(stats::lunar_blessing),
    effect!(buff, ECLIPSE),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, LUNAR_BLESSING, None,);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
