unit!(450);

const fn wolf_unit(base: UnitDef, level: usize) -> UnitDef {
    base.with_kind(UnitKind::CreepNeutral)
        .with_attack_time(data::LYCAN_SUMMON_WOLVES_V.wolf_bat.at(level).secs().0)
        .with_attack_backswing(640)
}

pub const LYCAN_WOLF_UNITS: [UnitDef; 4] = [
    wolf_unit(crate::unit_data::LYCAN_WOLF_1_DEF, 0),
    wolf_unit(crate::unit_data::LYCAN_WOLF_2_DEF, 1),
    wolf_unit(crate::unit_data::LYCAN_WOLF_3_DEF, 2),
    wolf_unit(crate::unit_data::LYCAN_WOLF_4_DEF, 3),
];

abilities!(
    SUMMON_WOLVES,
    HOWL,
    FERAL_IMPULSE,
    WOLF_BITE.with_scepter(true).with_hidden(false),
    PACK_HUNTER.with_granted_at(1),
    SHAPESHIFT,
);

const HIGHTAIL: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_HIGHTAIL,
    &data::LYCAN_SUMMON_WOLVES_HIGHTAIL,
);
const CRIPPLE: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_CRIPPLE,
    &data::LYCAN_SUMMON_WOLVES_CRITICAL_STRIKE,
);
const WOLF_INVISIBILITY: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_INVISIBILITY,
    &data::LYCAN_SUMMON_WOLVES_INVISIBILITY,
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        SUMMON_WOLVES,
        HOWL,
        FERAL_IMPULSE,
        WOLF_BITE,
        PACK_HUNTER,
        SHAPESHIFT
    ],
    PACK_HUNTER,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, PACK_HUNTER_MARKED).with_immunity(crate::ImmunityPolicy::Pierces),
    effect!(buff, LYCAN_WOLF),
    effect!(buff, LYCAN_WOLF_INVIS).with_states(crate::StateRow::always(crate::State::INVISIBLE)),
    effect!(dispellable_debuff, HOWL).with_stat(stats::howl),
    effect!(buff, FERAL_IMPULSE).with_stat(stats::feral_impulse),
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(buff, SHAPESHIFT)
    },
    effect!(buff, SHAPESHIFT_SPEED),
    EffectDef {
        inherited_by_illusions: true,
        ..effect!(buff, WOLF_BITE)
    },
    effect!(buff, LYCAN_WOLF_HIGHTAIL)
        .with_stat(stats::wolf_hightail)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(dispellable_debuff, LYCAN_WOLF_CRIPPLE)
        .with_stack_policy(crate::StackPolicy::Multiple)
        .with_stat(stats::wolf_cripple),
    effect!(hidden, SHAPESHIFT_TRANSFORM)
        .with_states(crate::StateRow::always(crate::State::STUNNED)),
];

hero_entry!(
    HERO_DEF,
    &[
        SUMMON_WOLVES,
        HOWL,
        FERAL_IMPULSE,
        WOLF_BITE,
        PACK_HUNTER,
        SHAPESHIFT,
        HIGHTAIL,
        CRIPPLE,
        WOLF_INVISIBILITY,
    ],
    EFFECTS,
);
