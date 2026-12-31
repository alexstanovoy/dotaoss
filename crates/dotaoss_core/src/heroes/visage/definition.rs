use crate::{State, StateRow};
pub const VISAGE: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_VISAGE, 540);
const fn familiar_unit(base: UnitDef, level: usize) -> UnitDef {
    let v = &data::VISAGE_SUMMON_FAMILIARS_V;
    base.with_kind(UnitKind::CreepNeutral)
        .with_flies(true)
        .with_max_hp(v.familiar_hp.at(level).int())
        .with_damage(v.familiar_attack_damage.at(level).int(), 0)
        .with_attack_range(v.familiar_attack_range.at(level).int())
        .with_attack_backswing(70)
        .with_armor(v.familiar_armor.at(level).int())
        .with_move_speed(v.familiar_base_movespeed.at(level).int())
        .with_bounty_gold(GoldRange::exactly(v.familiar_bounty.at(level).int()))
}
pub const VISAGE_FAMILIAR_UNITS: [UnitDef; 3] = [
    familiar_unit(crate::unit_data::VISAGE_FAMILIAR_1_DEF, 0),
    familiar_unit(crate::unit_data::VISAGE_FAMILIAR_2_DEF, 1),
    familiar_unit(crate::unit_data::VISAGE_FAMILIAR_3_DEF, 2),
];
pub const GRAVE_CHILL: AbilityDef = ability_from_data(
        AbilityId::GRAVE_CHILL,
        &data::VISAGE_GRAVE_CHILL,
    )
    .with_block(BlockTiming::Cast);
pub const SOUL_ASSUMPTION: AbilityDef = ability_from_data(
        AbilityId::SOUL_ASSUMPTION,
        &data::VISAGE_SOUL_ASSUMPTION,
    )
    .with_block(BlockTiming::Impact);
pub const GRAVEKEEPERS_CLOAK: AbilityDef = ability_from_data(
    AbilityId::GRAVEKEEPERS_CLOAK,
    &data::VISAGE_GRAVEKEEPERS_CLOAK,
);
pub const STONE_FORM_SELF_CAST: AbilityDef = ability_from_data(
        AbilityId::STONE_FORM_SELF_CAST,
        &data::VISAGE_STONE_FORM_SELF_CAST,
    )
    .with_hidden(false)
    .with_procs_magic_stick(false);
pub use dotaoss_data::heroes::companion_abilities::{
    VISAGE_CLOAK_STONE_FORM, VISAGE_CLOAK_STONE_FORM_V, VISAGE_SUMMON_FAMILIARS_RECALL,
    VISAGE_SUMMON_FAMILIARS_RECALL_DURATION,
};
pub const CLOAK_STONE_FORM: AbilityDef = ability_from_data(
        AbilityId::CLOAK_STONE_FORM,
        &VISAGE_CLOAK_STONE_FORM,
    )
    .with_shard(true);
pub const SUMMON_FAMILIARS_RECALL: AbilityDef = ability_from_data(
    AbilityId::SUMMON_FAMILIARS_RECALL,
    &VISAGE_SUMMON_FAMILIARS_RECALL,
);
pub const SILENT_AS_THE_GRAVE: AbilityDef = ability_from_data(
        AbilityId::SILENT_AS_THE_GRAVE,
        &data::VISAGE_SILENT_AS_THE_GRAVE,
    )
    .with_granted_at(1);
pub const SUMMON_FAMILIARS: AbilityDef = ability_from_data(
        AbilityId::SUMMON_FAMILIARS,
        &data::VISAGE_SUMMON_FAMILIARS,
    )
    .with_behavior_flags(crate::Behavior::ALT_CASTABLE);
pub const SUMMON_FAMILIARS_STONE_FORM: AbilityDef = ability_from_data(
        AbilityId::SUMMON_FAMILIARS_STONE_FORM,
        &data::VISAGE_SUMMON_FAMILIARS_STONE_FORM,
    )
    .with_hidden(false);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::VISAGE,
    key: data::NPC_DOTA_HERO_VISAGE.key,
    unit: &VISAGE,
    abilities: &[
        AbilityId::GRAVE_CHILL,
        AbilityId::SOUL_ASSUMPTION,
        AbilityId::GRAVEKEEPERS_CLOAK,
        AbilityId::STONE_FORM_SELF_CAST,
        AbilityId::SILENT_AS_THE_GRAVE,
        AbilityId::SUMMON_FAMILIARS,
    ],
    innate: Some(AbilityId::SILENT_AS_THE_GRAVE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    EffectDef {
    dispellable: true,
    ..buff(EffectId::GRAVE_CHILL_BUFF.0, "modifier_visage_grave_chill_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::grave_chill_buff),
    dispellable_debuff(EffectId::GRAVE_CHILL_DEBUFF.0, "modifier_visage_grave_chill_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::grave_chill_debuff),
    buff(EffectId::GRAVEKEEPERS_CLOAK.0, "modifier_visage_gravekeepers_cloak", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::gravekeepers_cloak).with_hit_time_incoming_damage(),
    buff(EffectId::GRAVEKEEPERS_CLOAK_AURA.0, "modifier_visage_gravekeepers_cloak_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::gravekeepers_cloak),
    buff(EffectId::VISAGE_STONE_FORM.0, "modifier_visage_stone_form_self_cast", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::cloak_stone_form).with_states(StateRow::always(State::INVULNERABLE.union(State::STUNNED))),
    buff(EffectId::SILENT_AS_THE_GRAVE.0, "modifier_visage_silent_as_the_grave", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::silent_as_the_grave).with_states(StateRow::always(State::FLYING_MOVEMENT.union(State::FLYING_VISION)),),
    buff(EffectId::SILENT_AS_THE_GRAVE_BONUS.0, "modifier_visage_silent_as_the_grave_bonus", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::silent_as_the_grave_bonus),
    buff(EffectId::FAMILIAR_STONE_FORM.0, "modifier_visage_summon_familiars_stone_form_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::familiar_stone_form).with_states(StateRow::always(State::INVULNERABLE.union(State::STUNNED))),
    dispellable_debuff(EffectId::VISAGE_ARMOR_REDUCTION.0, "modifier_visage_armor_reduction", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::armor_reduction),
    buff(EffectId::VISAGE_SOUL_ASSUMPTION.0, "modifier_visage_soul_assumption", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
];
const ABILITY_DATA: [&AbilityData; data::ABILITY_ROWS.len() + 2] = {
    let mut out = [&AbilityData::DEFAULT; data::ABILITY_ROWS.len() + 2];
    let mut i = 0;
    while i < data::ABILITY_ROWS.len() {
        out[i] = data::ABILITY_ROWS[i];
        i += 1;
    }
    out[data::ABILITY_ROWS.len()] = &VISAGE_CLOAK_STONE_FORM;
    out[data::ABILITY_ROWS.len() + 1] = &VISAGE_SUMMON_FAMILIARS_RECALL;
    out
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        GRAVE_CHILL,
        SOUL_ASSUMPTION,
        GRAVEKEEPERS_CLOAK,
        STONE_FORM_SELF_CAST,
        SILENT_AS_THE_GRAVE,
        SUMMON_FAMILIARS,
        SUMMON_FAMILIARS_STONE_FORM,
        CLOAK_STONE_FORM,
        SUMMON_FAMILIARS_RECALL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_VISAGE,
    ability_data: &ABILITY_DATA,
};
