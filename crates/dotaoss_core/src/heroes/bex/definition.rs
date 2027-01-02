pub const BEX: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_BEX, 550);
const fn horror_unit(base: UnitDef, lesser: bool) -> UnitDef {
    let v = &data::BEX_COSMIC_HORRORS_V;
    let base_hp = v.horror_health.first().int();
    let dmg_min = v.horror_damage_min.first().int();
    let dmg_max = v.horror_damage_max.first().int();
    let gold_min = v.horror_gold_bounty_min.first().int();
    let gold_max = v.horror_gold_bounty_max.first().int();
    let xp = v.horror_xp_bounty.first().int();
    let (max_hp, damage, damage_spread, bounty_gold, bounty_xp) = if lesser {
        (
            base_hp / 2,
            dmg_min / 2,
            (dmg_max - dmg_min) / 2,
            GoldRange::new(gold_min / 2, gold_max / 2),
            xp / 2,
        )
    } else {
        (base_hp, dmg_min, dmg_max - dmg_min, GoldRange::new(gold_min, gold_max), xp)
    };
    base.with_kind(UnitKind::CreepNeutral)
        .with_max_hp(max_hp)
        .with_damage(damage, damage_spread)
        .with_attack_backswing(500)
        .with_bounty_gold(bounty_gold)
        .with_bounty_xp(bounty_xp)
}
pub const BEX_COSMIC_HORROR_UNIT: UnitDef = horror_unit(
    crate::unit_data::BEX_COSMIC_HORROR_DEF,
    false,
);
pub const BEX_COSMIC_HORROR_LESSER_UNIT: UnitDef = horror_unit(
    crate::unit_data::BEX_COSMIC_HORROR_LESSER_DEF,
    true,
);
/// How long a strike a mad unit aims at itself is on its way.
pub const SELF_STRIKE_TICKS: u32 = data::BEX_MADNESS_V
    .fake_self_attack_lifetime
    .first()
    .secs()
    .ticks();
pub const BEX_TENDRIL_UNIT: UnitDef = crate::unit_data::BEX_TENDRIL_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(data::BEX_TENDRIL_V.tentacle_health.first().int())
    .with_turn_rate(rules::TURN_RATE_BRADS)
    .with_hit_count(Some(crate::HitCount::pips(false)))
    .with_spell_immune(true)
    .with_blocks_camp(false)
    .with_takes_orders(false);
pub const BEX_COSMIC_HORRORS: AbilityDef = ability_from_data(
    AbilityId::BEX_COSMIC_HORRORS,
    &data::BEX_COSMIC_HORRORS,
);
pub const BEX_ELDRITCH_GRASP: AbilityDef = ability_from_data(
        AbilityId::BEX_ELDRITCH_GRASP,
        &data::BEX_ELDRITCH_GRASP,
    )
    .with_at_an_enemy(false);
pub const BEX_SHRIEK: AbilityDef = ability_from_data(
    AbilityId::BEX_SHRIEK,
    &data::BEX_SHRIEK,
);
pub const BEX_TENDRIL: AbilityDef = ability_from_data(
        AbilityId::BEX_TENDRIL,
        &data::BEX_TENDRIL,
    )
    .with_scepter(true)
    .with_hidden(false);
pub const BEX_SHRIEK_STOP: AbilityDef = ability_from_data(
        AbilityId::BEX_SHRIEK_STOP,
        &data::BEX_SHRIEK_STOP,
    )
    .with_hidden(false);
pub const BEX_HOWLING_MASS: AbilityDef = ability_from_data(
    AbilityId::BEX_HOWLING_MASS,
    &data::BEX_HOWLING_MASS,
);
pub const BEX_ENGORGE: AbilityDef = ability_from_data(
        AbilityId::BEX_ENGORGE,
        &data::BEX_ENGORGE,
    )
    .with_hidden(false);
pub const BEX_MADNESS: AbilityDef = ability_from_data(
        AbilityId::BEX_MADNESS,
        &data::BEX_MADNESS,
    )
    .with_granted_at(1);
pub const BEX_TENDRIL_STRIKE: AbilityDef = ability_from_data(
    AbilityId::BEX_TENDRIL_STRIKE,
    &data::BEX_TENDRIL_STRIKE,
);
pub const ABILITIES: &[AbilityDef] = &[
    BEX_COSMIC_HORRORS,
    BEX_ELDRITCH_GRASP,
    BEX_SHRIEK,
    BEX_TENDRIL,
    BEX_SHRIEK_STOP,
    BEX_HOWLING_MASS,
    BEX_ENGORGE,
    BEX_MADNESS,
    BEX_TENDRIL_STRIKE,
];
pub const EFFECTS: &[EffectDef] = &[
    hidden(EffectId::BEX_MADNESS_INTRINSIC.0, "modifier_bex_madness_intrinsic", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    strong_debuff(EffectId::BEX_MADNESS_TRACKER.0, "modifier_bex_madness_tracker", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::Stacks { most: u16::MAX },
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::madness_tracker),
    strong_debuff(EffectId::BEX_MADNESS_DEBUFF.0, "modifier_bex_madness_debuff", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_steers_movement().with_stat(stats::madness_debuff).with_states(StateRow::always(State::SILENCED.union(State::MUTED))),
    dispellable_debuff(EffectId::BEX_COSMIC_HORRORS_ROOTED.0, "modifier_bex_cosmic_horrors_rooted", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::ROOTED)),
    hidden(EffectId::BEX_COSMIC_HORROR_BEHAVIOR.0, "modifier_bex_cosmic_horror_behavior", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::cosmic_horror_behavior).with_stats_read_source(),
    buff(EffectId::BEX_ELDRITCH_GRASP.0, "modifier_bex_eldritch_grasp", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::BEX_ELDRITCH_GRASP_LATCH.0, "modifier_bex_eldritch_grasp_latch", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::eldritch_grasp_latch).with_caster_sight(200, true),
    debuff(EffectId::BEX_ELDRITCH_GRASP_PULL.0, "modifier_bex_eldritch_grasp_pull", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::PHASED)),
    buff(EffectId::BEX_SHRIEK.0, "modifier_bex_shriek", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::DISARMED)),
    buff(EffectId::BEX_SHRIEK_RADIAL.0, "modifier_bex_shriek_radial", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::BEX_HOWLING_MASS_TRANSFORM.0, "modifier_bex_howling_mass_transform", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::DISARMED)),
    buff(EffectId::BEX_HOWLING_MASS.0, "modifier_bex_howling_mass", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::howling_mass).with_states(StateRow::always(
                State::DISARMED.union(State::PHASED).union(State::FLYING_MOVEMENT),
            ),),
    hidden(EffectId::BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER.0, "modifier_bex_howling_mass_horror_retaliate_tracker", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    buff(EffectId::BEX_ENGORGE.0, "modifier_bex_engorge", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    debuff(EffectId::BEX_ENGORGE_VICTIM.0, "modifier_bex_engorge_victim", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Fixed,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(
                State::OUT_OF_GAME
                    .union(State::INVULNERABLE)
                    .union(State::STUNNED)
                    .union(State::HIDDEN_BODY),
            ),),
    debuff(EffectId::BEX_HOWLING_MASS_EJECTION_KNOCKBACK.0, "modifier_bex_howling_mass_ejection_knockback", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_states(StateRow::always(State::STUNNED.union(State::PHASED))),
    hidden(EffectId::BEX_TENDRIL_BEHAVIOR.0, "modifier_bex_tendril_behavior", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Endless,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}),
    dispellable_debuff(EffectId::BEX_TENDRIL_SLOW.0, "modifier_bex_tendril_slow", crate::EffectPolicy {
    stack: crate::StackPolicy::Replace,
    count: crate::Count::None,
    clock: crate::Clock::Timed,
    illusions: crate::Inherit::No,
    breaks: crate::BreakPolicy::GateTrigger,
    resist: crate::Resist::Scaled,
    immunity: crate::ImmunityPolicy::AsInflictor,
    beat: crate::TickSchedule::AfterInterval,
}).with_stat(stats::tendril_slow),
];
pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::BEX,
    key: "npc_dota_hero_bex",
    unit: &BEX,
    abilities: &[
        AbilityId::BEX_COSMIC_HORRORS,
        AbilityId::BEX_ELDRITCH_GRASP,
        AbilityId::BEX_SHRIEK,
        AbilityId::BEX_TENDRIL,
        AbilityId::BEX_HOWLING_MASS,
        AbilityId::BEX_MADNESS,
    ],
    innate: Some(AbilityId::BEX_MADNESS),
    talents: None,
};
pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: ABILITIES,
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_BEX,
    ability_data: data::ABILITY_ROWS,
};
