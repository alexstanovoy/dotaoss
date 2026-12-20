unit!(600);

/// Immobile Skeleton Archer summoned by Skeleton Walk and Burning Army
/// (`npc_dota_clinkz_skeleton_archer`, with hit-count pips, attack rate, and Clinkz's attack range
/// verified on Dota 7.42a build 7029).
pub static SKELETON_ARCHER_UNIT: UnitDef = crate::unit_data::CLINKZ_SKELETON_ARCHER_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(data::CLINKZ_WIND_WALK_V.skeleton_health.first().int() * crate::QUARTERS_A_PIP)
    .with_attack_range(data::NPC_DOTA_HERO_CLINKZ.attack_range)
    .with_attack_time(data::CLINKZ_WIND_WALK_V.attack_rate.first().0 as u32)
    .with_attack_backswing(500)
    .with_hit_count(Some(HitCount::pips(false)));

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
