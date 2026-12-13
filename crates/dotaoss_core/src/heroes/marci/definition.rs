unit!(500);

abilities!(
    imported,
    // Both motions take heroes and creeps, excluding couriers.
    MARCI_DISPOSE
        .with_targets(MARCI_REBOUND.targets)
        .with_at_an_enemy(false)
        .with_block(BlockTiming::Cast),
    MARCI_REBOUND
        .with_aim(dotaoss_proto::Aim::Vector)
        .with_at_an_enemy(false)
        .with_behavior_flags(crate::Behavior::ALT_CASTABLE)
        .with_cast_range(CastRange::Value(
            &data::MARCI_COMPANION_RUN_V.ability_cast_range,
        )),
    // Dota 7.42a build 6997: the native filter refuses allied illusions.
    MARCI_BODYGUARD
        .with_at_an_enemy(false)
        .with_target_flags(crate::TargetFlags::NOT_ILLUSIONS),
    MARCI_SPECIAL_DELIVERY.with_max_level(1).with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(registry, imported, MARCI_SPECIAL_DELIVERY, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(debuff, MARCI_DISPOSE_MOTION),
    effect!(dispellable_debuff, MARCI_DISPOSE_SLOW).with_stat(stats::dispose_slow),
    effect!(fleeting, MARCI_REBOUND_SPEED).with_stat(stats::rebound_speed),
    effect!(fleeting, MARCI_BODYGUARDED).with_stat(stats::bodyguarded),
    EffectDef {
        per_source: true,
        ..effect!(fleeting, MARCI_BODYGUARD_BARRIER)
    },
    effect!(buff, MARCI_UNLEASH).with_stat(stats::unleash),
    effect!(buff, MARCI_UNLEASH_FLURRY).with_stat(stats::unleash_flurry),
    effect!(buff, MARCI_UNLEASH_FLURRY_CD),
    effect!(dispellable_debuff, MARCI_UNLEASH_PULSE_DEBUFF).with_stat(stats::unleash_pulse_debuff),
    effect!(dispellable_debuff, MARCI_UNLEASH_PULSE_SILENCE)
        .with_states(crate::StateRow::always(crate::State::SILENCED)),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
