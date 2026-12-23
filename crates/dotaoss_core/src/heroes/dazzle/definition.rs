use crate::{State, StateRow};

unit!(300);

/// Immobile, non-attacking physical body left behind while Dazzle is in Nothl Projection.
pub const NOTHL_PROJECTION_BODY_UNIT: UnitDef = DAZZLE
    .with_move_speed(0)
    .with_attack_range(0)
    .with_damage(0, 0)
    .with_hp_regen(dotaoss_proto::Fixed::ZERO);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, INNATE_WEAVE, None);

abilities!(
    imported,
    POISON_TOUCH
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::EddaLevels(data::DAZZLE_POISON_TOUCH.cast_range)),
    SHALLOW_GRAVE.with_targets(TargetFilter::of(&[UnitKind::Hero], true)),
    SHADOW_WAVE
        .with_block(BlockTiming::Impact)
        .with_targets(TargetFilter::HEROES_AND_BASIC)
        .with_cast_range(CastRange::Value(
            &data::DAZZLE_SHADOW_WAVE_V.ability_cast_range,
        )),
    THROUGH_THE_REALM
        .with_hidden(false)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
        .with_cast_while_stunned(true)
        .with_shard(true),
    INNATE_WEAVE,
    NOTHL_PROJECTION.with_cast_range(CastRange::Value(
        &data::DAZZLE_NOTHL_PROJECTION_V.ability_cast_range
    ),),
    NOTHL_PROJECTION_END
        .with_hidden(false)
        .with_bar(crate::BarRule::WhileEffect(
            dotaoss_proto::EffectId::NOTHL_PROJECTION_SOUL,
        ))
        .with_ultimate(true)
        .with_behavior_flags(crate::Behavior::IMMEDIATE)
        .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL),
);

pub const ABILITIES: &[AbilityDef] = &[
    POISON_TOUCH,
    SHALLOW_GRAVE,
    SHADOW_WAVE,
    THROUGH_THE_REALM,
    INNATE_WEAVE,
    NOTHL_PROJECTION,
    NOTHL_PROJECTION_END,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, POISON_TOUCH)
        .with_stat(stats::poison_touch)
        .with_tick_schedule(crate::TickSchedule::ImmediateAndFinal)
        .with_fixed_duration(),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, POISON_TOUCH_HEX)
    },
    effect!(buff, SHALLOW_GRAVE).with_stat(stats::shallow_grave),
    effect!(debuff, INNATE_WEAVE_ARMOR).with_stat(stats::innate_weave_armor),
    effect!(buff, NOTHL_PROJECTION_SOUL)
        .with_states(StateRow::always(State::INVULNERABLE.union(State::PHASED))),
    effect!(buff, NOTHL_PROJECTION_BODY).with_states(StateRow::always(
        State::STUNNED
            .union(State::SILENCED)
            .union(State::DISARMED)
            .union(State::MUTED),
    )),
];

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
