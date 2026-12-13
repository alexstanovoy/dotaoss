unit!(600);

/// Immobile Skeleton Archer summoned by Skeleton Walk and Burning Army.
pub static SKELETON_ARCHER_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_clinkz_skeleton_archer"),
    kind: UnitKind::Ward,
    max_hp: 8,
    max_mana: 0,
    damage: 10,
    damage_spread: 0,
    attack_range: 600,
    acquisition: 600,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 500,
    projectile_speed: Some(900),
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 800,
    collision: 24,
    bound: 24,
    bounty_gold: GoldRange::exactly(20),
    bounty_xp: 20,
    hit_count: Some(HitCount::pips(false)),
    ..BARE_UNIT
};

abilities!(
    imported,
    SEARING_ARROWS.with_attack_windup(),
    BURNING_BARRAGE.with_shard(true).with_hidden(false),
    BURNING_ARMY
        .with_aim(dotaoss_proto::Aim::Vector).with_behavior_flags(crate::Behavior::POINT)
        .with_scepter(true)
        .with_hidden(false),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, INFERNAL_SHRED, None);

const EFFECTS: &[EffectDef] = &[
    effect!(fleeting, CLINKZ_STRAFE).with_stat(stats::strafe),
    effect!(buff, CLINKZ_DEATH_PACT),
    effect!(buff, CLINKZ_WIND_WALK).with_stat(stats::wind_walk),
    EffectDef {
        per_source: true,
        ..effect!(debuff, CLINKZ_INFERNAL_SHRED)
    },
    effect!(buff, CLINKZ_BURNING_BARRAGE)
        .with_states(crate::StateRow::always(crate::State::DISARMED)),
    effect!(buff, CLINKZ_BURNING_ARMY),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
