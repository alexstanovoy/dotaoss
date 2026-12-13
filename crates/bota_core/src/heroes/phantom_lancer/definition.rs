use crate::{State, StateRow};

unit!(500);

abilities!(
    imported,
    SPIRIT_LANCE
        .with_block(BlockTiming::Impact)
        .with_cast_range(CastRange::Levels(
            data::PHANTOM_LANCER_SPIRIT_LANCE.cast_range,
        )),
    DOPPELGANGER.with_cast_range(CastRange::Value(
        &data::PHANTOM_LANCER_DOPPELWALK_V.ability_cast_range
    ),),
    PHANTOM_RUSH.with_cast_range(CastRange::Value(
        &data::PHANTOM_LANCER_PHANTOM_EDGE_V.max_distance
    ),),
    ILLUSORY_ARMAMENTS.with_granted_at(1),
    JUXTAPOSE.with_passive(false).with_aim(Aim::Own),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        SPIRIT_LANCE,
        DOPPELGANGER,
        PHANTOM_RUSH,
        JUXTAPOSE,
        ILLUSORY_ARMAMENTS
    ],
    ILLUSORY_ARMAMENTS,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, SPIRIT_LANCE_SLOW).with_stat(stats::spirit_lance_slow),
    effect!(buff, DOPPELGANGER_PHASE).with_states(StateRow::always(
        State::STUNNED
            .union(State::ETHEREAL)
            .union(State::INVULNERABLE)
            .union(State::PHASED)
            .union(State::OUT_OF_GAME)
            .union(State::HIDDEN_BODY)
            .union(State::CONCEALED)
            .union(State::TRUESIGHT_IMMUNE),
    )),
    effect!(fleeting, PHANTOM_RUSH_BOOST)
        .with_stat(stats::phantom_rush_boost)
        .with_states(StateRow::always(State::PHASED)),
    effect!(fleeting, JUXTAPOSE_INVIS)
        .with_stat(stats::juxtapose_invis)
        .with_states(StateRow::always(State::INVISIBLE.union(State::PHASED))),
    effect!(buff, ILLUSORY_ARMAMENTS_BUFF),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
