pub const KEEPER_OF_THE_LIGHT: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_KEEPER_OF_THE_LIGHT,
    850,
);
/// Destroyable Ignis Fatuus beacon (`npc_dota_ignis_fatuus`) summoned by Aghanim's Scepter
/// Will-O-Wisp, with hit count and gold bounty from `keeper_of_the_light_will_o_wisp`.
pub const WILL_O_WISP_UNIT: UnitDef = crate::unit_data::IGNIS_FATUUS_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(data::KEEPER_OF_THE_LIGHT_WILL_O_WISP_V.hit_count.first().int())
    .with_attack_speed(0)
    .with_turn_rate(crate::rules::TURN_RATE_BRADS)
    .with_bounty_gold(
        GoldRange::exactly(data::KEEPER_OF_THE_LIGHT_WILL_O_WISP_V.bounty.first().int()),
    )
    .with_hit_count(Some(HitCount::pips(false)));
pub const ILLUMINATE: AbilityDef = ability_from_data(
    AbilityId::ILLUMINATE,
    &data::KEEPER_OF_THE_LIGHT_ILLUMINATE,
);
pub const BLINDING_LIGHT: AbilityDef = ability_from_data(
        AbilityId::BLINDING_LIGHT,
        &data::KEEPER_OF_THE_LIGHT_BLINDING_LIGHT,
    )
    .with_cast_range(
        CastRange::Levels(data::KEEPER_OF_THE_LIGHT_BLINDING_LIGHT.cast_range),
    );
pub const CHAKRA_MAGIC: AbilityDef = ability_from_data(
    AbilityId::CHAKRA_MAGIC,
    &data::KEEPER_OF_THE_LIGHT_CHAKRA_MAGIC,
);
pub const SOLAR_BIND: AbilityDef = ability_from_data(
        AbilityId::SOLAR_BIND,
        &data::KEEPER_OF_THE_LIGHT_RADIANT_BIND,
    )
    .with_hidden(false)
    .with_block(BlockTiming::Cast)
    .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::SPIRIT_FORM));
pub const WILL_O_WISP: AbilityDef = ability_from_data(
        AbilityId::WILL_O_WISP,
        &data::KEEPER_OF_THE_LIGHT_WILL_O_WISP,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const SPIRIT_FORM: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_FORM,
    &data::KEEPER_OF_THE_LIGHT_SPIRIT_FORM,
);
pub const ILLUMINATE_END: AbilityDef = ability_from_data(
        AbilityId::ILLUMINATE_END,
        &data::KEEPER_OF_THE_LIGHT_ILLUMINATE_END,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const BRIGHT_SPEED: AbilityDef = ability_from_data(
        AbilityId::BRIGHT_SPEED,
        &data::KEEPER_OF_THE_LIGHT_BRIGHT_SPEED,
    )
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::KEEPER_OF_THE_LIGHT,
    key: data::NPC_DOTA_HERO_KEEPER_OF_THE_LIGHT.key,
    unit: &KEEPER_OF_THE_LIGHT,
    abilities: &[
        AbilityId::ILLUMINATE,
        AbilityId::BLINDING_LIGHT,
        AbilityId::CHAKRA_MAGIC,
        AbilityId::SOLAR_BIND,
        AbilityId::WILL_O_WISP,
        AbilityId::SPIRIT_FORM,
        AbilityId::ILLUMINATE_END,
        AbilityId::BRIGHT_SPEED,
    ],
    innate: Some(AbilityId::BRIGHT_SPEED),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::BLINDING_LIGHT.0, "modifier_keeper_of_the_light_blinding_light", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::blinding_light),
    dispellable_debuff(EffectId::SOLAR_BIND.0, "modifier_keeper_of_the_light_radiant_bind", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::solar_bind),
    buff(EffectId::SPIRIT_FORM.0, "modifier_keeper_of_the_light_spirit_form", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spirit_form),
    dispellable_debuff(EffectId::WILL_O_WISP.0, "modifier_keeper_of_the_light_will_o_wisp", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                    crate::State::ROOTED
                        .union(crate::State::DISARMED)
                        .union(crate::State::SILENCED)
                        .union(crate::State::MUTED)
                        .union(crate::State::PHASED),
                ),),
    buff(EffectId::WILL_O_WISP_BEACON.0, "modifier_keeper_of_the_light_will_o_wisp_beacon", crate::EffectPolicy {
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
        ILLUMINATE,
        BLINDING_LIGHT,
        CHAKRA_MAGIC,
        SOLAR_BIND,
        WILL_O_WISP,
        SPIRIT_FORM,
        ILLUMINATE_END,
        BRIGHT_SPEED,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_KEEPER_OF_THE_LIGHT,
    ability_data: data::ABILITY_ROWS,
};
