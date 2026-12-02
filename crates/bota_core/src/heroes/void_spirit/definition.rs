unit!(650);

pub const AETHER_REMNANT: AbilityDef = AbilityDef {
    aim: bota_proto::Aim::Vector,
    ..ability_from_data(AbilityId::AETHER_REMNANT, &data::VOID_SPIRIT_AETHER_REMNANT).with_aim(bota_proto::Aim::Vector)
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
    effect!(dispellable_debuff, AETHER_REMNANT_PULL),
    effect!(buff, DISSIMILATE_PHASE),
    effect!(dispellable_debuff, DISSIMILATE_ROOT),
    EffectDef {
        dispellable: true,
        ..effect!(buff, RESONANT_PULSE_BARRIER)
    },
    effect!(dispellable_debuff, RESONANT_PULSE_SILENCE),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..effect!(dispellable_debuff, ASTRAL_STEP_DEBUFF)
    },
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, INTRINSIC_EDGE, None),
    ABILITIES,
    EFFECTS
);
