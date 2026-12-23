unit!(400);

pub const TOSS_TARGETS: TargetFilter = TargetFilter::of(
    &[
        dotaoss_proto::UnitKind::Hero,
        dotaoss_proto::UnitKind::CreepMelee,
        dotaoss_proto::UnitKind::CreepFlagbearer,
        dotaoss_proto::UnitKind::CreepRanged,
        dotaoss_proto::UnitKind::CreepSiege,
        dotaoss_proto::UnitKind::CreepNeutral,
    ],
    true,
);

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        TINY_AVALANCHE,
        TINY_TOSS,
        TINY_TREE_GRAB,
        TINY_TOSS_TREE,
        TINY_TREE_CHANNEL,
        TINY_GROW,
        TINY_INSURMOUNTABLE,
    ],
    TINY_INSURMOUNTABLE,
    None
);

abilities!(
    TINY_AVALANCHE.with_cast_range(CastRange::Value(&data::TINY_AVALANCHE_V.ability_cast_range)),
    TINY_TOSS
        .with_aim(Aim::Unit)
        .with_at_an_enemy(false)
        .with_reflect(crate::ReflectPolicy::Ignore)
        .with_targets(TOSS_TARGETS)
        .with_cast_range(CastRange::Levels(data::TINY_TOSS.cast_range)),
    TINY_TREE_GRAB
        .with_aim(Aim::Point)
        .with_behavior_flags(crate::Behavior::UNIT_TARGET)
        .with_at_an_enemy(false),
    TINY_TOSS_TREE
        .with_hidden(false)
        .with_aim(Aim::Point)
        .with_behavior_flags(crate::Behavior::UNIT_TARGET),
    TINY_TREE_CHANNEL.with_scepter(true).with_hidden(false),
    TINY_GROW,
    TINY_INSURMOUNTABLE.with_hidden(false),
);

pub const ABILITIES: &[AbilityDef] = &[
    TINY_AVALANCHE,
    TINY_TOSS,
    TINY_TREE_GRAB,
    TINY_TOSS_TREE,
    TINY_TREE_CHANNEL,
    TINY_GROW,
    TINY_INSURMOUNTABLE,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        resist: crate::Resist::Fixed,
        ..effect!(debuff, TINY_AVALANCHE_STUN)
            .with_states(crate::StateRow::always(crate::State::STUNNED))
    },
    effect!(debuff, TINY_TOSS).with_states(crate::StateRow::always(
        crate::State::STUNNED
            .union(crate::State::PHASED)
            .union(crate::State::FLYING_MOVEMENT),
    )),
    effect!(buff, TINY_TREE_GRAB),
    effect!(dispellable_debuff, TINY_GROW_LAND_SLOW).with_stat(stats::grow_land_slow),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
