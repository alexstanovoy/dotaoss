pub const D_MB: &AbilityData = &data::ANTIMAGE_MANA_BREAK;
pub const D_BLINK: &AbilityData = &data::ANTIMAGE_BLINK;
pub const D_CS: &AbilityData = &data::ANTIMAGE_COUNTERSPELL;
pub const D_PER: &AbilityData = &data::ANTIMAGE_PERSECTUR;
pub const D_MV: &AbilityData = &data::ANTIMAGE_MANA_VOID;
pub const ANTIMAGE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_ANTIMAGE, 600);
pub const MANA_BREAK: AbilityDef = ability_from_data(AbilityId::MANA_BREAK, D_MB);
pub const ANTIMAGE_BLINK: AbilityDef = ability_from_data(
        AbilityId::ANTIMAGE_BLINK,
        D_BLINK,
    )
    .with_cast_range(crate::CastRange::Value(
        &data::ANTIMAGE_BLINK_V.ability_cast_range,
    ));
pub const COUNTERSPELL: AbilityDef = ability_from_data(AbilityId::COUNTERSPELL, D_CS);
pub const PERSECUTOR: AbilityDef = ability_from_data(AbilityId::PERSECUTOR, D_PER);
pub const MANA_VOID: AbilityDef = ability_from_data(AbilityId::MANA_VOID, D_MV)
    .with_block(BlockTiming::Cast);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::ANTIMAGE,
    key: data::NPC_DOTA_HERO_ANTIMAGE.key,
    unit: &ANTIMAGE,
    abilities: &[
        AbilityId::MANA_BREAK,
        AbilityId::ANTIMAGE_BLINK,
        AbilityId::COUNTERSPELL,
        AbilityId::MANA_VOID,
    ],
    innate: Some(AbilityId::PERSECUTOR),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    fleeting(EffectId::COUNTERSPELL.0, "modifier_antimage_counterspell", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    crate::effect::buff(EffectId::EMPOWERED_MANA_BREAK.0, "modifier_antimage_empowered_mana_break", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::EMPOWERED_MANA_BREAK_DEBUFF.0, "modifier_antimage_empowered_mana_break_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::PERSECUTOR_SLOW.0, "modifier_antimage_persectur_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::persecutor_slow),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[MANA_BREAK, ANTIMAGE_BLINK, COUNTERSPELL, PERSECUTOR, MANA_VOID],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_ANTIMAGE,
    ability_data: data::ABILITY_ROWS,
};
