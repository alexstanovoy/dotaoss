unit!(560);

/// Immobile Power Cog (`npc_dota_rattletrap_cog`) summoned in a ring around Clockwerk.
pub static POWER_COG_UNIT: UnitDef = crate::unit_data::RATTLETRAP_COG_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_max_hp(
        data::RATTLETRAP_POWER_COGS_V
            .attacks_to_destroy
            .first()
            .int()
            * crate::QUARTERS_A_PIP,
    )
    .with_hit_count(Some(HitCount::pips(false)));

abilities!(
    imported,
    OVERCLOCKING.with_scepter(true).with_hidden(false),
    JETPACK.with_shard(true).with_hidden(false),
    HOOKSHOT.with_cast_range(CastRange::Levels(data::RATTLETRAP_HOOKSHOT.cast_range)),
    JETPACK_TOGGLE
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::JETPACK)),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, ARMOR_POWER, None);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, BATTERY_ASSAULT),
    effect!(buff, POWER_COG),
    EffectDef {
        strong_dispellable: true,
        states: crate::StateRow::always(crate::State::STUNNED),
        ..effect!(debuff, POWER_COG_PUSH)
    },
    effect!(dispellable_debuff, ROCKET_FLARE_SLOW).with_stat(stats::rocket_flare_slow),
    effect!(buff, OVERCLOCKING),
    effect!(debuff, OVERCLOCKING_DEBUFF).with_stat(stats::overclocking_debuff),
    effect!(fleeting, JETPACK).with_stat(stats::jetpack),
    effect!(buff, HOOKSHOT).with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(gathered, ARMOR_POWER_CHAINMAIL).with_stat(stats::armor_power_chainmail),
];

hero_entry!(HERO_DEF, declared, EFFECTS);

/// Armor Power damage amplification in hundred-thousandths of a percent per armor point.
pub const ARMOR_POWER_PER_ARMOR: i64 = 55_845;
