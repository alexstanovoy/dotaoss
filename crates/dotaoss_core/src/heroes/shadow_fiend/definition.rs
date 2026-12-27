pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        RAZE_NEAR,
        RAZE_MID,
        RAZE_FAR,
        REQUIEM,
        NECROMASTERY,
        PRESENCE,
        FEAST_OF_SOULS,
    ],
    effects: &[
        gathered(11, "modifier_nevermore_necromastery"),
        debuff(12, "modifier_nevermore_presence")
            .with_immunity(crate::ImmunityPolicy::Pierces),
        dispellable_debuff(15, "modifier_nevermore_shadowraze_debuff")
            .with_stat(stats::shadowraze),
        EffectDef {
            dispellable: true,
            strong_dispellable: true,
            ..debuff(17, "modifier_nevermore_requiem_fear")
        },
        dispellable_debuff(18, "modifier_nevermore_requiem_slow")
            .with_stat(stats::requiem_slow),
        fleeting(19, "modifier_nevermore_frenzy").with_stat(stats::feasting),
        buff(20, "modifier_nevermore_feast_of_souls_linger"),
    ],
    data: &data::NPC_DOTA_HERO_NEVERMORE,
    ability_data: data::ABILITY_ROWS,
};
