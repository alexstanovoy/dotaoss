unit!(500);

abilities!(
    imported,
    MARCI_DISPOSE
        .with_at_an_enemy(false)
        .with_block(BlockTiming::Cast),
    MARCI_REBOUND
        .with_aim(bota_proto::Aim::Vector)
        .with_at_an_enemy(false)
        .with_targets(TargetFilter::ANY)
        .with_behavior_flags(crate::Behavior::ALT_CASTABLE)
        .with_cast_range(CastRange::Value(
            &data::MARCI_COMPANION_RUN_V.ability_cast_range,
        )),
    MARCI_BODYGUARD.with_at_an_enemy(false),
    MARCI_SPECIAL_DELIVERY.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, MARCI_SPECIAL_DELIVERY, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(debuff, MARCI_DISPOSE_MOTION),
    effect!(dispellable_debuff, MARCI_DISPOSE_SLOW),
    effect!(fleeting, MARCI_REBOUND_SPEED),
    effect!(fleeting, MARCI_BODYGUARDED),
    EffectDef {
        per_source: true,
        ..effect!(fleeting, MARCI_BODYGUARD_BARRIER)
    },
    effect!(buff, MARCI_UNLEASH),
    effect!(buff, MARCI_UNLEASH_FLURRY),
    effect!(buff, MARCI_UNLEASH_FLURRY_CD),
    effect!(dispellable_debuff, MARCI_UNLEASH_PULSE_DEBUFF),
    effect!(dispellable_debuff, MARCI_UNLEASH_PULSE_SILENCE),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
