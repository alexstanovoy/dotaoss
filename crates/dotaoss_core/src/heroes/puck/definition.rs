use crate::{State, StateRow};

unit!(550);

abilities!(
    imported,
    ILLUSORY_ORB.with_aim(dotaoss_proto::Aim::Vector).with_behavior_flags(crate::Behavior::POINT),
    ETHEREAL_JAUNT.with_hidden(false),
    PUCKISH.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        ILLUSORY_ORB,
        WANING_RIFT,
        PHASE_SHIFT,
        ETHEREAL_JAUNT,
        DREAM_COIL,
        PUCKISH
    ],
    PUCKISH,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, PHASE_SHIFT).with_states(StateRow::always(
        State::INVULNERABLE
            .union(State::OUT_OF_GAME)
            .union(State::HIDDEN_BODY)
            .union(State::CONCEALED)
            .union(State::TRUESIGHT_IMMUNE),
    )),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        resist: crate::Resist::Fixed,
        ..effect!(debuff, DREAM_COIL).with_states(StateRow::always(State::LEASHED))
    },
    effect!(debuff, DREAM_COIL_BREAK_STUN).with_states(StateRow::always(State::STUNNED)),
];

hero_entry!(
    HERO_DEF,
    &[
        ILLUSORY_ORB,
        WANING_RIFT,
        PHASE_SHIFT,
        ETHEREAL_JAUNT,
        DREAM_COIL,
        PUCKISH
    ],
    EFFECTS,
);
