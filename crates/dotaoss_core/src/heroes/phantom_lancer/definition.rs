use crate::{State, StateRow};
pub const PHANTOM_LANCER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_PHANTOM_LANCER,
    500,
);
pub const SPIRIT_LANCE: AbilityDef = ability_from_data(
        AbilityId::SPIRIT_LANCE,
        &data::PHANTOM_LANCER_SPIRIT_LANCE,
    )
    .with_block(BlockTiming::Impact)
    .with_cast_range(CastRange::Levels(data::PHANTOM_LANCER_SPIRIT_LANCE.cast_range));
pub const DOPPELGANGER: AbilityDef = ability_from_data(
        AbilityId::DOPPELGANGER,
        &data::PHANTOM_LANCER_DOPPELWALK,
    )
    .with_cast_range(
        CastRange::Value(&data::PHANTOM_LANCER_DOPPELWALK_V.ability_cast_range),
    );
pub const PHANTOM_RUSH: AbilityDef = ability_from_data(
        AbilityId::PHANTOM_RUSH,
        &data::PHANTOM_LANCER_PHANTOM_EDGE,
    )
    .with_cast_range(
        CastRange::Value(&data::PHANTOM_LANCER_PHANTOM_EDGE_V.max_distance),
    );
pub const ILLUSORY_ARMAMENTS: AbilityDef = ability_from_data(
        AbilityId::ILLUSORY_ARMAMENTS,
        &data::PHANTOM_LANCER_ILLUSORY_ARMAMENTS,
    )
    .with_granted_at(1);
pub const JUXTAPOSE: AbilityDef = ability_from_data(
        AbilityId::JUXTAPOSE,
        &data::PHANTOM_LANCER_JUXTAPOSE,
    )
    .with_passive(false)
    .with_aim(Aim::Own);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::PHANTOM_LANCER,
    key: data::NPC_DOTA_HERO_PHANTOM_LANCER.key,
    unit: &PHANTOM_LANCER,
    abilities: &[
        AbilityId::SPIRIT_LANCE,
        AbilityId::DOPPELGANGER,
        AbilityId::PHANTOM_RUSH,
        AbilityId::JUXTAPOSE,
        AbilityId::ILLUSORY_ARMAMENTS,
    ],
    innate: Some(AbilityId::ILLUSORY_ARMAMENTS),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::SPIRIT_LANCE_SLOW.0, "modifier_phantom_lancer_spirit_lance", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spirit_lance_slow),
    buff(EffectId::DOPPELGANGER_PHASE.0, "modifier_phantom_lancer_doppelwalk_phase", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                State::STUNNED
                    .union(State::ETHEREAL)
                    .union(State::INVULNERABLE)
                    .union(State::PHASED)
                    .union(State::OUT_OF_GAME)
                    .union(State::HIDDEN_BODY)
                    .union(State::CONCEALED)
                    .union(State::TRUESIGHT_IMMUNE),
            ),),
    fleeting(EffectId::PHANTOM_RUSH_BOOST.0, "modifier_phantom_lancer_phantom_edge_boost", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::phantom_rush_boost).with_states(StateRow::always(State::PHASED)),
    fleeting(EffectId::JUXTAPOSE_INVIS.0, "modifier_phantom_lancer_juxtapose_invisibility", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::juxtapose_invis).with_states(StateRow::always(State::INVISIBLE.union(State::PHASED))),
    buff(EffectId::ILLUSORY_ARMAMENTS_BUFF.0, "modifier_phantom_lancer_illusory_armaments", crate::EffectPolicy {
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
        SPIRIT_LANCE,
        DOPPELGANGER,
        PHANTOM_RUSH,
        ILLUSORY_ARMAMENTS,
        JUXTAPOSE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_PHANTOM_LANCER,
    ability_data: data::ABILITY_ROWS,
};
