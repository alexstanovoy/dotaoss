unit!(300);

abilities!(SEARING_CHAINS, SLEIGHT_OF_FIST, FLAME_GUARD);

pub const ACTIVATE_FIRE_REMNANT: AbilityDef = AbilityDef {
    range: 0,
    ..ability_from_data(
        AbilityId::ACTIVATE_FIRE_REMNANT,
        &data::EMBER_SPIRIT_ACTIVATE_FIRE_REMNANT,
    )
    .with_hidden(false)
};

abilities!(IMMOLATION, FIRE_REMNANT);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::SEARING_CHAINS,
    AbilityId::SLEIGHT_OF_FIST,
    AbilityId::FLAME_GUARD,
    AbilityId::ACTIVATE_FIRE_REMNANT,
    AbilityId::IMMOLATION,
    AbilityId::FIRE_REMNANT,
];

const ABILITIES: &[AbilityDef] = &[
    SEARING_CHAINS,
    SLEIGHT_OF_FIST,
    FLAME_GUARD,
    ACTIVATE_FIRE_REMNANT,
    IMMOLATION,
    FIRE_REMNANT,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, SEARING_CHAINS)
        .with_states(crate::StateRow::always(crate::State::ROOTED)),
    effect!(buff, SLEIGHT_OF_FIST_CASTER).with_states(crate::StateRow::always(
        crate::State::INVULNERABLE
            .union(crate::State::PHASED)
            .union(crate::State::DISARMED),
    )),
    EffectDef {
        dispellable: true,
        ..effect!(buff, FLAME_GUARD)
    },
    effect!(buff, FIRE_REMNANT_DASH).with_states(crate::StateRow::always(
        crate::State::INVULNERABLE.union(crate::State::PHASED),
    )),
    effect!(debuff, IMMOLATION_DEBUFF),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, IMMOLATION, None),
    ABILITIES,
    EFFECTS
);
