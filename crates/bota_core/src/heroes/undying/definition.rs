unit!(300);

use crate::unit_data::{
    UNDYING_TOMBSTONE_1_UNIT, UNDYING_TOMBSTONE_2_UNIT, UNDYING_TOMBSTONE_3_UNIT,
    UNDYING_TOMBSTONE_4_UNIT, UNDYING_TOMBSTONE_ZOMBIE_UNIT,
};

const fn tombstone(row: crate::ScriptData) -> UnitDef {
    UnitDef {
        template: crate::Template::Unit(row.key),
        facing_class: Some(crate::UnitFacingClass::Tombstone),
        kind: UnitKind::Ward,
        max_hp: row.first("StatusHealth").int(),
        day_vision: row.first("VisionDaytimeRange").int(),
        night_vision: row.first("VisionNighttimeRange").int(),
        collision: 24,
        bound: 24,
        armor: row.first("ArmorPhysical").int(),
        magic_resist_pct: row.first("MagicalResistance").int(),
        bounty_gold: GoldRange::new(row.first("BountyGoldMin").int(), row.first("BountyGoldMax").int()),
        bounty_xp: row.first("BountyXP").int(),
        hit_count: Some(HitCount::pips(false)),
        ..BARE_UNIT
    }
}

/// Undying's Tombstone summons (`npc_dota_unit_tombstone1` through `4`).
pub static TOMBSTONE_UNITS: [UnitDef; 4] = [
    tombstone(UNDYING_TOMBSTONE_1_UNIT),
    tombstone(UNDYING_TOMBSTONE_2_UNIT),
    tombstone(UNDYING_TOMBSTONE_3_UNIT),
    tombstone(UNDYING_TOMBSTONE_4_UNIT),
];

const fn zombie_value(key: &str) -> i32 {
    UNDYING_TOMBSTONE_ZOMBIE_UNIT.first(key).int()
}

/// Undying's Tombstone Zombie (`npc_dota_unit_undying_zombie`).
pub static TOMBSTONE_ZOMBIE_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_unit_undying_zombie"),
    kind: UnitKind::CreepNeutral,
    max_hp: zombie_value("StatusHealth"),
    damage: zombie_value("AttackDamageMin"),
    damage_spread: zombie_value("AttackDamageMax") - zombie_value("AttackDamageMin"),
    attack_range: zombie_value("AttackRange"),
    acquisition: zombie_value("AttackAcquisitionRange"),
    attack_time: UNDYING_TOMBSTONE_ZOMBIE_UNIT.first("AttackRate").0 as u32,
    attack_point: UNDYING_TOMBSTONE_ZOMBIE_UNIT.first("AttackAnimationPoint").0 as u32,
    attack_backswing: 300,
    armor: zombie_value("ArmorPhysical"),
    magic_resist_pct: zombie_value("MagicalResistance"),
    move_speed: zombie_value("MovementSpeed"),
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: zombie_value("VisionDaytimeRange"),
    night_vision: zombie_value("VisionNighttimeRange"),
    collision: 8,
    bound: 16,
    bounty_gold: GoldRange::new(zombie_value("BountyGoldMin"), zombie_value("BountyGoldMax")),
    bounty_xp: zombie_value("BountyXP"),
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
    effect!(debuff, DECAY_DEBUFF).with_stat(stats::decay_debuff),
    effect!(buff, DECAY_BUFF).with_stat(stats::decay_buff),
    effect!(dispellable_debuff, TOMBSTONE_ZOMBIE_DEATHLUST).with_stat(stats::tombstone_zombie_deathlust),
    effect!(strong_debuff, UNDYING_BITE)
        .with_stat(stats::undying_bite)
        .with_states(crate::StateRow::always(crate::State::SILENCED)),
    effect!(buff, FLESH_GOLEM).with_stat(stats::flesh_golem),
    effect!(dispellable_debuff, FLESH_GOLEM_PLAGUE).with_stat(stats::flesh_golem_plague),
    effect!(buff, CEASELESS_DIRGE_BUFF),
];

hero_entry!(HERO_DEF, declared, EFFECTS);

#[cfg(test)]
#[test]
fn tombstone_and_zombie_fields_follow_their_unit_rows() {
    let rows = [
        (&TOMBSTONE_UNITS[0], UNDYING_TOMBSTONE_1_UNIT),
        (&TOMBSTONE_UNITS[1], UNDYING_TOMBSTONE_2_UNIT),
        (&TOMBSTONE_UNITS[2], UNDYING_TOMBSTONE_3_UNIT),
        (&TOMBSTONE_UNITS[3], UNDYING_TOMBSTONE_4_UNIT),
        (&TOMBSTONE_ZOMBIE_UNIT, UNDYING_TOMBSTONE_ZOMBIE_UNIT),
    ];
    for (unit, row) in rows {
        for (field, actual) in [
            ("StatusHealth", unit.max_hp),
            ("ArmorPhysical", unit.armor),
            ("MagicalResistance", unit.magic_resist_pct),
            ("VisionDaytimeRange", unit.day_vision),
            ("VisionNighttimeRange", unit.night_vision),
            ("BountyGoldMin", unit.bounty_gold.min),
            ("BountyGoldMax", unit.bounty_gold.max),
            ("BountyXP", unit.bounty_xp),
            ("MovementSpeed", unit.move_speed),
        ] {
            assert_eq!(actual, row.first(field).int(), "{} {field}", row.key);
        }
    }
    let zombie = &TOMBSTONE_ZOMBIE_UNIT;
    let row = UNDYING_TOMBSTONE_ZOMBIE_UNIT;
    for (field, actual) in [
        ("AttackDamageMin", zombie.damage),
        ("AttackDamageMax", zombie.damage + zombie.damage_spread),
        ("AttackRange", zombie.attack_range),
        ("AttackAcquisitionRange", zombie.acquisition),
    ] {
        assert_eq!(actual, row.first(field).int(), "{} {field}", row.key);
    }
    assert_eq!(zombie.attack_time, row.first("AttackRate").secs().0);
    assert_eq!(zombie.attack_point, row.first("AttackAnimationPoint").secs().0);
}
