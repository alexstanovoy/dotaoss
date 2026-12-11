unit!(500);

/// Swarm beetle summon latching onto an enemy unit (destroyable by fixed hero/creep attacks).
pub const SWARM_BEETLE_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_weaver_swarm"),
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 6,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 1000,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 300,
    projectile_speed: None,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 0,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 321,
    night_vision: 321,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange { min: 32, max: 34 },
    bounty_xp: 20,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

pub const HERO_DEF: HeroDef = hero_def!(data, imported, THREADS_OF_FATE, None,);

abilities!(
    imported,
    SHUKUCHI.with_behavior_flags(crate::Behavior::IMMEDIATE).with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    GEMINATE_ATTACK.with_attack_windup(),
    TIME_LAPSE_ALLY
        .with_scepter(true)
        .with_hidden(false)
        .with_ultimate(true)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true)),
);

pub const ABILITIES: &[AbilityDef] = &[
    THE_SWARM,
    SHUKUCHI,
    GEMINATE_ATTACK,
    TIME_LAPSE_ALLY,
    TIME_LAPSE,
    THREADS_OF_FATE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(debuff, WEAVER_SWARM_DEBUFF).with_stat(stats::swarm_debuff),
    effect!(buff, WEAVER_SHUKUCHI).with_stat(stats::shukuchi),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, SHUKUCHI_GEMINATE_MARK)
    },
    EffectDef {
        per_source: true,
        ..effect!(debuff, THREADS_OF_FATE_ESTABLISHED)
    },
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, SHUKUCHI_SLOW).with_stat(stats::shukuchi_slow)
    },
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
