unit!(840);

abilities!(
    SHOCKWAVE,
    EMPOWER,
    SKEWER,
    HORN_TOSS.with_scepter(true).with_hidden(false),
    REVERSE_POLARITY,
    SOLID_CORE,
);

pub const ABILITIES: &[AbilityDef] = &[
    SHOCKWAVE,
    EMPOWER,
    SKEWER,
    HORN_TOSS,
    REVERSE_POLARITY,
    SOLID_CORE,
];

pub const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, MAGNATAUR_SHOCKWAVE),
    effect!(dispellable_debuff, MAGNATAUR_SHOCKWAVE_PULL),
    effect!(fleeting, MAGNATAUR_EMPOWER),
    effect!(debuff, MAGNATAUR_SKEWER_IMPACT),
    effect!(dispellable_debuff, MAGNATAUR_SKEWER_SLOW),
    effect!(strong_debuff, MAGNATAUR_HORN_TOSS),
    effect!(dispellable_debuff, MAGNATAUR_HORN_TOSS_SLOW),
    EffectDef {
        strong_dispellable: true,
        ..effect!(debuff, MAGNATAUR_RP_STUN)
    },
    effect!(buff, MAGNATAUR_RP_STATS).with_stack_policy(crate::StackPolicy::Multiple),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        SHOCKWAVE,
        EMPOWER,
        SKEWER,
        HORN_TOSS,
        REVERSE_POLARITY,
        SOLID_CORE
    ],
    SOLID_CORE,
    None,
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
