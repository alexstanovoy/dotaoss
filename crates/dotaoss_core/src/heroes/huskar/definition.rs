data_refs!(
    INNER_FIRE_DATA = HUSKAR_INNER_FIRE,
    BURNING_SPEAR_DATA = HUSKAR_BURNING_SPEAR,
    BERSERKERS_BLOOD_DATA = HUSKAR_BERSERKERS_BLOOD,
    BLOOD_MAGIC_DATA = HUSKAR_BLOOD_MAGIC,
    LIFE_BREAK_DATA = HUSKAR_LIFE_BREAK,
);

unit!(500);

abilities!(INNER_FIRE, BURNING_SPEAR.with_attack_windup(),);

pub const BERSERKERS_BLOOD: AbilityDef = AbilityDef {
    passive: false,
    aim: Aim::Own,
    ..ability_from_data(AbilityId::BERSERKERS_BLOOD, &data::HUSKAR_BERSERKERS_BLOOD)
};

abilities!(LIFE_BREAK.with_block(crate::BlockTiming::Impact), BLOOD_MAGIC);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::INNER_FIRE,
    AbilityId::BURNING_SPEAR,
    AbilityId::BERSERKERS_BLOOD,
    AbilityId::LIFE_BREAK,
    AbilityId::BLOOD_MAGIC,
];

const ABILITIES: &[AbilityDef] = &[
    INNER_FIRE,
    BURNING_SPEAR,
    BERSERKERS_BLOOD,
    LIFE_BREAK,
    BLOOD_MAGIC,
];

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, HUSKAR_INNER_FIRE_DISARM)
        .with_states(crate::StateRow::always(crate::State::SILENCED)),
    effect!(debuff, HUSKAR_BURNING_SPEAR),
    effect!(buff, HUSKAR_BERSERKERS_BLOOD_SHARD),
    effect!(buff, HUSKAR_LIFE_BREAK_CHARGE)
        .with_stat(stats::life_break_charge)
        .with_states(crate::StateRow::always(
            crate::State::DEBUFF_IMMUNE
                .union(crate::State::MAGIC_IMMUNE)
                .union(crate::State::DISARMED)
                .union(crate::State::PHASED),
        )),
    effect!(dispellable_debuff, HUSKAR_LIFE_BREAK_SLOW).with_stat(stats::life_break_slow),
    effect!(debuff, HUSKAR_LIFE_BREAK_TAUNT).with_immunity(crate::ImmunityPolicy::Pierces)
        .with_states(crate::StateRow::always(crate::State::TAUNTED)),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, BLOOD_MAGIC, None),
    ABILITIES,
    EFFECTS
);
