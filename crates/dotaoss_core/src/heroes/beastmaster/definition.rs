pub const BEASTMASTER: UnitDef = unit_from_hero_data(
    &data::NPC_DOTA_HERO_BEASTMASTER,
    700,
);
const fn razorback_unit(level: usize) -> UnitDef {
    let v = &data::BEASTMASTER_SUMMON_RAZORBACK_V;
    crate::unit_data::BEASTMASTER_BOAR_DEF
        .with_kind(UnitKind::CreepNeutral)
        .with_max_hp(v.boar_base_max_health.at(level).int())
        .with_damage(v.boar_base_damage.at(level).int(), 0)
        .with_attack_backswing(500)
        .with_move_speed(v.boar_base_movespeed.at(level).int())
        .with_bounty_xp(v.boar_base_xp_bounty.at(level).int())
}
pub const RAZORBACK_UNITS: [UnitDef; 4] = [
    razorback_unit(0),
    razorback_unit(1),
    razorback_unit(2),
    razorback_unit(3),
];
const fn raptor_unit(level: usize) -> UnitDef {
    let v = &data::BEASTMASTER_SUMMON_RAPTOR_V;
    let vision = v.hawk_base_vision_range.at(level).int();
    crate::unit_data::BEASTMASTER_HAWK_DEF
        .with_kind(UnitKind::CreepNeutral)
        .with_max_hp(v.hawk_base_max_health.at(level).int())
        .with_magic_resist_pct(v.hawk_base_magic_resist.at(level).int())
        .with_move_speed(v.min_move_speed.first().int())
        .with_vision(vision, vision)
        .with_flies(true)
        .with_bounty_gold(GoldRange::exactly(v.hawk_base_gold_bounty.at(level).int()))
        .with_bounty_xp(v.hawk_base_xp_bounty.at(level).int())
        .with_takes_orders(false)
}
pub const RAPTOR_UNITS: [UnitDef; 4] = [
    raptor_unit(0),
    raptor_unit(1),
    raptor_unit(2),
    raptor_unit(3),
];
pub const THUNDERHIDE_UNIT: UnitDef = crate::unit_data::BEASTMASTER_THUNDERHIDE_DEF
    .with_kind(UnitKind::CreepNeutral)
    .with_max_hp(
        data::BEASTMASTER_SUMMON_THUNDERHIDE_V.thunderhide_base_max_health.first().int(),
    )
    .with_damage(
        data::BEASTMASTER_SUMMON_THUNDERHIDE_V.thunderhide_base_damage.first().int(),
        0,
    )
    .with_attack_backswing(500)
    .with_move_speed(
        data::BEASTMASTER_SUMMON_THUNDERHIDE_V.thunderhide_base_movespeed.first().int(),
    )
    .with_bounty_xp(
        data::BEASTMASTER_SUMMON_THUNDERHIDE_V.thunderhide_base_xp_bounty.first().int(),
    );
pub const WILD_AXES: AbilityDef = ability_from_data(
    AbilityId::WILD_AXES,
    &data::BEASTMASTER_WILD_AXES,
);
pub const SUMMON_RAZORBACK: AbilityDef = ability_from_data(
    AbilityId::SUMMON_RAZORBACK,
    &data::BEASTMASTER_SUMMON_RAZORBACK,
);
pub const SUMMON_RAPTOR: AbilityDef = ability_from_data(
    AbilityId::SUMMON_RAPTOR,
    &data::BEASTMASTER_SUMMON_RAPTOR,
);
pub const INNER_BEAST: AbilityDef = ability_from_data(
        AbilityId::INNER_BEAST,
        &data::BEASTMASTER_INNER_BEAST,
    )
    .with_granted_at(1);
pub const SUMMON_THUNDERHIDE: AbilityDef = ability_from_data(
        AbilityId::SUMMON_THUNDERHIDE,
        &data::BEASTMASTER_SUMMON_THUNDERHIDE,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const PRIMAL_ROAR: AbilityDef = ability_from_data(
        AbilityId::PRIMAL_ROAR,
        &data::BEASTMASTER_PRIMAL_ROAR,
    )
    .with_block(BlockTiming::Cast);
pub const THUNDERHIDE_DRUM_ABILITY: AbilityDef = ability_from_data(
    THUNDERHIDE_DRUM,
    &data::BEASTMASTER_THUNDERHIDE_DRUM,
);
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BEASTMASTER,
    key: data::NPC_DOTA_HERO_BEASTMASTER.key,
    unit: &BEASTMASTER,
    abilities: &[
        AbilityId::WILD_AXES,
        AbilityId::SUMMON_RAZORBACK,
        AbilityId::SUMMON_RAPTOR,
        AbilityId::SUMMON_THUNDERHIDE,
        AbilityId::PRIMAL_ROAR,
        AbilityId::INNER_BEAST,
    ],
    innate: Some(AbilityId::INNER_BEAST),
    talents: None,
};
const EFFECTS: &[EffectDef] = &[
    dispellable_debuff(EffectId::WILD_AXES_AMP.0, "modifier_beastmaster_axe_stack_counter", crate::EffectPolicy {
    stack: crate::StackPolicy::PerSource,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::BOAR_POISON.0, "modifier_beastmaster_boar_poison_effect", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::boar_poison),
    dispellable_debuff(EffectId::RAPTOR_ROOT.0, "modifier_beastmaster_hawk_dive_root", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::INNER_BEAST.0, "modifier_beastmaster_inner_beast", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::inner_beast),
    gathered(EffectId::THUNDERHIDE_DRUM.0, "modifier_beastmaster_thunderhide_drum_aura", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::Yes,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::thunderhide_drum),
    dispellable_debuff(EffectId::THUNDERHIDE_SLAM.0, "modifier_beastmaster_thunderhide_slam", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::thunderhide_slam),
    dispellable_debuff(EffectId::PRIMAL_ROAR_SLOW.0, "modifier_beastmaster_primal_roar_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::primal_roar_slow),
    EffectDef {
    dispellable: true,
    ..buff(EffectId::PRIMAL_ROAR_SPEED.0, "modifier_beastmaster_primal_roar_speed", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
})
}.with_stat(stats::primal_roar_speed),
];
const ABILITY_DATA: [&crate::AbilityData; data::ABILITY_ROWS.len() + 3] = {
    let mut out = [&data::BEASTMASTER_WILD_AXES; data::ABILITY_ROWS.len() + 3];
    let mut i = 0;
    while i < data::ABILITY_ROWS.len() {
        out[i] = data::ABILITY_ROWS[i];
        i += 1;
    }
    out[data::ABILITY_ROWS.len()] = &data::BEASTMASTER_THUNDERHIDE_DRUM;
    out[data::ABILITY_ROWS.len() + 1] = &data::SPECIAL_BONUS_UNIQUE_BEASTMASTER_5;
    out[data::ABILITY_ROWS.len() + 2] = &data::SPECIAL_BONUS_UNIQUE_BEASTMASTER_6;
    out
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        WILD_AXES,
        SUMMON_RAZORBACK,
        SUMMON_RAPTOR,
        SUMMON_THUNDERHIDE,
        PRIMAL_ROAR,
        INNER_BEAST,
        THUNDERHIDE_DRUM_ABILITY,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BEASTMASTER,
    ability_data: &ABILITY_DATA,
};
