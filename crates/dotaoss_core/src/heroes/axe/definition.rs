pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        BERSERKERS_CALL,
        BATTLE_HUNGER,
        COUNTER_HELIX,
        CULLING_BLADE,
        ONE_MAN_ARMY,
    ],
    effects: &[
        debuff(157, "modifier_axe_berserkers_call")
            .with_immunity(crate::ImmunityPolicy::Pierces),
        buff(158, "modifier_axe_berserkers_call_armor")
            .with_stat(stats::berserkers_call_armor),
        dispellable_debuff(159, "modifier_axe_battle_hunger")
            .with_stat(stats::battle_hunger)
            .with_fixed_duration()
            .with_tick_schedule(crate::TickSchedule::ImmediateAndFinal),
        EffectDef {
            kept_through_death: true,
            ..buff(160, "modifier_axe_battle_hunger_self_movespeed")
                .with_stat(stats::battle_hunger_self)
        },
        EffectDef {
            kept_through_death: true,
            ..buff(161, "modifier_axe_counter_helix")
        },
        dispellable_debuff(162, "modifier_axe_counter_helix_damage_reduction")
            .with_immunity(crate::ImmunityPolicy::Pierces),
        fleeting(163, "modifier_axe_culling_blade_boost")
            .with_stat(stats::culling_blade_boost),
        gathered(164, "modifier_axe_culling_blade_permanent")
            .with_stat(stats::culling_blade_permanent),
        buff(165, "modifier_axe_one_man_army").with_stat(stats::one_man_army),
    ],
    data: &data::NPC_DOTA_HERO_AXE,
    ability_data: data::ABILITY_ROWS,
};
