unit!(700);

abilities!(
    DEVOUR.with_targets(TargetFilter::of(
        &[
            UnitKind::CreepMelee,
            UnitKind::CreepFlagbearer,
            UnitKind::CreepRanged,
            UnitKind::CreepSiege,
            UnitKind::CreepNeutral,
        ],
        false,
    )),
    SCORCHED_EARTH,
    INFERNAL_BLADE.with_attack_windup(),
    DOOM.with_block(BlockTiming::Cast),
    LVL_PAIN.with_pierces(Pierces::No),
);

pub const ABILITIES: &[AbilityDef] = &[DEVOUR, SCORCHED_EARTH, INFERNAL_BLADE, DOOM, LVL_PAIN];

pub const EFFECTS: &[EffectDef] = &[
    effect!(buff, DEVOUR),
    effect!(buff, SCORCHED_EARTH).with_stat(stats::scorched_earth),
    effect!(dispellable_debuff, INFERNAL_BLADE_BURN),
    effect!(debuff, DOOM)
        .with_tick_schedule(crate::TickSchedule::ImmediateNoFinal)
        .with_fixed_duration(),
    effect!(buff, DOOM_AURA_SELF),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, LVL_PAIN_DEBUFF)
    },
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [DEVOUR, SCORCHED_EARTH, INFERNAL_BLADE, DOOM, LVL_PAIN],
    LVL_PAIN,
    None
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
