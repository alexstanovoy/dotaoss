pub const LONE_DRUID: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_LONE_DRUID,
    540,
);
/// `npc_dota_lone_druid_bear1` from `npc_units.txt`, its health, attack time, armor, magic
/// resistance and speed as Summon Spirit Bear's values give them. It starts with no attributes
/// and gains 4.5 / 4.5 / 0.5 per druid level; universal, so its primary attribute is absent.
/// The script has no attack backswing, so the rest of the 1.5 s attack time is used.
pub const SPIRIT_BEAR_UNIT: UnitDef = crate::unit_data::LONE_DRUID_BEAR_1_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_creep_hero(true)
    .with_attributes(Attributes::ZERO, None)
    .with_max_hp(data::LONE_DRUID_SPIRIT_BEAR_V.bear_hp.first().int())
    .with_attack_time(data::LONE_DRUID_SPIRIT_BEAR_V.bear_bat.first().0 as u32)
    .with_attack_backswing(570)
    .with_armor(data::LONE_DRUID_SPIRIT_BEAR_V.bear_armor.first().int())
    .with_magic_resist_pct(
        data::LONE_DRUID_SPIRIT_BEAR_V.bear_magic_resistance.first().int(),
    )
    .with_move_speed(data::LONE_DRUID_SPIRIT_BEAR_V.bear_movespeed.first().int())
    .with_per_level(Growth {
        attributes: crate::AttributeGain {
            strength: dotaoss_data::heroes::companion_abilities::SPIRIT_BEAR_ATTR_GAIN.0,
            agility: dotaoss_data::heroes::companion_abilities::SPIRIT_BEAR_ATTR_GAIN.1,
            intelligence: dotaoss_data::heroes::companion_abilities::SPIRIT_BEAR_ATTR_GAIN.2,
        },
        ..crate::unit::NO_GROWTH
    });
pub const ENTANGLE: AbilityDef = ability_from_data(
    AbilityId::LONE_DRUID_ENTANGLE,
    &data::LONE_DRUID_ENTANGLE,
);
pub const SPIRIT_LINK: AbilityDef = ability_from_data(
    AbilityId::LONE_DRUID_SPIRIT_LINK,
    &data::LONE_DRUID_SPIRIT_LINK,
);
pub const SAVAGE_ROAR: AbilityDef = ability_from_data(
    AbilityId::LONE_DRUID_SAVAGE_ROAR,
    &data::LONE_DRUID_SAVAGE_ROAR,
);
pub const SPIRIT_BEAR: AbilityDef = ability_from_data(
        AbilityId::SPIRIT_BEAR,
        &data::LONE_DRUID_SPIRIT_BEAR,
    )
    .with_granted_at(1)
    .unstealable();
pub const TRUE_FORM: AbilityDef = ability_from_data(
    AbilityId::LONE_DRUID_TRUE_FORM,
    &data::LONE_DRUID_TRUE_FORM,
);
pub use dotaoss_data::heroes::companion_abilities::{
    LONE_DRUID_SAVAGE_ROAR_BEAR, LONE_DRUID_SAVAGE_ROAR_BEAR_BONUS_SPEED,
    LONE_DRUID_SAVAGE_ROAR_BEAR_DURATION, LONE_DRUID_SAVAGE_ROAR_BEAR_RADIUS,
    LONE_DRUID_SPIRIT_BEAR_DEMOLISH, LONE_DRUID_SPIRIT_BEAR_DEMOLISH_BONUS,
    LONE_DRUID_SPIRIT_BEAR_ENTANGLE, LONE_DRUID_SPIRIT_BEAR_ENTANGLED_BONUS,
    LONE_DRUID_SPIRIT_BEAR_RETURN, LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK,
    LONE_DRUID_SPIRIT_BEAR_SUMMON_DRUID, SPECIAL_BONUS_HP_500, SPIRIT_BEAR_TALENTS,
};
pub const SPIRIT_BEAR_RETURN: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_RETURN,
    &LONE_DRUID_SPIRIT_BEAR_RETURN,
);
pub const SPIRIT_BEAR_SUMMON_DRUID: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_SUMMON_DRUID,
    &LONE_DRUID_SPIRIT_BEAR_SUMMON_DRUID,
);
pub const SPIRIT_BEAR_ENTANGLE: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_ENTANGLE,
    &LONE_DRUID_SPIRIT_BEAR_ENTANGLE,
);
pub const SAVAGE_ROAR_BEAR: AbilityDef = ability_from_data(
    AbilityId::SAVAGE_ROAR_BEAR,
    &LONE_DRUID_SAVAGE_ROAR_BEAR,
);
pub const SPIRIT_BEAR_DEMOLISH: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_DEMOLISH,
    &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
);
pub const SPIRIT_BEAR_SPIRIT_LINK: AbilityDef = ability_from_data(
    AbilityId::SPIRIT_BEAR_SPIRIT_LINK,
    &LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK,
);
/// Spirit Bear's own Aghanim's Shard ability: Fetch. Visibility and castability are gated on
/// the bear's own consumed Shard rather than the druid's seat upgrades.
pub const SPIRIT_BEAR_FETCH: AbilityDef = ability_from_data(
        AbilityId::SPIRIT_BEAR_FETCH,
        &data::LONE_DRUID_SPIRIT_BEAR_FETCH,
    )
    .with_block(BlockTiming::Cast);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::LONE_DRUID,
    key: data::NPC_DOTA_HERO_LONE_DRUID.key,
    unit: &LONE_DRUID,
    abilities: &[
        AbilityId::LONE_DRUID_ENTANGLE,
        AbilityId::LONE_DRUID_SPIRIT_LINK,
        AbilityId::LONE_DRUID_SAVAGE_ROAR,
        AbilityId::SPIRIT_BEAR,
        AbilityId::LONE_DRUID_TRUE_FORM,
    ],
    innate: Some(AbilityId::SPIRIT_BEAR),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::LONE_DRUID_ENTANGLED.0, "modifier_lone_druid_spirit_bear_entangle_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::ImmediateAndFinal,
}).with_states(crate::StateRow::always(crate::State::ROOTED)),
    buff(EffectId::LONE_DRUID_ENTANGLE_BUFF.0, "modifier_lone_druid_entangle_buff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    EffectDef {
    dynamic_allegiance: true,
    ..dispellable_debuff(EffectId::LONE_DRUID_SAVAGE_ROAR_FEAR.0, "modifier_lone_druid_savage_roar", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::StatesHeldOff,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::savage_roar),
    buff(EffectId::LONE_DRUID_SPIRIT_LINK_SPEED.0, "modifier_lone_druid_spirit_link", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::spirit_link_speed),
    buff(EffectId::LONE_DRUID_TRUE_FORM.0, "modifier_lone_druid_true_form", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::true_form),
    buff(EffectId::LONE_DRUID_TRUE_FORM_TRANSFORM.0, "modifier_lone_druid_true_form_transform", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(crate::State::STUNNED)),
    debuff(EffectId::LONE_DRUID_ENTANGLE_COUNTER.0, "modifier_lone_druid_entangle_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::Pierces,
    beat: crate::TickSchedule::AfterInterval,
}),
    fleeting(EffectId::LONE_DRUID_RABID.0, "modifier_lone_druid_rabid", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::rabid),
    buff(EffectId::SPIRIT_BEAR_RETURN.0, "modifier_lone_druid_spirit_bear_return", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Unverified,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::LONE_DRUID_STORED_SPIRIT.0, "modifier_lone_druid_summon_druid_death_deferral", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(crate::StateRow::always(
                crate::State::OUT_OF_GAME
                    .union(crate::State::HIDDEN_BODY)
                    .union(crate::State::TRUESIGHT_IMMUNE)
                    .union(crate::State::INVISIBLE)
                    .union(crate::State::INVULNERABLE)
                    .union(crate::State::ETHEREAL)
                    .union(crate::State::PHASED)
                    .union(crate::State::DISARMED)
                    .union(crate::State::MUTED)
                    .union(crate::State::ROOTED),
            ),),
    EffectDef {
    dynamic_allegiance: true,
    ..dispellable_debuff(EffectId::SPIRIT_BEAR_FETCH.0, "modifier_lone_druid_spirit_bear_fetch", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_states(crate::StateRow::always(crate::State::ROOTED.union(crate::State::PHASED)),),
    buff(EffectId::SPIRIT_BEAR_FETCH_SELF.0, "modifier_lone_druid_spirit_bear_fetch_self", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_steers_movement().with_states(crate::StateRow::always(crate::State::SILENCED.union(crate::State::DISARMED)),).with_stat(stats::spirit_bear_fetch_self),
];
const EXTRA_ROWS: [&AbilityData; 7] = [
    &LONE_DRUID_SPIRIT_BEAR_RETURN,
    &LONE_DRUID_SPIRIT_BEAR_ENTANGLE,
    &LONE_DRUID_SAVAGE_ROAR_BEAR,
    &LONE_DRUID_SPIRIT_BEAR_DEMOLISH,
    &LONE_DRUID_SPIRIT_BEAR_SPIRIT_LINK,
    &SPECIAL_BONUS_HP_500,
    &LONE_DRUID_SPIRIT_BEAR_SUMMON_DRUID,
];
const ABILITY_DATA: [&AbilityData; data::ABILITY_ROWS.len() + EXTRA_ROWS.len()] = {
    let mut out = [&AbilityData::DEFAULT; data::ABILITY_ROWS.len() + EXTRA_ROWS.len()];
    let mut i = 0;
    while i < data::ABILITY_ROWS.len() {
        out[i] = data::ABILITY_ROWS[i];
        i += 1;
    }
    let mut j = 0;
    while j < EXTRA_ROWS.len() {
        out[i + j] = EXTRA_ROWS[j];
        j += 1;
    }
    out
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        ENTANGLE,
        SPIRIT_LINK,
        SAVAGE_ROAR,
        SPIRIT_BEAR,
        TRUE_FORM,
        SPIRIT_BEAR_RETURN,
        SPIRIT_BEAR_ENTANGLE,
        SAVAGE_ROAR_BEAR,
        SPIRIT_BEAR_DEMOLISH,
        SPIRIT_BEAR_SPIRIT_LINK,
        SPIRIT_BEAR_SUMMON_DRUID,
        SPIRIT_BEAR_FETCH,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_LONE_DRUID,
    ability_data: &ABILITY_DATA,
};
