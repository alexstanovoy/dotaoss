unit!(770);

/// Ranged Eidolon base stats by Demonic Summoning rank (Lesser / Eidolon / Greater / Dire).
const fn eidolon_unit(
    max_hp: i32,
    hp_regen: i32,
    damage_min: i32,
    attack_range: i32,
    armor: i32,
    magic_resist_pct: i32,
    move_speed: i32,
) -> UnitDef {
    let tps = crate::rules::TICKS_PER_SECOND as i32;
    UnitDef {
        template: crate::Template::Unit("npc_dota_eidolon"),
        kind: UnitKind::CreepNeutral,
        max_hp,
        max_mana: 0,
        hp_regen: dotaoss_proto::Fixed {
            raw: (hp_regen * dotaoss_proto::Fixed::ONE.raw + tps - 1) / tps,
        },
        damage: damage_min,
        damage_spread: 6,
        attack_range,
        acquisition: 800,
        attack_time: 1500,
        attack_speed: 100,
        attack_point: 200,
        attack_backswing: 400,
        projectile_speed: Some(900),
        armor,
        magic_resist_pct,
        move_speed,
        turn_rate: crate::rules::FAST_TURN_RATE_BRADS, // KV 0.9 of `npc_dota_eidolon`
        day_vision: 1200,
        night_vision: 800,
        collision: crate::rules::MELEE_CREEP_COLLISION,
        bound: crate::rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange { min: 17, max: 20 },
        bounty_xp: 10,
        ..crate::unit::BARE_UNIT
    }
}

/// Ranged Eidolon unit definitions by Demonic Summoning rank (`0..=3`).
pub const EIDOLON_UNITS: [UnitDef; 4] = [
    eidolon_unit(180, 1, 12, 380, 2, 30, 280),
    eidolon_unit(200, 2, 24, 420, 3, 40, 310),
    eidolon_unit(220, 3, 36, 460, 4, 50, 340),
    eidolon_unit(240, 4, 48, 500, 5, 60, 370),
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
