unit!(500);

abilities!(
    imported,
    ESCAPE_ACT.with_targets(TargetFilter::of(&[UnitKind::Hero], true)),
    EMPTY_SOUVENIR.with_hidden(false).with_granted_at(1),
    SPOTLIGHT.with_shard(true).with_hidden(false),
    WHEEL_OF_WONDER.with_cast_range(CastRange::Value(
        &data::RINGMASTER_WHEEL_V.ability_cast_range
    ),),
    TAME_THE_BEASTS_CRACK
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
    FUNHOUSE_MIRROR.with_hidden(false).with_granted_at(1),
    STRONGMAN_TONIC
        .with_hidden(false)
        .with_granted_at(1)
        .with_targets(TargetFilter::of(&[UnitKind::Hero], true)),
    WHOOPEE_CUSHION.with_hidden(false).with_granted_at(1),
    SUMMON_UNICYCLE.with_hidden(false).with_granted_at(1),
);

pub const ABILITIES: &[AbilityDef] = &[
    TAME_THE_BEASTS,
    ESCAPE_ACT,
    IMPALEMENT_ARTS,
    EMPTY_SOUVENIR,
    SPOTLIGHT,
    WHEEL_OF_WONDER,
    TAME_THE_BEASTS_CRACK,
    DARK_CARNIVAL_SOUVENIRS,
    FUNHOUSE_MIRROR,
    STRONGMAN_TONIC,
    WHOOPEE_CUSHION,
    SUMMON_UNICYCLE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, RINGMASTER_WHIP_FEAR).with_states(crate::StateRow::always(
        crate::State::FEARED.union(crate::State::PHASED),
    )),
    effect!(buff, RINGMASTER_WHIP_CHANNEL)
        .with_stat(stats::whip_channel)
        .with_states(crate::StateRow::always(
            crate::State::DEBUFF_IMMUNE.union(crate::State::MAGIC_IMMUNE),
        )),
    effect!(fleeting, RINGMASTER_ESCAPE_ACT)
        .with_stat(stats::escape_act)
        .with_states(crate::StateRow::always(
            crate::State::PHASED
                .union(crate::State::SILENCED)
                .union(crate::State::MUTED)
                .union(crate::State::DISARMED),
        )),
    effect!(dispellable_debuff, RINGMASTER_IMPALEMENT_BLEED),
    effect!(dispellable_debuff, RINGMASTER_IMPALEMENT_SLOW).with_stat(stats::impalement_slow),
    effect!(debuff, RINGMASTER_SPOTLIGHT_DEBUFF).with_stat(stats::spotlight_debuff),
    effect!(debuff, RINGMASTER_WHEEL_MESMERIZE).with_states(crate::StateRow::always(
        crate::State::SILENCED
            .union(crate::State::MUTED)
            .union(crate::State::DISARMED)
            .union(crate::State::PHASED),
    )),
    effect!(debuff, RINGMASTER_WHEEL_SLOW).with_stat(stats::wheel_slow),
    effect!(fleeting, RINGMASTER_STRONGMAN_TONIC).with_stat(stats::strongman_tonic),
    effect!(debuff, RINGMASTER_WHOOPEE_CUSHION_SLOW).with_stat(stats::whoopee_cushion_slow),
    effect!(buff, RINGMASTER_UNICYCLE),
    effect!(gathered, RINGMASTER_SOUVENIR_CHARGES),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        TAME_THE_BEASTS,
        ESCAPE_ACT,
        IMPALEMENT_ARTS,
        EMPTY_SOUVENIR,
        SPOTLIGHT,
        WHEEL_OF_WONDER,
        TAME_THE_BEASTS_CRACK,
        DARK_CARNIVAL_SOUVENIRS,
    ],
    DARK_CARNIVAL_SOUVENIRS,
    None
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
