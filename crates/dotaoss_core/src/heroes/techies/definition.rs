unit!(500);

/// Invisible destroyable Proximity Mine (1 attack to destroy).
pub const PROXIMITY_MINE_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_techies_land_mine"),
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 1,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 64,
    night_vision: 64,
    collision: 0,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 15, max: 15 },
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

/// Destroyable Shard Mutually Assured Destruction barrel (3 hero-attack pips).
pub const MAD_BARREL_UNIT: UnitDef = UnitDef {
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 3,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 400,
    night_vision: 400,
    collision: 0,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 0, max: 0 },
    bounty_xp: 0,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

abilities!(
    STICKY_BOMB,
    REACTIVE_TAZER,
    BLAST_OFF,
    MINEFIELD_SIGN.with_scepter(true).with_hidden(false),
    PROXIMITY_MINES,
    REACTIVE_TAZER_STOP.with_hidden(false),
    FOCUSED_DETONATE.with_shard(true).with_hidden(false),
);

pub const MUTUALLY_ASSURED_DESTRUCTION: AbilityDef = AbilityDef {
    passive: false,
    hidden: false,
    aim: Aim::Point,
    ..ability_from_data(
        AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
        &data::TECHIES_MUTUALLY_ASSURED_DESTRUCTION,
    )
    .with_bar(crate::BarRule::WithUpgrade(crate::HeroUpgrade::Shard))
};

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::STICKY_BOMB,
    AbilityId::REACTIVE_TAZER,
    AbilityId::BLAST_OFF,
    AbilityId::MINEFIELD_SIGN,
    AbilityId::PROXIMITY_MINES,
    AbilityId::REACTIVE_TAZER_STOP,
    AbilityId::FOCUSED_DETONATE,
    AbilityId::MUTUALLY_ASSURED_DESTRUCTION,
];

const ABILITIES: &[AbilityDef] = &[
    STICKY_BOMB,
    REACTIVE_TAZER,
    BLAST_OFF,
    MINEFIELD_SIGN,
    PROXIMITY_MINES,
    REACTIVE_TAZER_STOP,
    FOCUSED_DETONATE,
    MUTUALLY_ASSURED_DESTRUCTION,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, STICKY_BOMB_SLOW).with_stat(stats::sticky_bomb_slow),
    effect!(dispellable_debuff, STICKY_BOMB_SLOW_SECONDARY).with_stat(stats::sticky_bomb_slow_secondary),
    EffectDef {
        per_source: true,
        ..effect!(fleeting, REACTIVE_TAZER).with_stat(stats::reactive_tazer)
    },
    effect!(dispellable_debuff, REACTIVE_TAZER_DISARMED),
    effect!(buff, BLAST_OFF_LEAP),
    effect!(buff, PROXIMITY_MINE),
    effect!(dispellable_debuff, PROXIMITY_MINE_BURN).with_stat(stats::proximity_mine_burn),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, MUTUALLY_ASSURED_DESTRUCTION, None),
    ABILITIES,
    EFFECTS
);
