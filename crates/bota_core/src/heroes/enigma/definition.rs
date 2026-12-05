unit!(770);

/// Ranged Eidolon summoned by Demonic Summoning (and Shard Malefice).
pub const EIDOLON_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_eidolon"),
    kind: UnitKind::CreepNeutral,
    max_hp: 180,
    max_mana: 0,
    damage: 15,
    damage_spread: 3,
    attack_range: 380,
    acquisition: 800,
    attack_time: 1500,
    attack_speed: 100,
    attack_point: 400,
    attack_backswing: 400,
    projectile_speed: Some(900),
    armor: 2,
    magic_resist_pct: 30,
    move_speed: 280,
    turn_rate: crate::rules::FAST_TURN_RATE_BRADS, // KV 0.9 of `npc_dota_eidolon`
    day_vision: 1200,
    night_vision: 800,
    collision: crate::rules::MELEE_CREEP_COLLISION,
    bound: crate::rules::MELEE_CREEP_BOUND,
    bounty_gold: GoldRange { min: 17, max: 20 },
    bounty_xp: 10,
    ..crate::unit::BARE_UNIT
};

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
    effect!(dispellable_debuff, ENIGMA_MALEFICE),
    effect!(buff, ENIGMA_EIDOLON),
    effect!(debuff, ENIGMA_MIDNIGHT_PULSE),
    effect!(debuff, ENIGMA_EVENT_HORIZON),
    effect!(debuff, ENIGMA_BLACK_HOLE),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, EVENT_HORIZON, None),
    ABILITIES,
    EFFECTS
);
