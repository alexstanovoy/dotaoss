unit!(500);

const fn spiderling_unit(level: usize) -> UnitDef {
    let base = crate::unit_data::BROODMOTHER_SPIDERLING_DEF;
    let base_hp = data::BROODMOTHER_SPAWN_SPIDERLINGS_V
        .tooltip_spiderling_hp
        .first()
        .int();
    let dmg_bonus = data::BROODMOTHER_SPAWN_SPIDERLINGS_V
        .damage_bonus
        .at(level)
        .int();
    base.with_kind(UnitKind::CreepNeutral)
        .with_max_hp(base_hp)
        .with_damage(base.damage + dmg_bonus, base.damage_spread)
        .with_attack_backswing(500)
}

pub const SPIDERLING_UNITS: [UnitDef; 3] =
    [spiderling_unit(0), spiderling_unit(1), spiderling_unit(2)];

/// Legacy `npc_dota_broodmother_spiderite` VPK unit row (retained for registry completeness;
/// in Dota 7.42a build 7029 `broodmother_spawn_spiderite` spawns `SPIDERLING_UNITS`, verified live).
pub const SPIDERITE_UNIT: UnitDef = crate::unit_data::BROODMOTHER_SPIDERITE_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_attack_backswing(500);

abilities!(INSATIABLE_HUNGER);

pub const WEB_UNIT: UnitDef = crate::unit_data::BROODMOTHER_WEB_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_max_hp(1)
    .with_hull(0, 0)
    .with_invulnerable(true);

const DESTROY_SPIN_WEB: AbilityDef = AbilityDef {
    behavior: crate::ability::BARE_ABILITY.behavior.and(crate::Behavior::IMMEDIATE),
    id: AbilityId::DESTROY_SPIN_WEB,
    key: "broodmother_spin_web_destroy",
    passive: false,
    max_level: 1,
    granted_at: Some(1),
    ..crate::ability::BARE_ABILITY
};

abilities!(
    SPIN_WEB,
    INCAPACITATING_BITE,
    STICKY_SNARE
        .with_aim(Aim::Vector)
        .with_scepter(true)
        .with_hidden(false),
    SPIDERS_MILK.with_granted_at(1),
    SPAWN_SPIDERLINGS.with_block(BlockTiming::Cast),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        INSATIABLE_HUNGER,
        SPIN_WEB,
        INCAPACITATING_BITE,
        STICKY_SNARE,
        SPAWN_SPIDERLINGS,
        SPIDERS_MILK,
    ],
    SPIDERS_MILK,
    None
);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        kept_through_death: true,
        ..effect!(buff, INSATIABLE_HUNGER).with_stat(stats::insatiable_hunger)
    },
    effect!(buff, SPIN_WEB)
        .with_stat(stats::spin_web)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(dispellable_debuff, INCAPACITATING_BITE).with_stat(stats::incapacitating_bite),
    effect!(dispellable_debuff, STICKY_SNARE_ROOT)
        .with_tick_schedule(TickSchedule::ImmediateNoFinal)
        .with_states(crate::StateRow::always(crate::State::ROOTED)),
    effect!(buff, SPIDERS_MILK_HEAL),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, SPAWN_SPIDERLINGS)
    },
    effect!(dispellable_debuff, SPAWN_SPIDERLINGS_SLOW).with_stat(stats::spawn_spiderlings_slow),
    effect!(dispellable_debuff, SPIDERLING_POISON_STING).with_stat(stats::spiderling_poison_sting),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, SPAWN_SPIDERITE_DEBUFF)
    },
];

hero_entry!(
    HERO_DEF,
    &[
        INSATIABLE_HUNGER,
        SPIN_WEB,
        INCAPACITATING_BITE,
        STICKY_SNARE,
        SPAWN_SPIDERLINGS,
        SPIDERS_MILK,
        DESTROY_SPIN_WEB,
    ],
    EFFECTS,
);
