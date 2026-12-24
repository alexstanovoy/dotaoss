hero_entry!(
    HERO_DEF,
    &[
        ROCKET_BARRAGE,
        HOMING_MISSILE,
        FLAK_CANNON,
        AFTERBURNER,
        SIDE_GUNNER,
        CALL_DOWN
    ],
    &[
        fleeting(288, "modifier_gyrocopter_rocket_barrage"),
        crate::EffectDef {
            audience: crate::EffectAudience::CasterSide,
            ..debuff(289, "modifier_gyrocopter_homing_missile")
        },
        buff(290, "modifier_gyrocopter_flak_cannon"),
        dispellable_debuff(291, "modifier_gyrocopter_call_down_slow").with_stat(stats::call_down_slow),
        fleeting(292, "modifier_gyrocopter_afterburner"),
    ],
);
