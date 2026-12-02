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
            ignore_status_resistance: true,
            ..debuff(168, "modifier_maledict")
        },
        buff(169, "modifier_witchdoctor_voodoo_switcheroo"),
        EffectDef {
            kept_through_death: true,
            ..buff(170, "modifier_item_grisgris_counter")
        },
    ],
);
