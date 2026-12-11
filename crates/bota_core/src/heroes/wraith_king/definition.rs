data_refs!(
    HELLFIRE_BLAST_DATA = SKELETON_KING_HELLFIRE_BLAST,
    BONE_GUARD_DATA = SKELETON_KING_BONE_GUARD,
    MORTAL_STRIKE_DATA = SKELETON_KING_MORTAL_STRIKE,
    VAMPIRIC_SPIRIT_DATA = SKELETON_KING_VAMPIRIC_SPIRIT,
    REINCARNATION_DATA = SKELETON_KING_REINCARNATION,
);

unit!(440);

pub const SKELETON_WARRIOR_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_wraith_king_skeleton_warrior"),
    kind: UnitKind::CreepNeutral,
    max_hp: 175,
    max_mana: 0,
    damage: 29,
    damage_spread: 5,
    attack_range: 115,
    acquisition: 600,
    attack_time: 1200,
    attack_speed: 100,
    attack_point: 560,
    attack_backswing: 440,
    armor: 2,
    magic_resist_pct: 50,
    move_speed: 350,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 600,
    collision: crate::rules::MELEE_CREEP_COLLISION,
    bound: crate::rules::MELEE_CREEP_BOUND,
    bounty_gold: GoldRange::exactly(5),
    bounty_xp: 5,
    ..crate::unit::BARE_UNIT
};

abilities!(
    imported,
    WRAITHFIRE_BLAST.with_block(BlockTiming::Impact),
    REINCARNATION.with_range(600),
);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::WRAITHFIRE_BLAST,
    AbilityId::BONE_GUARD,
    AbilityId::MORTAL_STRIKE,
    AbilityId::VAMPIRIC_SPIRIT,
    AbilityId::REINCARNATION,
];

const ABILITIES: &[AbilityDef] = &[
    WRAITHFIRE_BLAST,
    BONE_GUARD,
    MORTAL_STRIKE,
    VAMPIRIC_SPIRIT,
    REINCARNATION,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, WRAITHFIRE_BLAST_DOT).with_stat(stats::wraithfire_blast_dot),
    effect!(gathered, BONE_GUARD),
    effect!(buff, BONE_GUARD_SUMMON),
    EffectDef {
        dispellable: true,
        ..effect!(buff, WRAITHFIRE_BLAST_SKELETON_BUFF).with_stat(stats::wraithfire_blast_skeleton_buff)
    },
    EffectDef {
        ignore_status_resistance: true,
        ..effect!(dispellable_debuff, MORTAL_STRIKE_CURSE)
    },
    effect!(dispellable_debuff, REINCARNATE_SLOW).with_stat(stats::reincarnate_slow),
    effect!(buff, WRAITH_DELAY),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, VAMPIRIC_SPIRIT, None),
    ABILITIES,
    EFFECTS
);
