pub const ELDER_TITAN: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_ELDER_TITAN,
    970,
);
/// How long Natural Order stays on an enemy that has left its aura, twice as long as other auras do.
/// The script has no value for it (Dota 7.42a, build 7029).
pub const NATURAL_ORDER_LINGER: Ms = dotaoss_data::measured::NATURAL_ORDER_LINGER;
pub const ASTRAL_SPIRIT_UNIT: UnitDef = crate::unit_data::ELDER_TITAN_ANCESTRAL_SPIRIT_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_creep_hero(true)
    .with_blocks_camp(false)
    .with_invulnerable(true)
    .with_forced_move_immune(true)
    .with_ancient(true)
    .with_tree_walking(true)
    .with_innate(&[crate::ModifierKind::Phased]);
pub use dotaoss_data::heroes::companion_abilities::{
    ELDER_TITAN_ECHO_STOMP_SPIRIT, ELDER_TITAN_ECHO_STOMP_SPIRIT_V, EchoStompSpiritValues,
};
pub const ECHO_STOMP: AbilityDef = ability_from_data(
        AbilityId::ECHO_STOMP,
        &data::ELDER_TITAN_ECHO_STOMP,
    )
    .with_behavior_flags(crate::Behavior::ALT_CASTABLE);
pub const ANCESTRAL_SPIRIT: AbilityDef = ability_from_data(
    AbilityId::ANCESTRAL_SPIRIT,
    &data::ELDER_TITAN_ANCESTRAL_SPIRIT,
);
pub const NATURAL_ORDER: AbilityDef = ability_from_data(
    AbilityId::NATURAL_ORDER,
    &data::ELDER_TITAN_NATURAL_ORDER,
);
pub const MOVE_SPIRIT: AbilityDef = ability_from_data(
        AbilityId::MOVE_SPIRIT,
        &data::ELDER_TITAN_MOVE_SPIRIT,
    )
    .with_hidden(false)
    .with_granted_at(1)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
    .with_behavior_flags(crate::Behavior::IGNORE_SILENCE)
    .with_cast_while_stunned(true);
pub const RETURN_SPIRIT: AbilityDef = ability_from_data(
        AbilityId::RETURN_SPIRIT,
        &data::ELDER_TITAN_RETURN_SPIRIT,
    )
    .with_hidden(false)
    .with_granted_at(1)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
    .with_behavior_flags(crate::Behavior::IGNORE_SILENCE)
    .with_cast_while_stunned(true);
pub const EARTH_SPLITTER: AbilityDef = ability_from_data(
    AbilityId::EARTH_SPLITTER,
    &data::ELDER_TITAN_EARTH_SPLITTER,
);
pub const TALENT_CLEAVE_40: AbilityDef = ability_from_data(
        AbilityId::TALENT_CLEAVE_40,
        &super::shared_talents_data::SPECIAL_BONUS_CLEAVE_40,
    )
    .with_hidden(true);
pub const MOMENTUM: AbilityDef = ability_from_data(
        AbilityId::MOMENTUM,
        &data::ELDER_TITAN_MOMENTUM,
    )
    .with_granted_at(1);
const ECHO_STOMP_SPIRIT: AbilityDef = AbilityDef {
    delegates_hooks_to: Some(AbilityId::ECHO_STOMP),
    ..ability_from_data(AbilityId::ECHO_STOMP_SPIRIT, &ELDER_TITAN_ECHO_STOMP_SPIRIT)
        .with_procs_magic_stick(false)
};
const NATURAL_ORDER_SPIRIT: AbilityDef = AbilityDef {
    key: "elder_titan_natural_order_spirit",
    ..ability_from_data(
        AbilityId::NATURAL_ORDER_SPIRIT,
        &data::ELDER_TITAN_NATURAL_ORDER,
    )
};
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ELDER_TITAN,
    key: data::NPC_DOTA_HERO_ELDER_TITAN.key,
    unit: &ELDER_TITAN,
    abilities: &[
        AbilityId::ECHO_STOMP,
        AbilityId::ANCESTRAL_SPIRIT,
        AbilityId::NATURAL_ORDER,
        AbilityId::MOVE_SPIRIT,
        AbilityId::RETURN_SPIRIT,
        AbilityId::EARTH_SPLITTER,
        AbilityId::MOMENTUM,
    ],
    innate: Some(AbilityId::MOMENTUM),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::ECHO_STOMP_SLEEP.0, "modifier_elder_titan_echo_stomp", crate::EffectPolicy {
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
                    crate::State::STUNNED.union(crate::State::DISARMED),
                ),),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::ANCESTRAL_SPIRIT_BUFF.0, "modifier_elder_titan_ancestral_spirit_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::ancestral_spirit_buff),
    buff(EffectId::ANCESTRAL_SPIRIT_IMMUNITY.0, "modifier_elder_titan_echo_stomp_magic_immune", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ancestral_spirit_immunity).with_states(crate::StateRow::always(crate::State::DEBUFF_IMMUNE)),
    debuff(EffectId::NATURAL_ORDER_ARMOR.0, "modifier_elder_titan_natural_order_armor", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::natural_order_armor),
    debuff(EffectId::NATURAL_ORDER_MAGIC_RESIST.0, "modifier_elder_titan_natural_order_magic_resistance", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::natural_order_magic_resist),
    dispellable_debuff(EffectId::EARTH_SPLITTER.0, "modifier_elder_titan_earth_splitter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::earth_splitter),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ECHO_STOMP,
        ANCESTRAL_SPIRIT,
        NATURAL_ORDER,
        MOVE_SPIRIT,
        RETURN_SPIRIT,
        TALENT_CLEAVE_40,
        EARTH_SPLITTER,
        MOMENTUM,
        ECHO_STOMP_SPIRIT,
        NATURAL_ORDER_SPIRIT,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ELDER_TITAN,
    ability_data: data::ABILITY_ROWS,
};
