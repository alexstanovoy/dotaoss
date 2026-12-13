unit!(550);

abilities!(
    imported,
    VOID
        .with_block(BlockTiming::Cast),
    MIDNIGHT_FEAST
        .with_passive(false)
        .with_aim(Aim::Unit)
        .with_at_an_enemy(true)
        .with_targets(crate::TargetFilter::of(
            &[
                dotaoss_proto::UnitKind::CreepMelee,
                dotaoss_proto::UnitKind::CreepFlagbearer,
                dotaoss_proto::UnitKind::CreepRanged,
                dotaoss_proto::UnitKind::CreepSiege,
                dotaoss_proto::UnitKind::CreepNeutral,
            ],
            false,
        )),
    HUNTER_IN_THE_NIGHT.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, HUNTER_IN_THE_NIGHT, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, NIGHT_STALKER_VOID).with_stat(stats::void),
    effect!(buff, CRIPPLING_FEAR_AURA),
    effect!(debuff, CRIPPLING_FEAR),
    effect!(buff, DARK_ASCENSION).with_stat(stats::dark_ascension),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
