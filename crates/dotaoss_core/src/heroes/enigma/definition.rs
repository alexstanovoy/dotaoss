unit!(770);

/// Ranged Eidolon base stats by Demonic Summoning rank (Lesser / Eidolon / Greater / Dire),
/// imported from `npc_dota_{lesser_,greater_,dire_,}eidolon` with `enigma_demonic_conversion`
/// per-rank overrides.
const fn eidolon_unit(base: UnitDef, level: usize) -> UnitDef {
    let v = &data::ENIGMA_DEMONIC_CONVERSION_V;
    let spread_half = v.eidolon_damage_spread.at(level).int();
    let base_dmg = v.eidelon_base_damage.at(level).int();
    base.with_kind(UnitKind::CreepNeutral)
        .with_max_hp(v.eidelon_max_health.at(level).int())
        .with_damage(base_dmg - spread_half, spread_half * 2)
        .with_attack_range(v.eidolon_attack_range.at(level).int())
        .with_attack_backswing(400)
        .with_move_speed(v.eidelon_base_movespeed.at(level).int())
        .with_bounty_gold(GoldRange::new(
            v.eidolon_gold_bounty_min.at(level).int(),
            v.eidolon_gold_bounty_max.at(level).int(),
        ))
        .with_bounty_xp(v.eidolon_xp_bounty.at(level).int())
}

/// Ranged Eidolon unit definitions by Demonic Summoning rank (`0..=3`).
pub const EIDOLON_UNITS: [UnitDef; 4] = [
    eidolon_unit(crate::unit_data::LESSER_EIDOLON_DEF, 0),
    eidolon_unit(crate::unit_data::EIDOLON_DEF, 1),
    eidolon_unit(crate::unit_data::GREATER_EIDOLON_DEF, 2),
    eidolon_unit(crate::unit_data::DIRE_EIDOLON_DEF, 3),
];

/// Rank-1 Eidolon definition for generic unit registry tables.
pub const EIDOLON_UNIT: UnitDef = EIDOLON_UNITS[0];

abilities!(
    MALEFICE
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::ENIGMA_MALEFICE.cast_range)),
);

/// Flat `AbilityHealthCost` by level.
pub const DEMONIC_CONVERSION_HEALTH_COST: [i32; 4] = [75, 100, 125, 150];

/// `vision_cone` from Event Horizon, kept in hundred-thousandths for its angular cutoff.
pub const EVENT_HORIZON_VISION_CONE: i128 = 8_715;

abilities!(
    DEMONIC_CONVERSION,
    MIDNIGHT_PULSE,
    BLACK_HOLE,
    EVENT_HORIZON
);

// Hidden innate MUST be placed at the tail after shown active/ultimate abilities.
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::MALEFICE,
    AbilityId::DEMONIC_CONVERSION,
    AbilityId::MIDNIGHT_PULSE,
    AbilityId::BLACK_HOLE,
    AbilityId::EVENT_HORIZON,
];

const ABILITIES: &[AbilityDef] = &[
    MALEFICE,
    DEMONIC_CONVERSION,
    MIDNIGHT_PULSE,
    BLACK_HOLE,
    EVENT_HORIZON,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, ENIGMA_MALEFICE).with_fixed_duration(),
    effect!(buff, ENIGMA_EIDOLON).with_stat(stats::eidolon),
    effect!(debuff, ENIGMA_MIDNIGHT_PULSE),
    effect!(debuff, ENIGMA_EVENT_HORIZON).with_stat(stats::event_horizon),
    effect!(debuff, ENIGMA_BLACK_HOLE),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, EVENT_HORIZON, None),
    ABILITIES,
    EFFECTS
);
