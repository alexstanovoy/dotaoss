unit!(300);

abilities!(imported, EARTHSHOCK.with_behavior_flags(crate::Behavior::ROOT_DISABLES),);

pub const ABILITIES: &[AbilityDef] = &[EARTHSHOCK, OVERPOWER, FURY_SWIPES, MAUL, URSA_ENRAGE];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, EARTHSHOCK_SLOW),
    effect!(buff, EARTHSHOCK_MOVE),
    effect!(fleeting, OVERPOWER),
    effect!(debuff, FURY_SWIPES),
    effect!(buff, URSA_ENRAGE),
];

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, MAUL, None);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
