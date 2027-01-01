pub const WISP: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_WISP, 400);
/// Where the first of Io's Spirits starts, due north. The rest follow it clockwise.
pub const SPIRITS_START: Angle = Angle::from_brads(1 << 14);
/// How far a Spirit is behind the one before it: a fifth of a turn, however many there are.
pub const SPIRIT_SPACING_BRADS: u16 = u16::MAX / 5;
/// How far `alive` Spirits turn in a tick. Dota 7.42a (build 7029): one alone makes its turn in
/// 1.85 s, and `n` of them together in 1.85 s and 0.17 s for each of the `n`, two in 2.19 s; the
/// script's `revolution_time` is read nowhere.
#[must_use]
#[expect(
    clippy::integer_division,
    clippy::cast_possible_truncation,
    reason = "a turn takes over a second, so a tick's part of it is far under `u16::MAX`"
)]
pub const fn spirit_turn_brads(alive: u8) -> u16 {
    let further = if alive > 1 { alive as u32 * 170 } else { 0 };
    let turn_ms = 1_850 + further;
    ((1_u32 << 16) * 1_000 / (turn_ms * crate::rules::TICKS_PER_SECOND)) as u16
}
pub const WISP_TETHER: AbilityDef = ability_from_data(
        AbilityId::WISP_TETHER,
        &data::WISP_TETHER,
    )
    .with_targets(TargetFilter::HEROES_AND_BASIC);
pub const WISP_SPIRITS: AbilityDef = ability_from_data(
    AbilityId::WISP_SPIRITS,
    &data::WISP_SPIRITS,
);
pub const WISP_OVERCHARGE: AbilityDef = ability_from_data(
    AbilityId::WISP_OVERCHARGE,
    &data::WISP_OVERCHARGE,
);
pub const WISP_SPIRITS_IN: AbilityDef = ability_from_data(
        AbilityId::WISP_SPIRITS_IN,
        &data::WISP_SPIRITS_IN,
    )
    .with_hidden(false);
pub const WISP_SPIRITS_OUT: AbilityDef = ability_from_data(
        AbilityId::WISP_SPIRITS_OUT,
        &data::WISP_SPIRITS_OUT,
    )
    .with_hidden(false);
pub const WISP_RELOCATE: AbilityDef = ability_from_data(
        AbilityId::WISP_RELOCATE,
        &data::WISP_RELOCATE,
    )
    .with_range(0)
    .with_teleport(true);
pub const WISP_TETHER_BREAK: AbilityDef = ability_from_data(
        AbilityId::WISP_TETHER_BREAK,
        &data::WISP_TETHER_BREAK,
    )
    .with_hidden(false)
    .with_behavior_flags(crate::Behavior::IMMEDIATE);
pub const WISP_EQUILIBRIUM: AbilityDef = ability_from_data(
        AbilityId::WISP_EQUILIBRIUM,
        &data::WISP_EQUILIBRIUM,
    )
    .with_granted_at(1);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::WISP,
    key: data::NPC_DOTA_HERO_WISP.key,
    unit: &WISP,
    abilities: &[
        AbilityId::WISP_TETHER,
        AbilityId::WISP_SPIRITS,
        AbilityId::WISP_OVERCHARGE,
        AbilityId::WISP_SPIRITS_IN,
        AbilityId::WISP_SPIRITS_OUT,
        AbilityId::WISP_RELOCATE,
        AbilityId::WISP_TETHER_BREAK,
        AbilityId::WISP_EQUILIBRIUM,
    ],
    innate: Some(AbilityId::WISP_EQUILIBRIUM),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    buff(EffectId::WISP_TETHER.0, "modifier_wisp_tether", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public),
    buff(EffectId::WISP_TETHER_HASTE.0, "modifier_wisp_tether_haste", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_stat(stats::tether_haste),
    dispellable_debuff(EffectId::WISP_TETHER_SLOW.0, "modifier_wisp_tether_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::HeldOff,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_stat(stats::tether_slow),
    buff(EffectId::WISP_SPIRITS.0, "modifier_wisp_spirits", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public),
    dispellable_debuff(EffectId::WISP_SPIRITS_SLOW.0, "modifier_wisp_spirits_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_stat(stats::spirits_slow),
    buff(EffectId::WISP_OVERCHARGE.0, "modifier_wisp_overcharge", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public).with_stat(stats::overcharge),
    buff(EffectId::WISP_RELOCATE_RETURN.0, "modifier_wisp_relocate_return", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::Public),
    crate::effect::hidden(EffectId::WISP_TETHER_COOLDOWN.0, "modifier_wisp_tether_cooldown", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_audience(crate::EffectAudience::WearerSide),
];
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        WISP_TETHER,
        WISP_SPIRITS,
        WISP_OVERCHARGE,
        WISP_SPIRITS_IN,
        WISP_SPIRITS_OUT,
        WISP_RELOCATE,
        WISP_TETHER_BREAK,
        WISP_EQUILIBRIUM,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_WISP,
    ability_data: data::ABILITY_ROWS,
};
