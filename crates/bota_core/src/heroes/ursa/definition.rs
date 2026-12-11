unit!(300);

abilities!(imported,);

pub const ABILITIES: &[AbilityDef] = &[EARTHSHOCK, OVERPOWER, FURY_SWIPES, MAUL, URSA_ENRAGE];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, EARTHSHOCK_SLOW).with_stat(stats::earthshock_slow),
    effect!(buff, EARTHSHOCK_MOVE),
    effect!(fleeting, OVERPOWER).with_stat(stats::overpower),
    effect!(debuff, FURY_SWIPES),
    effect!(buff, URSA_ENRAGE).with_stat(stats::enrage),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, MAUL, None);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
