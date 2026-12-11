unit!(550);

abilities!(
    CATCHY_LICK
        .with_block(BlockTiming::Cast)
        .with_targets(TargetFilter::HEROES_AND_BASIC)
        .with_cast_range(CastRange::Value(
            &data::LARGO_CATCHY_LICK_V.ability_cast_range,
        )),
    FROGSTOMP,
    CROAK_OF_GENIUS.with_targets(TargetFilter::of(&[UnitKind::Hero], true)),
    AMPHIBIAN_RHAPSODY,
);

pub const SONG_FIGHT_SONG: AbilityDef = ability_from_data(
    AbilityId::LARGO_SONG_FIGHT_SONG,
    &data::LARGO_SONG_FIGHT_SONG,
)
.with_hidden(false)
.with_behavior_flags(crate::Behavior::IMMEDIATE);

pub const SONG_DOUBLE_TIME: AbilityDef = ability_from_data(
    AbilityId::LARGO_SONG_DOUBLE_TIME,
    &data::LARGO_SONG_DOUBLE_TIME,
)
.with_hidden(false)
.with_behavior_flags(crate::Behavior::IMMEDIATE);

pub const SONG_GOOD_VIBRATIONS: AbilityDef = ability_from_data(
    AbilityId::LARGO_SONG_GOOD_VIBRATIONS,
    &data::LARGO_SONG_GOOD_VIBRATIONS,
)
.with_hidden(false)
.with_behavior_flags(crate::Behavior::IMMEDIATE);

abilities!(ENCORE);

pub const ABILITIES: &[AbilityDef] = &[
    CATCHY_LICK,
    FROGSTOMP,
    CROAK_OF_GENIUS,
    AMPHIBIAN_RHAPSODY,
    SONG_FIGHT_SONG,
    SONG_DOUBLE_TIME,
    SONG_GOOD_VIBRATIONS,
    ENCORE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(fleeting, LARGO_CATCHY_LICK_BUFF).with_stat(stats::catchy_lick_buff),
    effect!(dispellable_debuff, LARGO_FROGSTOMP_SLOW).with_stat(stats::frogstomp_slow),
    effect!(fleeting, LARGO_CROAK_OF_GENIUS_BUFF),
    EffectDef {
        stack: crate::StackPolicy::Multiple,
        ..effect!(dispellable_debuff, LARGO_CROAK_OF_GENIUS_DEBUFF)
    },
    effect!(buff, LARGO_AMPHIBIAN_RHAPSODY),
    effect!(buff, LARGO_GROOVIN).with_stat(stats::groovin),
    effect!(buff, LARGO_GROOVIN_ALLY_ARMOR).with_stat(stats::groovin_ally_armor),
    effect!(fleeting, LARGO_FIGHT_SONG_BUFF).with_stat(stats::fight_song_buff),
    effect!(fleeting, LARGO_DOUBLE_TIME_BUFF).with_stat(stats::double_time_buff),
    effect!(fleeting, LARGO_DOUBLE_TIME_SLOWRES),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        CATCHY_LICK,
        FROGSTOMP,
        CROAK_OF_GENIUS,
        AMPHIBIAN_RHAPSODY,
        LARGO_SONG_FIGHT_SONG,
        LARGO_SONG_DOUBLE_TIME,
        LARGO_SONG_GOOD_VIBRATIONS,
        ENCORE,
    ],
    ENCORE,
    None
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
