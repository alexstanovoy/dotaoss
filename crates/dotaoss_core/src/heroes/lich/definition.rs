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

/// Shard Ice Spire unit (`npc_dota_lich_ice_spire`: `4` hero hits / `16` creep hits to destroy).
/// Build 7029 live probe: `hull=16, pad=36, NoUnitCollision=false` (heroes detour around it),
/// so both VPK `collision` and `bound` are preserved directly.
pub const ICE_SPIRE_UNIT: UnitDef = crate::unit_data::LICH_ICE_SPIRE_DEF
    .with_kind(UnitKind::Ward)
    .with_neutral_ward_target(true)
    .with_max_hp(data::LICH_ICE_SPIRE_V.max_hero_attacks.first().int() * QUARTERS_A_PIP)
    .with_hit_count(Some(HitCount::pips(false)));

/// How often Sinister Gaze drains mana, from the moment it takes hold; no value of it says so.
pub const SINISTER_GAZE_DRAIN_PERIOD: Period = Period::of_millis::<100>();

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
