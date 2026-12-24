data_refs!(
    D_DAGGER = PHANTOM_ASSASSIN_STIFLING_DAGGER,
    D_STRIKE = PHANTOM_ASSASSIN_PHANTOM_STRIKE,
    D_BLUR = PHANTOM_ASSASSIN_BLUR,
    D_FAN = PHANTOM_ASSASSIN_FAN_OF_KNIVES,
    D_IMMAT = PHANTOM_ASSASSIN_IMMATERIAL,
    D_COUP = PHANTOM_ASSASSIN_COUP_DE_GRACE,
);

pub const PHANTOM_ASSASSIN: UnitDef = unit_from_hero_data(&DATA, 700);

pub const STIFLING_DAGGER: AbilityDef = ability_from_data(AbilityId::STIFLING_DAGGER, D_DAGGER)
    .with_pierces(Pierces::Yes)
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::EddaLevels(D_DAGGER.cast_range));

pub const PHANTOM_STRIKE: AbilityDef = ability_from_data(AbilityId::PHANTOM_STRIKE, D_STRIKE)
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Value(
        &data::PHANTOM_ASSASSIN_PHANTOM_STRIKE_V.ability_cast_range,
    ));

pub const BLUR: AbilityDef = ability_from_data(AbilityId::BLUR, D_BLUR).with_range(0);

pub const FAN_OF_KNIVES: AbilityDef = ability_from_data(AbilityId::FAN_OF_KNIVES, D_FAN)
    .with_hidden(false)
    .with_scepter(true);

pub const IMMATERIAL: AbilityDef = ability_from_data(AbilityId::IMMATERIAL, D_IMMAT);

pub const COUP_DE_GRACE: AbilityDef = ability_from_data(AbilityId::COUP_DE_GRACE, D_COUP);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PHANTOM_ASSASSIN,
    key: DATA.key,
    unit: &PHANTOM_ASSASSIN,
    abilities: &[
        AbilityId::STIFLING_DAGGER,
        AbilityId::PHANTOM_STRIKE,
        AbilityId::IMMATERIAL,
        AbilityId::COUP_DE_GRACE,
        AbilityId::BLUR,
        AbilityId::FAN_OF_KNIVES,
    ],
    innate: Some(AbilityId::BLUR),
    talents: None,
};

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, STIFLING_DAGGER_SLOW)
        .with_immunity(crate::ImmunityPolicy::HeldOff)
        .with_stat(stats::stifling_dagger_slow),
    effect!(fleeting, PHANTOM_STRIKE).with_stat(stats::phantom_strike),
    effect!(buff, BLUR_ACTIVE).with_stat(stats::blur_active),
    effect!(buff, BLURRED),
    effect!(debuff, FAN_OF_KNIVES),
    effect!(buff, MARK_OF_DEATH),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        STIFLING_DAGGER,
        PHANTOM_STRIKE,
        BLUR,
        FAN_OF_KNIVES,
        IMMATERIAL,
        COUP_DE_GRACE,
    ],
    effects: EFFECTS,
    data: &DATA,
    ability_data: data::ABILITY_ROWS,
};
