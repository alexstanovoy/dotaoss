use crate::{State, StateRow};
pub const DAZZLE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_DAZZLE, 300);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::DAZZLE,
    key: "npc_dota_hero_dazzle",
    unit: &DAZZLE,
    abilities: &[
        AbilityId::POISON_TOUCH,
        AbilityId::SHALLOW_GRAVE,
        AbilityId::SHADOW_WAVE,
        AbilityId::THROUGH_THE_REALM,
        AbilityId::INNATE_WEAVE,
        AbilityId::NOTHL_PROJECTION,
        AbilityId::NOTHL_PROJECTION_END,
    ],
    innate: Some(AbilityId::INNATE_WEAVE),
    talents: None,
};
pub const POISON_TOUCH: AbilityDef = ability_from_data(
        AbilityId::POISON_TOUCH,
        &data::DAZZLE_POISON_TOUCH,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::EddaLevels(data::DAZZLE_POISON_TOUCH.cast_range));
pub const SHALLOW_GRAVE: AbilityDef = ability_from_data(
        AbilityId::SHALLOW_GRAVE,
        &data::DAZZLE_SHALLOW_GRAVE,
    )
    .with_targets(TargetFilter::of(&[UnitKind::Hero], true));
pub const SHADOW_WAVE: AbilityDef = ability_from_data(
        AbilityId::SHADOW_WAVE,
        &data::DAZZLE_SHADOW_WAVE,
    )
    .with_block(BlockTiming::Impact)
    .with_targets(TargetFilter::HEROES_AND_BASIC)
    .with_cast_range(CastRange::Value(&data::DAZZLE_SHADOW_WAVE_V.ability_cast_range));
pub const THROUGH_THE_REALM: AbilityDef = ability_from_data(
        AbilityId::THROUGH_THE_REALM,
        &data::DAZZLE_THROUGH_THE_REALM,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL)
    .with_cast_while_stunned(true)
    .with_shard(true);
pub const INNATE_WEAVE: AbilityDef = ability_from_data(
    AbilityId::INNATE_WEAVE,
    &data::DAZZLE_INNATE_WEAVE,
);
pub const NOTHL_PROJECTION: AbilityDef = ability_from_data(
        AbilityId::NOTHL_PROJECTION,
        &data::DAZZLE_NOTHL_PROJECTION,
    )
    .with_cast_range(
        CastRange::Value(&data::DAZZLE_NOTHL_PROJECTION_V.ability_cast_range),
    );
pub const NOTHL_PROJECTION_END: AbilityDef = ability_from_data(
        AbilityId::NOTHL_PROJECTION_END,
        &data::DAZZLE_NOTHL_PROJECTION_END,
    )
    .with_hidden(false)
    .with_bar(
        crate::BarRule::WhileEffect(dotaoss_proto::EffectId::NOTHL_PROJECTION_SOUL),
    )
    .with_ultimate(true)
    .with_behavior_flags(crate::Behavior::IMMEDIATE)
    .with_behavior_flags(crate::Behavior::IGNORE_CHANNEL);
pub const ABILITIES: &[AbilityDef] = &[
    POISON_TOUCH,
    SHALLOW_GRAVE,
    SHADOW_WAVE,
    THROUGH_THE_REALM,
    INNATE_WEAVE,
    NOTHL_PROJECTION,
    NOTHL_PROJECTION_END,
];
pub const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::POISON_TOUCH.0, "modifier_dazzle_poison_touch", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateAndFinal,
}).with_stat(stats::poison_touch),
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::POISON_TOUCH_HEX.0, "modifier_hexxed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    buff(EffectId::SHALLOW_GRAVE.0, "modifier_dazzle_shallow_grave", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shallow_grave),
    debuff(EffectId::INNATE_WEAVE_ARMOR.0, "modifier_dazzle_innate_weave_armor_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::innate_weave_armor),
    buff(EffectId::NOTHL_PROJECTION_SOUL.0, "modifier_dazzle_nothl_projection_soul_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::INVULNERABLE.union(State::PHASED))),
    buff(EffectId::NOTHL_PROJECTION_BODY.0, "modifier_dazzle_nothl_projection_physical_body_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::STUNNED)),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_DAZZLE,
    ability_data: data::ABILITY_ROWS,
};
