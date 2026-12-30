use crate::{State, StateRow};
pub const KEZ: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_KEZ, 500);
/// The Katana discipline's abilities, in the HUD order of [`DISCIPLINE_HUD`].
pub const KATANA: [AbilityId; 4] = [
    AbilityId::ECHO_SLASH,
    AbilityId::GRAPPLING_CLAW,
    AbilityId::KAZURAI_KATANA,
    AbilityId::RAPTOR_DANCE,
];
/// The Sai discipline's abilities, each the counterpart of the Katana's at its index.
pub const SAI: [AbilityId; 4] = [
    AbilityId::FALCON_RUSH,
    AbilityId::TALON_TOSS,
    AbilityId::SHODO_SAI,
    AbilityId::RAVENS_VEIL,
];
/// The HUD slots a discipline fills (Oracle B17: 0, 1, 2 and 5).
pub const DISCIPLINE_HUD: [u8; 4] = [0, 1, 2, 5];
/// Switch Discipline's HUD slot.
pub const SWITCH_HUD: u8 = 3;
/// The other discipline's ability in the same HUD slot: the pair that learns and cools down
/// together.
#[must_use]
pub const fn counterpart(id: AbilityId) -> Option<AbilityId> {
    let mut at = 0;
    while at < KATANA.len() {
        if KATANA[at].0 == id.0 {
            return Some(SAI[at]);
        }
        if SAI[at].0 == id.0 {
            return Some(KATANA[at]);
        }
        at += 1;
    }
    None
}
pub const ECHO_SLASH: AbilityDef = ability_from_data(
    AbilityId::ECHO_SLASH,
    &data::KEZ_ECHO_SLASH,
);
pub const GRAPPLING_CLAW: AbilityDef = ability_from_data(
        AbilityId::GRAPPLING_CLAW,
        &data::KEZ_GRAPPLING_CLAW,
    )
    .with_block(BlockTiming::Impact);
/// Aghanim's Shard's `backstab_angle` decides only whether the impale stuns (from behind) or
/// roots. Not modelled: the angle for the Shard's bleed and lifesteal bonuses, which apply from
/// any side; `tests/kez.rs` pins this.
pub const KAZURAI_KATANA: AbilityDef = ability_from_data(
        AbilityId::KAZURAI_KATANA,
        &data::KEZ_KAZURAI_KATANA,
    )
    .with_block(BlockTiming::Cast)
    .with_attack_windup();
pub const SWITCH_DISCIPLINE: AbilityDef = ability_from_data(
        AbilityId::SWITCH_DISCIPLINE,
        &data::KEZ_SWITCH_WEAPONS,
    )
    .unstealable();
pub const RAPTOR_DANCE: AbilityDef = ability_from_data(
    AbilityId::RAPTOR_DANCE,
    &data::KEZ_RAPTOR_DANCE,
);
pub const FALCON_RUSH: AbilityDef = ability_from_data(
    AbilityId::FALCON_RUSH,
    &data::KEZ_FALCON_RUSH,
);
pub const TALON_TOSS: AbilityDef = ability_from_data(
    AbilityId::TALON_TOSS,
    &data::KEZ_TALON_TOSS,
);
pub const SHODO_SAI: AbilityDef = ability_from_data(
    AbilityId::SHODO_SAI,
    &data::KEZ_SHODO_SAI,
);
pub const RAVENS_VEIL: AbilityDef = ability_from_data(
    AbilityId::RAVENS_VEIL,
    &data::KEZ_RAVENS_VEIL,
);
pub const SHODO_SAI_PARRY_CANCEL: AbilityDef = ability_from_data(
    AbilityId::SHODO_SAI_PARRY_CANCEL,
    &data::KEZ_SHODO_SAI_PARRY_CANCEL,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::KEZ,
    key: data::NPC_DOTA_HERO_KEZ.key,
    unit: &KEZ,
    abilities: &[
        AbilityId::ECHO_SLASH,
        AbilityId::GRAPPLING_CLAW,
        AbilityId::KAZURAI_KATANA,
        AbilityId::SWITCH_DISCIPLINE,
        AbilityId::RAPTOR_DANCE,
        AbilityId::FALCON_RUSH,
        AbilityId::TALON_TOSS,
        AbilityId::SHODO_SAI,
        AbilityId::RAVENS_VEIL,
        AbilityId::SHODO_SAI_PARRY_CANCEL,
    ],
    innate: Some(AbilityId::SWITCH_DISCIPLINE),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    EffectDef {
    kept_through_death: true,
    ..buff(EffectId::KEZ_SAI_STANCE.0, "modifier_kez_sai_stance", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
},
    buff(EffectId::KEZ_KATANA_SWAP.0, "modifier_kez_switch_weapons_katana_bonus", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::katana_swap),
    buff(EffectId::KEZ_SAI_SWAP.0, "modifier_kez_switch_weapons_sai_bonus", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::sai_swap),
    buff(EffectId::KEZ_SWITCH_AGHS.0, "modifier_kez_switch_weapons_aghs", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::ECHO_SLASH_SLOW.0, "modifier_kez_echo_slash_tag_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::echo_slash_slow),
    dispellable_debuff(EffectId::GRAPPLING_CLAW_SLOW.0, "modifier_kez_grappling_claw_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::grappling_claw_slow),
    dispellable_debuff(EffectId::KAZURAI_BLEED.0, "modifier_kez_kazurai_katana_bleed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::RAPTOR_DANCE.0, "modifier_kez_raptor_dance", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::SILENCED.union(State::MUTED).union(State::DISARMED)),),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::FALCON_RUSH.0, "modifier_kez_falcon_rush", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::falcon_rush).with_states(StateRow::always(State::PHASED)),
    dispellable_debuff(EffectId::TALON_TOSS_SILENCE.0, "modifier_kez_talon_toss_silence", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::SILENCED)),
    EffectDef {
    strong_dispellable: true,
    ..crate::effect::debuff(EffectId::SHODO_SAI_MARK.0, "modifier_kez_shodo_sai_mark", crate::EffectPolicy {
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
    buff(EffectId::SHODO_SAI_PARRY.0, "modifier_kez_shodo_sai_parry", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::shodo_sai_parry).with_states(StateRow::always(State::DISARMED)),
    buff(EffectId::RAVENS_VEIL.0, "modifier_kez_ravens_veil_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::ravens_veil).with_states(StateRow::always(State::INVISIBLE)),
    dispellable_debuff(EffectId::RAVENS_VEIL_BLIND.0, "modifier_kez_ravens_veil_blind", crate::EffectPolicy {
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
        ECHO_SLASH,
        GRAPPLING_CLAW,
        KAZURAI_KATANA,
        SWITCH_DISCIPLINE,
        RAPTOR_DANCE,
        FALCON_RUSH,
        TALON_TOSS,
        SHODO_SAI,
        RAVENS_VEIL,
        SHODO_SAI_PARRY_CANCEL,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_KEZ,
    ability_data: data::ABILITY_ROWS,
};
