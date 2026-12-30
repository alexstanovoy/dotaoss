pub const EARTH_SPIRIT: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_EARTH_SPIRIT,
    650,
);
/// How many times Magnetize beats in one `damage_interval`, each beat dealing its share of the
/// damage: every half second, though the script says one second (Dota 7.42a, build 7029).
pub const MAGNETIZE_BEATS_PER_INTERVAL: u32 = 2;
/// World units behind the enemy hero that stops a Rolling Boulder at which the roll ends. The
/// script has no value for it (Dota 7.42a, build 7029).
pub const ROLLING_BOULDER_PAST_HERO: i32 = 80;
/// World units from Earth Spirit at which Geomagnetic Grip lets go of a hero it pulls. The script has
/// no value for it (Dota 7.42a, build 7029).
pub const GEOMAGNETIC_GRIP_HERO_STOP: i32 = 120;
pub const BOULDER_SMASH: AbilityDef = ability_from_data(
        AbilityId::BOULDER_SMASH,
        &data::EARTH_SPIRIT_BOULDER_SMASH,
    )
    .with_aim(Aim::Point)
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_block(BlockTiming::Cast);
pub const ROLLING_BOULDER: AbilityDef = ability_from_data(
    AbilityId::ROLLING_BOULDER,
    &data::EARTH_SPIRIT_ROLLING_BOULDER,
);
pub const GEOMAGNETIC_GRIP: AbilityDef = ability_from_data(
        AbilityId::GEOMAGNETIC_GRIP,
        &data::EARTH_SPIRIT_GEOMAGNETIC_GRIP,
    )
    .with_aim(Aim::Point)
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_targets(TargetFilter::HEROES_AND_BASIC);
pub const STONE_CALLER: AbilityDef = ability_from_data(
        AbilityId::STONE_CALLER,
        &data::EARTH_SPIRIT_STONE_CALLER,
    )
    .with_granted_at(1);
pub const PETRIFY: AbilityDef = ability_from_data(
        AbilityId::PETRIFY,
        &data::EARTH_SPIRIT_PETRIFY,
    )
    .with_scepter(true)
    .with_hidden(false)
    .with_aim(Aim::Point)
    .with_behavior_flags(crate::Behavior::UNIT_TARGET)
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true))
    .with_block(BlockTiming::Cast);
pub const MAGNETIZE: AbilityDef = ability_from_data(
    AbilityId::MAGNETIZE,
    &data::EARTH_SPIRIT_MAGNETIZE,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::EARTH_SPIRIT,
    key: data::NPC_DOTA_HERO_EARTH_SPIRIT.key,
    unit: &EARTH_SPIRIT,
    abilities: &[
        AbilityId::BOULDER_SMASH,
        AbilityId::ROLLING_BOULDER,
        AbilityId::GEOMAGNETIC_GRIP,
        AbilityId::STONE_CALLER,
        AbilityId::PETRIFY,
        AbilityId::MAGNETIZE,
    ],
    innate: Some(AbilityId::STONE_CALLER),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::BOULDER_SMASH_SLOW.0, "modifier_earth_spirit_boulder_smash_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::boulder_smash_slow),
    buff(EffectId::ROLLING_BOULDER_CASTER.0, "modifier_earth_spirit_rolling_boulder_caster", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
    crate::State::ROOTED
        .union(crate::State::PHASED)
        .union(crate::State::DISARMED),
)),
    dispellable_debuff(EffectId::GEOMAGNETIC_GRIP_SILENCE.0, "modifier_earth_spirit_geomagnetic_grip_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::SILENCED)),
    buff(EffectId::STONE_CALLER_BUFF.0, "modifier_earth_spirit_stone_caller_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    EffectDef {
    dispellable: false,
    ..buff(EffectId::EARTH_SPIRIT_PETRIFIED.0, "modifier_earth_spirit_petrify", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(
                    crate::State::STUNNED
                        .union(crate::State::DISARMED)
                        .union(crate::State::ETHEREAL)
                        .union(crate::State::INVULNERABLE)
                        .union(crate::State::PHASED),
                ),),
    EffectDef {
    dispellable: false,
    ..dispellable_debuff(EffectId::EARTH_SPIRIT_PETRIFIED_ENEMY.0, "modifier_earth_spirit_petrify_enemy", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(
                    crate::State::STUNNED
                        .union(crate::State::DISARMED)
                        .union(crate::State::ETHEREAL)
                        .union(crate::State::INVULNERABLE)
                        .union(crate::State::PHASED),
                ),),
    dispellable_debuff(EffectId::EARTH_SPIRIT_MAGNETIZE.0, "modifier_earth_spirit_magnetize", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::EARTH_SPIRIT_MAGNETIZE_SELF.0, "modifier_earth_spirit_magnetize_self", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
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
        BOULDER_SMASH,
        ROLLING_BOULDER,
        GEOMAGNETIC_GRIP,
        STONE_CALLER,
        PETRIFY,
        MAGNETIZE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_EARTH_SPIRIT,
    ability_data: data::ABILITY_ROWS,
};
