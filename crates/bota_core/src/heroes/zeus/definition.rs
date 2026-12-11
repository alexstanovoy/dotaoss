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

/// Scepter Nimbus storm cloud unit (`8` ranged hero hits / `4` melee hero hits / `16` creep hits;
/// 7.42 quarter-pip illusion hits = `32`).
pub const NIMBUS_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_zeus_cloud"),
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 8 * QUARTERS_A_PIP,
    hit_count: Some(HitCount::pips(true)),
    hides: false,
    day_vision: 450,
    night_vision: 450,
    bounty_gold: GoldRange::exactly(125),
    bounty_xp: 125,
    ..OBSERVER_WARD
};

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
    effect!(buff, ZEUS_HEAVENLY_JUMP),
    effect!(dispellable_debuff, ZEUS_STATIC_FIELD_SLOW).with_stat(stats::static_field_slow),
    effect!(gathered, ZEUS_LIGHTNING_HANDS).with_stat(stats::lightning_hands),
    effect!(buff, ZEUS_CLOUD),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
