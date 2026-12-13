hero_entry!(
    HERO_DEF,
    &[
        SHRAPNEL,
        HEADSHOT,
        TAKE_AIM,
        CONCUSSIVE_GRENADE,
        KEEN_SCOPE,
        ASSASSINATE
    ],
    &[
        debuff(249, "modifier_sniper_shrapnel_slow"),
        dispellable_debuff(250, "modifier_sniper_headshot_slow"),
        fleeting(251, "modifier_sniper_take_aim_bonus"),
        EffectDef {
            per_source: true,
            ..debuff(252, "modifier_sniper_assassinate").with_caster_sight(200, true)
        },
        dispellable_debuff(253, "modifier_sniper_concussive_grenade_slow"),
    ],
);
