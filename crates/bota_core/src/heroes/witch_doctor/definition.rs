hero_entry!(
    HERO_DEF,
    &[
        PARALYZING_CASK,
        VOODOO_RESTORATION,
        MALEDICT,
        VOODOO_SWITCHEROO,
        GRIS_GRIS,
        DEATH_WARD
    ],
    &[
        buff(166, "modifier_voodoo_restoration_aura"),
        buff(167, "modifier_voodoo_restoration_heal"),
        EffectDef {
            resist: crate::Resist::Fixed,
            ..debuff(168, "modifier_maledict")
        },
        buff(169, "modifier_witchdoctor_voodoo_switcheroo").with_states(crate::StateRow::always(
            crate::State::STUNNED
                .union(crate::State::INVULNERABLE)
                .union(crate::State::PHASED)
                .union(crate::State::OUT_OF_GAME)
                .union(crate::State::HIDDEN_BODY)
                .union(crate::State::CONCEALED)
                .union(crate::State::TRUESIGHT_IMMUNE),
        )),
        EffectDef {
            kept_through_death: true,
            ..buff(170, "modifier_item_grisgris_counter")
        },
    ],
);
