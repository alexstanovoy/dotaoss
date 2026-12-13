use crate::{State, StateRow};

unit!(540);

abilities!(
    NYX_IMPALE,
    MIND_FLARE.with_block(BlockTiming::Cast),
    SPIKED_CARAPACE,
    BURROW.with_scepter(true).with_hidden(false),
    UNBURROW
        .with_scepter(true)
        .with_hidden(false)
        .with_bar(crate::BarRule::InParentButton),
    VENDETTA,
    SCARAB_METABOLISM,
);

pub const ABILITIES: &[AbilityDef] = &[
    NYX_IMPALE,
    MIND_FLARE,
    SPIKED_CARAPACE,
    BURROW,
    UNBURROW,
    VENDETTA,
    SCARAB_METABOLISM,
];

pub const EFFECTS: &[EffectDef] = &[
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, NYX_IMPALE).with_states(StateRow::always(State::STUNNED))
    },
    effect!(buff, NYX_SPIKED_CARAPACE),
    effect!(buff, NYX_BURROW)
        .with_stat(stats::burrow)
        .with_states(StateRow::always(
            State::ROOTED.union(State::DISARMED).union(State::INVISIBLE),
        )),
    effect!(buff, NYX_VENDETTA)
        .with_stat(stats::vendetta)
        .with_states(StateRow::always(State::INVISIBLE.union(State::PHASED))),
    effect!(buff, NYX_VENDETTA_FAST).with_stat(stats::vendetta_fast),
    effect!(debuff, NYX_VENDETTA_BREAK).with_states(StateRow::always(State::BROKEN)),
    effect!(buff, NYX_SCARAB_METABOLISM),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        NYX_IMPALE,
        MIND_FLARE,
        SPIKED_CARAPACE,
        BURROW,
        UNBURROW,
        VENDETTA,
        SCARAB_METABOLISM
    ],
    SCARAB_METABOLISM,
    None,
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
