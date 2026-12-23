unit!(650);

abilities!(
    FIRESTORM
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::HEROES_AND_BASIC),
    PIT_OF_MALICE,
    ATROPHY_AURA,
    DARK_PORTAL.with_behavior_flags(crate::Behavior::UNIT_TARGET.and(crate::Behavior::NO_TARGET)),
    RAID_BOSS.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        FIRESTORM,
        PIT_OF_MALICE,
        ATROPHY_AURA,
        DARK_PORTAL,
        RAID_BOSS
    ],
    RAID_BOSS,
    None,
);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, FIRESTORM_BURN)
            .with_tick_schedule(crate::TickSchedule::ImmediateAndFinal)
    },
    effect!(dispellable_debuff, PIT_OF_MALICE_ROOT),
    effect!(dispellable_debuff, PIT_OF_MALICE_SLOW).with_stat(stats::pit_of_malice_slow),
    EffectDef {
        per_source: true,
        ..effect!(debuff, ATROPHY_AURA_DEBUFF)
    }
    .with_stat(stats::atrophy_aura_debuff),
    effect!(gathered, ATROPHY_AURA_DAMAGE).with_stat(stats::atrophy_aura_damage),
    effect!(fleeting, RAID_BOSS_BUFF).with_stat(stats::raid_boss_buff),
    effect!(fleeting, RAID_BOSS_BARRIER),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
