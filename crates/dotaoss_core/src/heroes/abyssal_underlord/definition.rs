pub const ABYSSAL_UNDERLORD: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_ABYSSAL_UNDERLORD,
    650,
);
pub const FIRESTORM: AbilityDef = ability_from_data(
        AbilityId::FIRESTORM,
        &data::ABYSSAL_UNDERLORD_FIRESTORM,
    )
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_at_an_enemy(false)
    .with_targets(TargetFilter::HEROES_AND_BASIC);
pub const PIT_OF_MALICE: AbilityDef = ability_from_data(
    AbilityId::PIT_OF_MALICE,
    &data::ABYSSAL_UNDERLORD_PIT_OF_MALICE,
);
pub const ATROPHY_AURA: AbilityDef = ability_from_data(
    AbilityId::ATROPHY_AURA,
    &data::ABYSSAL_UNDERLORD_ATROPHY_AURA,
);
pub const DARK_PORTAL: AbilityDef = ability_from_data(
        AbilityId::DARK_PORTAL,
        &data::ABYSSAL_UNDERLORD_DARK_PORTAL,
    )
    .with_behavior_flags(crate::Behavior::UNIT_TARGET.and(crate::Behavior::NO_TARGET));
pub const RAID_BOSS: AbilityDef = ability_from_data(
        AbilityId::RAID_BOSS,
        &data::ABYSSAL_UNDERLORD_RAID_BOSS,
    )
    .with_max_level(1)
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ABYSSAL_UNDERLORD,
    key: "npc_dota_hero_abyssal_underlord",
    unit: &ABYSSAL_UNDERLORD,
    abilities: &[
        AbilityId::FIRESTORM,
        AbilityId::PIT_OF_MALICE,
        AbilityId::ATROPHY_AURA,
        AbilityId::DARK_PORTAL,
        AbilityId::RAID_BOSS,
    ],
    innate: Some(AbilityId::RAID_BOSS),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    EffectDef {
        per_source: true,
        ..dispellable_debuff(
                EffectId::FIRESTORM_BURN.0,
                "modifier_abyssal_underlord_firestorm_burn",
            )
            .with_tick_schedule(crate::TickSchedule::ImmediateAndFinal)
    },
    dispellable_debuff(
        EffectId::PIT_OF_MALICE_ROOT.0,
        "modifier_abyssal_underlord_pit_of_malice_ensare",
    ),
    dispellable_debuff(
            EffectId::PIT_OF_MALICE_SLOW.0,
            "modifier_abyssal_underlord_pit_of_malice_slow",
        )
        .with_stat(stats::pit_of_malice_slow),
    EffectDef {
        per_source: true,
        ..debuff(
            EffectId::ATROPHY_AURA_DEBUFF.0,
            "modifier_abyssal_underlord_atrophy_aura_effect",
        )
    }
        .with_stat(stats::atrophy_aura_debuff),
    gathered(
            EffectId::ATROPHY_AURA_DAMAGE.0,
            "modifier_abyssal_underlord_atrophy_aura_dmg_buff_counter",
        )
        .with_stat(stats::atrophy_aura_damage),
    fleeting(EffectId::RAID_BOSS_BUFF.0, "modifier_underlord_portal_buff")
        .with_stat(stats::raid_boss_buff),
    fleeting(EffectId::RAID_BOSS_BARRIER.0, "modifier_underlord_portal_barrier"),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[FIRESTORM, PIT_OF_MALICE, ATROPHY_AURA, DARK_PORTAL, RAID_BOSS],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ABYSSAL_UNDERLORD,
    ability_data: data::ABILITY_ROWS,
};
