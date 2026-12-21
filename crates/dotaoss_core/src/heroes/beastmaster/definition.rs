unit!(700);

const fn razorback_unit(level: usize) -> UnitDef {
    let v = &data::BEASTMASTER_SUMMON_RAZORBACK_V;
    crate::unit_data::BEASTMASTER_BOAR_DEF
        .with_kind(UnitKind::CreepNeutral)
        .with_max_hp(v.boar_base_max_health.at(level).int())
        .with_damage(v.boar_base_damage.at(level).int(), 0)
        .with_attack_backswing(500)
        .with_move_speed(v.boar_base_movespeed.at(level).int())
        .with_bounty_xp(v.boar_base_xp_bounty.at(level).int())
}

pub const RAZORBACK_UNITS: [UnitDef; 4] = [
    razorback_unit(0),
    razorback_unit(1),
    razorback_unit(2),
    razorback_unit(3),
];

const fn raptor_unit(level: usize) -> UnitDef {
    let v = &data::BEASTMASTER_SUMMON_RAPTOR_V;
    let vision = v.hawk_base_vision_range.at(level).int();
    crate::unit_data::BEASTMASTER_HAWK_DEF
        .with_kind(UnitKind::CreepNeutral)
        .with_max_hp(v.hawk_base_max_health.at(level).int())
        .with_magic_resist_pct(v.hawk_base_magic_resist.at(level).int())
        .with_move_speed(v.min_move_speed.first().int())
        .with_vision(vision, vision)
        .with_bounty_gold(GoldRange::exactly(v.hawk_base_gold_bounty.at(level).int()))
        .with_bounty_xp(v.hawk_base_xp_bounty.at(level).int())
}

pub const RAPTOR_UNITS: [UnitDef; 4] = [
    raptor_unit(0),
    raptor_unit(1),
    raptor_unit(2),
    raptor_unit(3),
];

pub const THUNDERHIDE_UNIT: UnitDef = crate::unit_data::BEASTMASTER_THUNDERHIDE_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_max_hp(
        data::BEASTMASTER_SUMMON_THUNDERHIDE_V
            .thunderhide_base_max_health
            .first()
            .int(),
    )
    .with_damage(
        data::BEASTMASTER_SUMMON_THUNDERHIDE_V
            .thunderhide_base_damage
            .first()
            .int(),
        0,
    )
    .with_attack_backswing(500)
    .with_move_speed(
        data::BEASTMASTER_SUMMON_THUNDERHIDE_V
            .thunderhide_base_movespeed
            .first()
            .int(),
    )
    .with_bounty_xp(
        data::BEASTMASTER_SUMMON_THUNDERHIDE_V
            .thunderhide_base_xp_bounty
            .first()
            .int(),
    );

abilities!(
    imported,
    INNER_BEAST.with_granted_at(1),
    SUMMON_THUNDERHIDE.with_scepter(true).with_hidden(false),
    PRIMAL_ROAR.with_block(BlockTiming::Cast),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        WILD_AXES,
        SUMMON_RAZORBACK,
        SUMMON_RAPTOR,
        SUMMON_THUNDERHIDE,
        PRIMAL_ROAR,
        INNER_BEAST,
    ],
    INNER_BEAST,
    None
);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, WILD_AXES_AMP)
    },
    effect!(dispellable_debuff, BOAR_POISON).with_stat(stats::boar_poison),
    effect!(dispellable_debuff, RAPTOR_ROOT),
    effect!(buff, INNER_BEAST).with_stat(stats::inner_beast),
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(gathered, THUNDERHIDE_DRUM).with_stat(stats::thunderhide_drum)
    },
    effect!(dispellable_debuff, THUNDERHIDE_SLAM).with_stat(stats::thunderhide_slam),
    effect!(dispellable_debuff, PRIMAL_ROAR_SLOW).with_stat(stats::primal_roar_slow),
    EffectDef {
        dispellable: true,
        ..effect!(buff, PRIMAL_ROAR_SPEED)
    }
    .with_stat(stats::primal_roar_speed),
];

hero_entry!(
    HERO_DEF,
    &[
        WILD_AXES,
        SUMMON_RAZORBACK,
        SUMMON_RAPTOR,
        SUMMON_THUNDERHIDE,
        PRIMAL_ROAR,
        INNER_BEAST,
    ],
    EFFECTS,
);
