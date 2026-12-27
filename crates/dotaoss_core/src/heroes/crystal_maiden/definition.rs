pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        CRYSTAL_NOVA,
        FROSTBITE,
        BRILLIANCE_AURA,
        CRYSTAL_CLONE,
        GLACIAL_GUARD,
        FREEZING_FIELD,
        FREEZING_FIELD_STOP,
    ],
    effects: &[
        EffectDef {
            dispellable: true,
            ..debuff(300, "modifier_crystal_maiden_crystal_nova")
                .with_stat(stats::crystal_nova)
        },
        EffectDef {
            dispellable: true,
            ..buff(301, "modifier_crystal_maiden_crystal_nova_barrier")
        },
        EffectDef {
            dispellable: true,
            states: crate::StateRow::always(
                crate::State::ROOTED.union(crate::State::DISARMED),
            ),
            ..debuff(302, "modifier_crystal_maiden_frostbite")
        },
        buff(303, "modifier_crystal_maiden_brilliance_aura_effect"),
        buff(304, "modifier_crystal_maiden_freezing_field")
            .with_stat(stats::freezing_field),
        EffectDef {
            dispellable: true,
            ..debuff(305, "modifier_crystal_maiden_freezing_field_slow")
                .with_stat(stats::freezing_field_slow)
        },
        buff(306, "modifier_crystal_maiden_crystal_clone_statue"),
    ],
    data: &data::NPC_DOTA_HERO_CRYSTAL_MAIDEN,
    ability_data: data::ABILITY_ROWS,
};
