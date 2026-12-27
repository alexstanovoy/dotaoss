pub const D_BOLT: &AbilityData = &data::CHAOS_KNIGHT_CHAOS_BOLT;
pub const D_RIFT: &AbilityData = &data::CHAOS_KNIGHT_REALITY_RIFT;
pub const D_STRIKE: &AbilityData = &data::CHAOS_KNIGHT_CHAOS_STRIKE;
pub const D_ARMA: &AbilityData = &data::CHAOS_KNIGHT_ARMAGEDDON;
pub const D_PHANTASM: &AbilityData = &data::CHAOS_KNIGHT_PHANTASM;
pub const D_ARMA_END: &AbilityData = &data::CHAOS_KNIGHT_ARMAGEDDONS_FLANK_END;
pub const CHAOS_KNIGHT: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_CHAOS_KNIGHT,
    500,
);
pub const CHAOS_BOLT: AbilityDef = ability_from_data(AbilityId::CHAOS_BOLT, D_BOLT)
    .with_block(BlockTiming::Impact);
pub const REALITY_RIFT: AbilityDef = ability_from_data(AbilityId::REALITY_RIFT, D_RIFT)
    .with_block(BlockTiming::Cast)
    .with_cast_range(CastRange::Levels(D_RIFT.cast_range));
pub const CHAOS_STRIKE: AbilityDef = ability_from_data(
    AbilityId::CHAOS_STRIKE,
    D_STRIKE,
);
pub const ARMAGEDDON: AbilityDef = ability_from_data(AbilityId::ARMAGEDDON, D_ARMA);
pub const PHANTASM: AbilityDef = ability_from_data(AbilityId::PHANTASM, D_PHANTASM);
pub const ARMAGEDDON_END: AbilityDef = ability_from_data(
        AbilityId::ARMAGEDDON_END,
        D_ARMA_END,
    )
    .with_hidden(false)
    .with_bar(crate::BarRule::WhileEffect(dotaoss_proto::EffectId::ARMAGEDDON_CHARGE));
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::CHAOS_KNIGHT,
    key: data::NPC_DOTA_HERO_CHAOS_KNIGHT.key,
    unit: &CHAOS_KNIGHT,
    abilities: &[
        AbilityId::CHAOS_BOLT,
        AbilityId::REALITY_RIFT,
        AbilityId::CHAOS_STRIKE,
        AbilityId::ARMAGEDDON,
        AbilityId::PHANTASM,
        AbilityId::ARMAGEDDON_END,
    ],
    innate: Some(AbilityId::ARMAGEDDON),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::REALITY_RIFT_DEBUFF.0, "modifier_chaos_knight_reality_rift_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::reality_rift_debuff),
    buff(EffectId::PHANTASM_INVULN.0, "modifier_chaos_knight_phantasm", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::INVULNERABLE
                    .union(crate::State::STUNNED)
                    .union(crate::State::DISARMED),
            ),),
    buff(EffectId::ARMAGEDDON_WINDUP.0, "modifier_chaos_knight_armageddon_windup", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::PHASED)),
    buff(EffectId::ARMAGEDDON_CHARGE.0, "modifier_chaos_knight_armageddon_charge", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::PHASED)),
    buff(EffectId::ARMAGEDDON_SPEED.0, "modifier_chaos_knight_armageddon_speed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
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
        CHAOS_BOLT,
        REALITY_RIFT,
        CHAOS_STRIKE,
        ARMAGEDDON,
        PHANTASM,
        ARMAGEDDON_END,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_CHAOS_KNIGHT,
    ability_data: data::ABILITY_ROWS,
};
