unit!(540);

abilities!(
    imported,
    SPARK_WRAITH.with_block(crate::BlockTiming::Never),
    FLUX.with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Value(
            &data::ARC_WARDEN_FLUX_V.ability_cast_range,
        )),
    RUNIC_INFUSION.with_granted_at(1),
    TEMPEST_DOUBLE.unstealable(),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, RUNIC_INFUSION, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, FLUX_DEBUFF).with_stat(stats::flux_debuff),
    effect!(buff, MAGNETIC_FIELD_BUFF).with_stat(stats::magnetic_field_buff),
    effect!(dispellable_debuff, SPARK_WRAITH_SLOW).with_stat(stats::spark_wraith_slow),
    effect!(debuff, TEMPEST_DOUBLE_PENALTY).with_stat(stats::tempest_double_penalty),
    effect!(gathered, RUNIC_INFUSION_STACKS).with_stat(stats::runic_infusion_stacks),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
