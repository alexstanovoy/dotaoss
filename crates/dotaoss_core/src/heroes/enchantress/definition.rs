pub const ENCHANTRESS: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_ENCHANTRESS,
    700,
);
pub const IMPETUS: AbilityDef = ability_from_data(
        AbilityId::IMPETUS,
        &data::ENCHANTRESS_IMPETUS,
    )
    .with_attack_windup();
pub const ENCHANT: AbilityDef = ability_from_data(
        AbilityId::ENCHANT,
        &data::ENCHANTRESS_ENCHANT,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::ENCHANTRESS_ENCHANT.cast_range));
pub const NATURES_ATTENDANTS: AbilityDef = ability_from_data(
    AbilityId::NATURES_ATTENDANTS,
    &data::ENCHANTRESS_NATURES_ATTENDANTS,
);
pub const BUNNY_HOP: AbilityDef = ability_from_data(
        AbilityId::BUNNY_HOP,
        &data::ENCHANTRESS_BUNNY_HOP,
    )
    .with_shard(true)
    .with_hidden(false);
pub const LITTLE_FRIENDS: AbilityDef = ability_from_data(
        AbilityId::LITTLE_FRIENDS,
        &data::ENCHANTRESS_LITTLE_FRIENDS,
    )
    .with_scepter(true)
    .with_hidden(false)
    .with_block(BlockTiming::Cast);
pub const UNTOUCHABLE: AbilityDef = ability_from_data(
    AbilityId::UNTOUCHABLE,
    &data::ENCHANTRESS_UNTOUCHABLE,
);
pub const RABBLEROUSER: AbilityDef = ability_from_data(
        AbilityId::RABBLEROUSER,
        &data::ENCHANTRESS_RABBLEROUSER,
    )
    .with_max_level(1)
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ENCHANTRESS,
    key: "npc_dota_hero_enchantress",
    unit: &ENCHANTRESS,
    abilities: &[
        AbilityId::IMPETUS,
        AbilityId::ENCHANT,
        AbilityId::NATURES_ATTENDANTS,
        AbilityId::BUNNY_HOP,
        AbilityId::LITTLE_FRIENDS,
        AbilityId::UNTOUCHABLE,
        AbilityId::RABBLEROUSER,
    ],
    innate: Some(AbilityId::RABBLEROUSER),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::ENCHANT_DOMINATE.0, "modifier_enchantress_enchant", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::enchant_dominate),
    dispellable_debuff(EffectId::ENCHANT_SLOW.0, "modifier_enchantress_enchant_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::enchant_slow),
    buff(EffectId::NATURES_ATTENDANTS.0, "modifier_enchantress_natures_attendants", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::natures_attendants),
    buff(EffectId::BUNNY_HOP.0, "modifier_enchantress_bunny_hop", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LITTLE_FRIENDS.0, "modifier_enchantress_little_friends", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::little_friends),
    debuff(EffectId::LITTLE_FRIENDS_ROOT.0, "modifier_enchantress_little_friends_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::ROOTED)),
    dispellable_debuff(EffectId::UNTOUCHABLE_SLOW.0, "modifier_enchantress_untouchable_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::untouchable_slow),
    buff(EffectId::RABBLEROUSER.0, "modifier_enchantress_rabblerouser", crate::EffectPolicy {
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
        IMPETUS,
        ENCHANT,
        NATURES_ATTENDANTS,
        BUNNY_HOP,
        LITTLE_FRIENDS,
        UNTOUCHABLE,
        RABBLEROUSER,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ENCHANTRESS,
    ability_data: data::ABILITY_ROWS,
};
