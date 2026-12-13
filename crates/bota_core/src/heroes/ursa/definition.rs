unit!(300);

abilities!(imported,);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::EARTHSHOCK,
    AbilityId::OVERPOWER,
    AbilityId::FURY_SWIPES,
    AbilityId::URSA_ENRAGE,
    AbilityId::MAUL,
];

pub const ABILITIES: &[AbilityDef] = &[EARTHSHOCK, OVERPOWER, FURY_SWIPES, URSA_ENRAGE, MAUL];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, EARTHSHOCK_SLOW).with_stat(stats::earthshock_slow),
    effect!(buff, EARTHSHOCK_MOVE),
    effect!(fleeting, OVERPOWER).with_stat(stats::overpower),
    effect!(debuff, FURY_SWIPES),
    effect!(buff, URSA_ENRAGE).with_stat(stats::enrage),
];

pub const HERO_DEF: HeroDef = hero_def!(data, ABILITY_IDS, MAUL, None);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
