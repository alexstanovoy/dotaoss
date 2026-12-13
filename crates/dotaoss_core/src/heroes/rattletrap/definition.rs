unit!(560);

/// Immobile Power Cog summoned in a ring around Clockwerk.
pub static POWER_COG_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_rattletrap_cog"),
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 8,
    max_mana: 0,
    day_vision: 800,
    night_vision: 400,
    collision: 40,
    bound: 40,
    bounty_gold: GoldRange::new(16, 20),
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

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
