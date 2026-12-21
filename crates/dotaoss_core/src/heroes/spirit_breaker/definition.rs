const CHARGE_OF_DARKNESS_GLOBAL_RANGE: i32 = 25_000;

pub const SPIRIT_BREAKER: crate::UnitDef =
    unit_from_hero_data(&data::NPC_DOTA_HERO_SPIRIT_BREAKER, 600);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, BULL_RUSH, None,);

abilities!(
    imported,
    CHARGE_OF_DARKNESS
        .with_range(CHARGE_OF_DARKNESS_GLOBAL_RANGE)
        .with_block(BlockTiming::Cast),
    BULLDOZE.with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    PLANAR_POCKET
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_block(BlockTiming::Cast)
        .with_shard(true),
    BULL_RUSH.with_hidden(false),
    NETHER_STRIKE.with_block(BlockTiming::Cast),
);

pub const ABILITIES: &[AbilityDef] = &[
    CHARGE_OF_DARKNESS,
    BULLDOZE,
    GREATER_BASH,
    PLANAR_POCKET,
    BULL_RUSH,
    NETHER_STRIKE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(buff, CHARGE_OF_DARKNESS)
        .with_stat(stats::charge_of_darkness)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
    EffectDef {
        audience: crate::EffectAudience::CasterSide,
        ..effect!(buff, CHARGE_OF_DARKNESS_TARGET)
    },
    effect!(fleeting, BULLDOZE).with_stat(stats::bulldoze),
    effect!(fleeting, BULLDOZE_BARRIER),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, GREATER_BASH_KNOCKBACK)
    }
    .with_states(crate::StateRow::always(crate::State::STUNNED)),
    effect!(fleeting, GREATER_BASH_SPEED).with_stat(stats::greater_bash_speed),
    EffectDef {
        strong_dispellable: true,
        ..effect!(buff, PLANAR_POCKET).with_stat(stats::planar_pocket)
    },
    EffectDef {
        strong_dispellable: true,
        ..effect!(buff, PLANAR_POCKET_AURA)
    },
    effect!(fleeting, BULL_RUSH).with_stat(stats::bull_rush),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
