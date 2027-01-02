pub const GRIMSTROKE: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_GRIMSTROKE,
    500,
);
/// Grimstroke's Phantom's Embrace summon (`npc_dota_grimstroke_ink_creature`), with hit-count
/// pips and speed from `grimstroke_ink_creature`.
pub const PHANTOM_UNIT: UnitDef = crate::unit_data::GRIMSTROKE_INK_CREATURE_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(false)
    .with_max_hp(
        data::GRIMSTROKE_INK_CREATURE_V.destroy_attacks.at(2).int()
            * crate::QUARTERS_A_PIP,
    )
    .with_move_speed(data::GRIMSTROKE_INK_CREATURE_V.speed.first().int())
    .with_flies(true)
    .with_hit_count(Some(HitCount::pips(false)))
    .with_takes_orders(false);
pub const STROKE_OF_FATE: AbilityDef = ability_from_data(
        AbilityId::STROKE_OF_FATE,
        &data::GRIMSTROKE_DARK_ARTISTRY,
    )
    .with_cast_range(
        CastRange::Value(&data::GRIMSTROKE_DARK_ARTISTRY_V.ability_cast_range),
    );
pub const PHANTOMS_EMBRACE: AbilityDef = ability_from_data(
        AbilityId::PHANTOMS_EMBRACE,
        &data::GRIMSTROKE_INK_CREATURE,
    )
    .with_block(BlockTiming::Cast);
pub const INK_SWELL: AbilityDef = ability_from_data(
        AbilityId::INK_SWELL,
        &data::GRIMSTROKE_SPIRIT_WALK,
    )
    .with_at_an_enemy(false)
    .with_cast_range(CastRange::Levels(data::GRIMSTROKE_SPIRIT_WALK.cast_range));
pub const DARK_PORTRAIT: AbilityDef = ability_from_data(
        AbilityId::DARK_PORTRAIT,
        &data::GRIMSTROKE_DARK_PORTRAIT,
    )
    .with_scepter(true)
    .with_hidden(false)
    .with_block(BlockTiming::Cast);
pub const SOULBIND: AbilityDef = ability_from_data(
        AbilityId::SOULBIND,
        &data::GRIMSTROKE_SOUL_CHAIN,
    )
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(data::GRIMSTROKE_SOUL_CHAIN.cast_range));
pub const INK_TRAIL: AbilityDef = ability_from_data(
        AbilityId::INK_TRAIL,
        &data::GRIMSTROKE_INK_TRAIL,
    )
    .with_max_level(1)
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::GRIMSTROKE,
    key: "npc_dota_hero_grimstroke",
    unit: &GRIMSTROKE,
    abilities: &[
        AbilityId::STROKE_OF_FATE,
        AbilityId::PHANTOMS_EMBRACE,
        AbilityId::INK_SWELL,
        AbilityId::DARK_PORTRAIT,
        AbilityId::SOULBIND,
        AbilityId::INK_TRAIL,
    ],
    innate: Some(AbilityId::INK_TRAIL),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::STROKE_OF_FATE_SLOW.0, "modifier_grimstroke_dark_artistry_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::stroke_of_fate_slow),
    debuff(EffectId::PHANTOMS_EMBRACE_DEBUFF.0, "modifier_grimstroke_ink_creature_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::INK_SWELL_BUFF.0, "modifier_grimstroke_spirit_walk_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ink_swell_buff),
    buff(EffectId::DARK_PORTRAIT_BUFF.0, "modifier_grimstroke_scepter_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::dark_portrait_buff),
    debuff(EffectId::SOULBIND.0, "modifier_grimstroke_soul_chain", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(1, false),
    dispellable_debuff(EffectId::INK_TRAIL_DEBUFF.0, "modifier_grimstroke_ink_trail_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stats_read_source(),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        STROKE_OF_FATE,
        PHANTOMS_EMBRACE,
        INK_SWELL,
        DARK_PORTRAIT,
        SOULBIND,
        INK_TRAIL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_GRIMSTROKE,
    ability_data: data::ABILITY_ROWS,
};
