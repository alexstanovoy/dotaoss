data_refs!(
    ZUUS_ARC_LIGHTNING,
    ZUUS_LIGHTNING_BOLT,
    ZUUS_HEAVENLY_JUMP,
    ZUUS_CLOUD,
    ZUUS_LIGHTNING_HANDS,
    ZUUS_THUNDERGODS_WRATH,
    ZUUS_STATIC_FIELD,
);

/// Zeus: ranged intelligence hero at Dota 7.42's numbers (attack backswing 0.55s).
unit!(550);

/// Scepter Nimbus storm cloud unit (`npc_dota_zeus_cloud`: 32 quarter-pips = 8 ranged hero hits /
/// 4 melee hero hits / 16 creep hits, 500/500 vision, 125 gold, 0 XP; build 7029 live probe:
/// `hull=8, pad=18, NoUnitCollision=false`, heroes detour around it so VPK hull is preserved).
pub const NIMBUS_UNIT: UnitDef = crate::unit_data::ZEUS_CLOUD_DEF
    .with_kind(UnitKind::Ward)
    .with_neutral_ward_target(true)
    .with_blocks_camp(false)
    .with_hit_count(Some(HitCount::pips(true)));

/// Ticks into the hop that Heavenly Jump shocks: 0.1 s, which no value of the ability says.
pub const HEAVENLY_JUMP_SHOCK_TICKS: u16 = 3;

abilities!(
    imported,
    ARC_LIGHTNING.with_block(BlockTiming::Cast),
    LIGHTNING_BOLT.with_cast_range(CastRange::EddaLevels(data::ZUUS_LIGHTNING_BOLT.cast_range)),
    NIMBUS
        .with_scepter(true)
        .with_hidden(false)
        .with_range(25_000),
    LIGHTNING_HANDS
        .with_shard(true)
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_procs_magic_stick(false),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        ARC_LIGHTNING,
        LIGHTNING_BOLT,
        HEAVENLY_JUMP,
        NIMBUS,
        LIGHTNING_HANDS,
        THUNDERGODS_WRATH,
    ],
    STATIC_FIELD,
    None
);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, ZEUS_HEAVENLY_JUMP).with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(dispellable_debuff, ZEUS_STATIC_FIELD_SLOW).with_stat(stats::static_field_slow),
    effect!(gathered, ZEUS_LIGHTNING_HANDS).with_stat(stats::lightning_hands),
    effect!(buff, ZEUS_CLOUD),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
