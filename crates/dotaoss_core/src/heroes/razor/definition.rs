pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        PLASMA_FIELD,
        STATIC_LINK,
        STORM_SURGE,
        UNSTABLE_CURRENT,
        EYE_OF_THE_STORM,
    ],
    effects: &[
        dispellable_debuff(293, "modifier_razor_plasma_field_slow"),
        buff(294, "modifier_razor_static_link_buff"),
        debuff(295, "modifier_razor_static_link_debuff")
            .with_immunity(crate::ImmunityPolicy::Pierces),
        dispellable_debuff(296, "modifier_razor_storm_surge_slow"),
        EffectDef {
            stack: crate::StackPolicy::Multiple,
            ..buff(297, "modifier_razor_eye_of_the_storm")
        },
        debuff(298, "modifier_razor_eye_of_the_storm_armor"),
        EffectDef {
            kept_through_death: true,
            ..buff(299, "modifier_razor_unstable_current")
        },
    ],
    data: &data::NPC_DOTA_HERO_RAZOR,
    ability_data: data::ABILITY_ROWS,
};
