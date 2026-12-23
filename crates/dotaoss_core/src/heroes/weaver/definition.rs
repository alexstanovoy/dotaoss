unit!(500);

/// Swarm beetle summon (`npc_dota_weaver_swarm`) latching onto an enemy unit (destroyable by
/// fixed hero/creep attacks).
pub const SWARM_BEETLE_UNIT: UnitDef = crate::unit_data::WEAVER_SWARM_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_max_hp(data::WEAVER_THE_SWARM_V.destroy_attacks.first().int() * 2)
    .with_no_attack()
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_hit_count(Some(HitCount::pips(false)));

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
        ..effect!(dispellable_debuff, THREADS_OF_FATE_ESTABLISHED)
    },
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, SHUKUCHI_SLOW).with_stat(stats::shukuchi_slow)
    },
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
