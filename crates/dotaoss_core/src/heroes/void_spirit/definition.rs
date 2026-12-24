use crate::{State, StateRow};

unit!(650);

pub const AETHER_REMNANT: AbilityDef = AbilityDef {
    aim: dotaoss_proto::Aim::Vector,
    ..ability_from_data(AbilityId::AETHER_REMNANT, &data::VOID_SPIRIT_AETHER_REMNANT).with_aim(dotaoss_proto::Aim::Vector)
};

abilities!(DISSIMILATE, RESONANT_PULSE, ASTRAL_STEP, INTRINSIC_EDGE);

/// Hidden innate (`INTRINSIC_EDGE`) sits at the tail so shown slot indices stay contiguous.
const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::AETHER_REMNANT,
    AbilityId::DISSIMILATE,
    AbilityId::RESONANT_PULSE,
    AbilityId::ASTRAL_STEP,
    AbilityId::INTRINSIC_EDGE,
];

const ABILITIES: &[AbilityDef] = &[
    AETHER_REMNANT,
    DISSIMILATE,
    RESONANT_PULSE,
    ASTRAL_STEP,
    INTRINSIC_EDGE,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, AETHER_REMNANT_PULL).with_states(StateRow::always(State::SILENCED)),
    effect!(buff, DISSIMILATE_PHASE).with_states(StateRow::always(
        State::SILENCED
            .union(State::MUTED)
            .union(State::ROOTED)
            .union(State::DISARMED)
            .union(State::INVULNERABLE)
            .union(State::OUT_OF_GAME)
            .union(State::HIDDEN_BODY)
            .union(State::CONCEALED)
            .union(State::TRUESIGHT_IMMUNE),
    )),
    // Nothing lays it: the root is Dota's own `modifier_rooted`.
    effect!(dispellable_debuff, DISSIMILATE_ROOT).with_states(StateRow::always(State::ROOTED)),
    EffectDef {
        dispellable: true,
        ..effect!(buff, RESONANT_PULSE_BARRIER)
    },
    effect!(dispellable_debuff, RESONANT_PULSE_SILENCE)
        .with_states(StateRow::always(State::SILENCED)),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..effect!(dispellable_debuff, ASTRAL_STEP_DEBUFF).with_stat(stats::astral_step_debuff)
    },
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, INTRINSIC_EDGE, None),
    ABILITIES,
    EFFECTS
);
