pub const RUBICK: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_RUBICK, 550);
/// HUD position of the first stolen spell; the second (with Aghanim's Scepter) follows it.
pub const STOLEN_HUD_SLOT: u8 = 3;
/// HUD position of Spell Steal itself.
pub const SPELL_STEAL_HUD_SLOT: u8 = 5;
/// HUD position of the hero's innate.
pub const INNATE_HUD_SLOT: u8 = 6;
/// HUD position that keeps the first stolen spell's inactive companion (B17 hidden index 7).
pub const COMPANION_HUD_SLOT: u8 = 7;
pub const TELEKINESIS: AbilityDef = ability_from_data(
        AbilityId::TELEKINESIS,
        &data::RUBICK_TELEKINESIS,
    )
    .with_block(BlockTiming::Cast);
/// Shown in Telekinesis's place while its target is aloft.
pub const TELEKINESIS_LAND: AbilityDef = ability_from_data(
        AbilityId::TELEKINESIS_LAND,
        &data::RUBICK_TELEKINESIS_LAND,
    )
    .with_hidden(false)
    .with_bar(crate::BarRule::InParentButton)
    .with_procs_magic_stick(false);
/// Shown in Telekinesis's place while Rubick holds himself aloft (Aghanim's Shard), stunned.
pub const TELEKINESIS_LAND_SELF: AbilityDef = ability_from_data(
        AbilityId::TELEKINESIS_LAND_SELF,
        &data::RUBICK_TELEKINESIS_LAND_SELF,
    )
    .with_hidden(false)
    .with_cast_while_stunned(true)
    .with_bar(crate::BarRule::InParentButton)
    .with_procs_magic_stick(false);
pub const FADE_BOLT: AbilityDef = ability_from_data(
        AbilityId::FADE_BOLT,
        &data::RUBICK_FADE_BOLT,
    )
    .with_block(BlockTiming::Cast);
pub const ARCANE_SUPREMACY: AbilityDef = ability_from_data(
    AbilityId::ARCANE_SUPREMACY,
    &data::RUBICK_ARCANE_SUPREMACY,
);
pub const SPELL_STEAL: AbilityDef = ability_from_data(
        AbilityId::SPELL_STEAL,
        &data::RUBICK_SPELL_STEAL,
    )
    .with_reflect(crate::ReflectPolicy::Ignore)
    .with_block(BlockTiming::Cast)
    .unstealable();
pub const CURIOSITY: AbilityDef = ability_from_data(
        AbilityId::CURIOSITY,
        &data::RUBICK_CURIOSITY,
    )
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::RUBICK,
    key: data::NPC_DOTA_HERO_RUBICK.key,
    unit: &RUBICK,
    abilities: &[
        AbilityId::TELEKINESIS,
        AbilityId::FADE_BOLT,
        AbilityId::ARCANE_SUPREMACY,
        AbilityId::SPELL_STEAL,
        AbilityId::TELEKINESIS_LAND,
        AbilityId::CURIOSITY,
        AbilityId::TELEKINESIS_LAND_SELF,
    ],
    innate: Some(AbilityId::CURIOSITY),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::TELEKINESIS.0, "modifier_rubick_telekinesis", crate::EffectPolicy {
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
    EffectDef {
    strong_dispellable: true,
    ..debuff(EffectId::TELEKINESIS_STUN.0, "modifier_rubick_telekinesis_stun", crate::EffectPolicy {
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
    dispellable_debuff(EffectId::FADE_BOLT_DEBUFF.0, "modifier_rubick_fade_bolt_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::fade_bolt_debuff),
    hidden(EffectId::ARCANE_SUPREMACY.0, "modifier_rubick_arcane_supremacy", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::arcane_supremacy),
    buff(EffectId::CURIOSITY.0, "modifier_rubick_curiosity", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::curiosity),
    buff(EffectId::RUBICK_SPELL_STEAL.0, "modifier_rubick_spell_steal", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        TELEKINESIS,
        TELEKINESIS_LAND,
        TELEKINESIS_LAND_SELF,
        FADE_BOLT,
        ARCANE_SUPREMACY,
        SPELL_STEAL,
        CURIOSITY,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_RUBICK,
    ability_data: data::ABILITY_ROWS,
};
