data_refs!(
    LICH_FROST_NOVA,
    LICH_FROST_SHIELD,
    LICH_SINISTER_GAZE,
    LICH_ICE_SPIRE,
    LICH_DEATH_CHARGE,
    LICH_CHAIN_FROST,
);

/// Lich: ranged intelligence hero at Dota 7.42's numbers (attack backswing 0.54s).
unit!(540);

/// Shard Ice Spire unit (`4` hero hits / `16` creep hits to destroy).
pub const ICE_SPIRE_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_lich_ice_spire"),
    kind: UnitKind::Ward,
    max_hp: 4 * QUARTERS_A_PIP,
    hit_count: Some(HitCount::pips(false)),
    hides: false,
    day_vision: crate::unit_data::LICH_ICE_SPIRE_UNIT.first("VisionDaytimeRange").int(),
    night_vision: crate::unit_data::LICH_ICE_SPIRE_UNIT.first("VisionNighttimeRange").int(),
    bounty_gold: GoldRange::new(
        crate::unit_data::LICH_ICE_SPIRE_UNIT.first("BountyGoldMin").int(),
        crate::unit_data::LICH_ICE_SPIRE_UNIT.first("BountyGoldMax").int(),
    ),
    bounty_xp: crate::unit_data::LICH_ICE_SPIRE_UNIT.first("BountyXP").int(),
    ..OBSERVER_WARD
};

abilities!(
    imported,
    FROST_BLAST.with_block(BlockTiming::Cast),
    FROST_SHIELD.with_targets(TargetFilter::of(
        &[
            UnitKind::Hero,
            UnitKind::CreepMelee,
            UnitKind::CreepRanged,
            UnitKind::CreepSiege,
            UnitKind::CreepFlagbearer,
            UnitKind::CreepNeutral,
            UnitKind::Tower,
            UnitKind::Barracks,
            UnitKind::Filler,
            UnitKind::Ancient,
        ],
        true,
    ),),
    SINISTER_GAZE.with_block(BlockTiming::Cast),
    ICE_SPIRE.with_shard(true).with_hidden(false),
    CHAIN_FROST.with_block(BlockTiming::Impact),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, DEATH_CHARGE, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, LICH_FROSTNOVA_SLOW).with_stat(stats::frost_nova_slow),
    EffectDef {
        dispellable: true,
        ..effect!(buff, LICH_FROST_SHIELD)
    }
    .with_stat(stats::frost_shield),
    effect!(dispellable_debuff, LICH_FROST_SHIELD_SLOW).with_stat(stats::frost_shield_slow),
    effect!(dispellable_debuff, LICH_SINISTER_GAZE).with_states(crate::StateRow::always(
        crate::State::SILENCED
            .union(crate::State::MUTED)
            .union(crate::State::DISARMED)
            .union(crate::State::PHASED),
    )),
    effect!(dispellable_debuff, LICH_CHAINFROST_SLOW).with_stat(stats::chain_frost_slow),
    effect!(buff, LICH_ICE_SPIRE),
    effect!(dispellable_debuff, LICH_ICE_SPIRE_DEBUFF).with_stat(stats::ice_spire_debuff),
];

hero_entry!(HERO_DEF, declared, EFFECTS);

#[cfg(test)]
#[test]
fn ice_spire_rewards_and_vision_follow_its_unit_row() {
    let row = crate::unit_data::LICH_ICE_SPIRE_UNIT;
    for (field, actual) in [
        ("VisionDaytimeRange", ICE_SPIRE_UNIT.day_vision),
        ("VisionNighttimeRange", ICE_SPIRE_UNIT.night_vision),
        ("BountyGoldMin", ICE_SPIRE_UNIT.bounty_gold.min),
        ("BountyGoldMax", ICE_SPIRE_UNIT.bounty_gold.max),
        ("BountyXP", ICE_SPIRE_UNIT.bounty_xp),
    ] {
        assert_eq!(actual, row.first(field).int(), "{} {field}", row.key);
    }
}
