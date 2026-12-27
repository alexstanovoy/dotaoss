pub const WINTER_WYVERN: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_WINTER_WYVERN,
    550,
);
pub const ARCTIC_BURN: AbilityDef = ability_from_data(
    AbilityId::ARCTIC_BURN,
    &data::WINTER_WYVERN_ARCTIC_BURN,
);
pub const SPLINTER_BLAST: AbilityDef = ability_from_data(
        AbilityId::SPLINTER_BLAST,
        &data::WINTER_WYVERN_SPLINTER_BLAST,
    )
    .with_block(BlockTiming::Impact);
pub const COLD_EMBRACE: AbilityDef = ability_from_data(
        AbilityId::COLD_EMBRACE,
        &data::WINTER_WYVERN_COLD_EMBRACE,
    )
    .with_cast_range(CastRange::EddaLevels(data::WINTER_WYVERN_COLD_EMBRACE.cast_range));
pub const ELDWURMS_EDDA: AbilityDef = ability_from_data(
    AbilityId::ELDWURMS_EDDA,
    &data::WINTER_WYVERN_ELDWURMS_EDDA,
);
pub const WINTERS_CURSE: AbilityDef = ability_from_data(
        AbilityId::WINTERS_CURSE,
        &data::WINTER_WYVERN_WINTERS_CURSE,
    )
    .with_block(BlockTiming::Cast);
pub const ABILITIES: &[AbilityDef] = &[
    ARCTIC_BURN,
    SPLINTER_BLAST,
    COLD_EMBRACE,
    WINTERS_CURSE,
    ELDWURMS_EDDA,
];
/// Whether Eldwurm's Edda can enhance this basic ability.
pub fn edda_can_upgrade(id: AbilityId) -> bool {
    crate::ability_def(id)
        .is_some_and(|def| {
            !def.ultimate && !def.hidden && def.max_level > 1 && def.granted_at.is_none()
                && !def.granted_by_shard && !def.granted_by_scepter
                && !crate::is_hero_innate(id)
        })
}
pub const EFFECTS: &[EffectDef] = &[
    buff(EffectId::ARCTIC_BURN_FLIGHT.0, "modifier_winter_wyvern_arctic_burn_flight", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::arctic_burn_flight),
    dispellable_debuff(EffectId::ARCTIC_BURN_SLOW.0, "modifier_winter_wyvern_arctic_burn_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::arctic_burn_slow),
    dispellable_debuff(EffectId::SPLINTER_BLAST_SLOW.0, "modifier_winter_wyvern_splinter_blast_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::splinter_blast_slow),
    buff(EffectId::COLD_EMBRACE.0, "modifier_winter_wyvern_cold_embrace", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::COLD_EMBRACE_DAMAGE_BUFF.0, "modifier_winter_wyvern_cold_embrace_damage_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::cold_embrace_damage_buff),
    debuff(EffectId::WINTERS_CURSE_AURA.0, "modifier_winter_wyvern_winters_curse_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_caster_sight(data::WINTER_WYVERN_WINTERS_CURSE_V.radius.first().int() as u16,
            true,),
    debuff(EffectId::WINTERS_CURSE_TAUNT.0, "modifier_winter_wyvern_winters_curse", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::HeldOff,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::winters_curse_taunt),
    gathered(EffectId::ELDWURMS_EDDA.0, "modifier_winter_wyvern_eldwurms_edda", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::eldwurms_edda),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WINTER_WYVERN,
    key: data::NPC_DOTA_HERO_WINTER_WYVERN.key,
    unit: &WINTER_WYVERN,
    abilities: &[
        AbilityId::ARCTIC_BURN,
        AbilityId::SPLINTER_BLAST,
        AbilityId::COLD_EMBRACE,
        AbilityId::WINTERS_CURSE,
        AbilityId::ELDWURMS_EDDA,
    ],
    innate: Some(AbilityId::ELDWURMS_EDDA),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WINTER_WYVERN,
    ability_data: data::ABILITY_ROWS,
};
