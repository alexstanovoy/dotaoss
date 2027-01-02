pub const PHOENIX: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_PHOENIX, 633);
/// Phoenix's Supernova Sun egg (`npc_dota_phoenix_sun`), destroyed only by hero attacks.
pub const PHOENIX_SUN_UNIT: UnitDef = crate::unit_data::PHOENIX_SUN_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(
        data::PHOENIX_SUPERNOVA_V.max_hero_attacks.first().int() * crate::QUARTERS_A_PIP,
    )
    .with_hit_count(Some(HitCount::pips(false)))
    .with_takes_orders(false);
pub const ICARUS_DIVE: AbilityDef = ability_from_data(
    AbilityId::ICARUS_DIVE,
    &data::PHOENIX_ICARUS_DIVE,
);
pub const FIRE_SPIRITS: AbilityDef = ability_from_data(
    AbilityId::FIRE_SPIRITS,
    &data::PHOENIX_FIRE_SPIRITS,
);
pub const SUN_RAY: AbilityDef = ability_from_data(
    AbilityId::SUN_RAY,
    &data::PHOENIX_SUN_RAY,
);
pub const SUN_RAY_TOGGLE_MOVE: AbilityDef = ability_from_data(
        AbilityId::SUN_RAY_TOGGLE_MOVE,
        &data::PHOENIX_SUN_RAY_TOGGLE_MOVE,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const SUPERNOVA: AbilityDef = ability_from_data(
        AbilityId::SUPERNOVA,
        &data::PHOENIX_SUPERNOVA,
    )
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const LAUNCH_FIRE_SPIRIT: AbilityDef = ability_from_data(
        AbilityId::LAUNCH_FIRE_SPIRIT,
        &data::PHOENIX_LAUNCH_FIRE_SPIRIT,
    )
    .with_hidden(false);
pub const ICARUS_DIVE_STOP: AbilityDef = ability_from_data(
        AbilityId::ICARUS_DIVE_STOP,
        &data::PHOENIX_ICARUS_DIVE_STOP,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const SUN_RAY_STOP: AbilityDef = ability_from_data(
        AbilityId::SUN_RAY_STOP,
        &data::PHOENIX_SUN_RAY_STOP,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const DYING_LIGHT: AbilityDef = ability_from_data(
    AbilityId::DYING_LIGHT,
    &data::PHOENIX_DYING_LIGHT,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PHOENIX,
    key: "npc_dota_hero_phoenix",
    unit: &PHOENIX,
    abilities: &[
        AbilityId::ICARUS_DIVE,
        AbilityId::FIRE_SPIRITS,
        AbilityId::SUN_RAY,
        AbilityId::SUN_RAY_TOGGLE_MOVE,
        AbilityId::SUPERNOVA,
        AbilityId::DYING_LIGHT,
    ],
    innate: Some(AbilityId::DYING_LIGHT),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::ICARUS_DIVE.0, "modifier_phoenix_icarus_dive", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::FLYING_MOVEMENT.union(crate::State::PHASED),
            ),),
    dispellable_debuff(EffectId::ICARUS_DIVE_BURN.0, "modifier_phoenix_icarus_dive_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::icarus_dive_burn),
    buff(EffectId::FIRE_SPIRIT_COUNT.0, "modifier_phoenix_fire_spirit_count", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::FIRE_SPIRIT_BURN.0, "modifier_phoenix_fire_spirit_burn", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::fire_spirit_burn),
    buff(EffectId::SUN_RAY.0, "modifier_phoenix_sun_ray", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::DISARMED
                    .union(crate::State::FLYING_MOVEMENT)
                    .union(crate::State::PHASED),
            ),),
    debuff(EffectId::DYING_LIGHT_DEBUFF.0, "modifier_phoenix_dying_light_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::SUPERNOVA_HIDING.0, "modifier_phoenix_supernova_hiding", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::PHASED
                    .union(crate::State::MUTED)
                    .union(crate::State::ROOTED)
                    .union(crate::State::DISARMED),
            ),),
    buff(EffectId::PHOENIX_SUN.0, "modifier_phoenix_sun", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::PHOENIX_SUN_DEBUFF.0, "modifier_phoenix_sun_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ICARUS_DIVE,
        FIRE_SPIRITS,
        SUN_RAY,
        SUN_RAY_TOGGLE_MOVE,
        SUPERNOVA,
        ICARUS_DIVE_STOP,
        LAUNCH_FIRE_SPIRIT,
        SUN_RAY_STOP,
        DYING_LIGHT,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_PHOENIX,
    ability_data: data::ABILITY_ROWS,
};
