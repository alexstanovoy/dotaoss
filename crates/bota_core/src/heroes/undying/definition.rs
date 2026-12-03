unit!(300);

/// Undying's Tombstone summon (`npc_dota_unit_tombstone1`..`4`).
pub static TOMBSTONE_UNIT: UnitDef = UnitDef {
    facing_class: Some(crate::UnitFacingClass::Tombstone),
    kind: UnitKind::Ward,
    max_hp: 20,
    day_vision: 1800,
    night_vision: 1800,
    collision: 24,
    bound: 24,
    bounty_gold: GoldRange::exactly(125),
    bounty_xp: 125,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

/// Undying's Tombstone Zombie (`npc_dota_unit_undying_zombie`).
pub static TOMBSTONE_ZOMBIE_UNIT: UnitDef = UnitDef {
    kind: UnitKind::CreepNeutral,
    max_hp: 4,
    damage: 34,
    damage_spread: 0,
    attack_range: 115,
    acquisition: 800,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 300,
    armor: 0,
    magic_resist_pct: 100,
    move_speed: 375,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 800,
    collision: 8,
    bound: 16,
    bounty_gold: GoldRange::ZERO,
    bounty_xp: 0,
    spell_immune: true,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

abilities!(
    imported,
    SOUL_RIP
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::ANY),
    UNDYING_BITE
        .with_block(BlockTiming::Cast)
        .with_shard(true)
        .with_hidden(false),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, CEASELESS_DIRGE, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(debuff, DECAY_DEBUFF),
    effect!(buff, DECAY_BUFF),
    effect!(dispellable_debuff, TOMBSTONE_ZOMBIE_DEATHLUST),
    effect!(strong_debuff, UNDYING_BITE),
    effect!(buff, FLESH_GOLEM),
    effect!(dispellable_debuff, FLESH_GOLEM_PLAGUE),
    effect!(buff, CEASELESS_DIRGE_BUFF),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
