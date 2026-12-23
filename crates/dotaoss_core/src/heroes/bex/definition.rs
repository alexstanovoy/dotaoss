unit!(550);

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
        (
            base_hp,
            dmg_min,
            dmg_max - dmg_min,
            GoldRange::new(gold_min, gold_max),
            xp,
        )
    };
    base.with_kind(UnitKind::CreepNeutral)
        .with_max_hp(max_hp)
        .with_damage(damage, damage_spread)
        .with_attack_backswing(500)
        .with_bounty_gold(bounty_gold)
        .with_bounty_xp(bounty_xp)
}

pub const BEX_COSMIC_HORROR_UNIT: UnitDef =
    horror_unit(crate::unit_data::BEX_COSMIC_HORROR_DEF, false);

pub const BEX_COSMIC_HORROR_LESSER_UNIT: UnitDef =
    horror_unit(crate::unit_data::BEX_COSMIC_HORROR_LESSER_DEF, true);

/// How long a strike a mad unit aims at itself is on its way.
pub const SELF_STRIKE_TICKS: u32 = data::BEX_MADNESS
    .value("fake_self_attack_lifetime")
    .at(0)
    .secs()
    .ticks();

pub const BEX_TENDRIL_UNIT: UnitDef = crate::unit_data::BEX_TENDRIL_DEF
    .with_kind(UnitKind::Ward)
    .with_max_hp(data::BEX_TENDRIL_V.tentacle_health.first().int())
    .with_turn_rate(rules::TURN_RATE_BRADS)
    .with_hit_count(Some(crate::HitCount::pips(false)))
    .with_spell_immune(true)
    .with_blocks_camp(false);

abilities!(
    BEX_COSMIC_HORRORS,
    BEX_ELDRITCH_GRASP.with_at_an_enemy(false),
    BEX_SHRIEK,
    BEX_TENDRIL.with_scepter(true).with_hidden(false),
    BEX_SHRIEK_STOP.with_hidden(false),
    BEX_HOWLING_MASS,
    BEX_ENGORGE.with_hidden(false),
    BEX_MADNESS.with_granted_at(1),
    BEX_TENDRIL_STRIKE,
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
    effect!(hidden, BEX_MADNESS_INTRINSIC),
    effect!(strong_debuff, BEX_MADNESS_TRACKER)
        .with_fixed_duration()
        .with_stat(stats::madness_tracker),
    effect!(strong_debuff, BEX_MADNESS_DEBUFF)
        .with_stat(stats::madness_debuff)
        .with_states(StateRow::always(State::SILENCED.union(State::MUTED))),
    effect!(dispellable_debuff, BEX_COSMIC_HORRORS_ROOTED)
        .with_states(StateRow::always(State::ROOTED)),
    effect!(hidden, BEX_COSMIC_HORROR_BEHAVIOR).with_stat(stats::cosmic_horror_behavior),
    effect!(buff, BEX_ELDRITCH_GRASP).with_fixed_duration(),
    effect!(debuff, BEX_ELDRITCH_GRASP_LATCH)
        .with_fixed_duration()
        .with_stat(stats::eldritch_grasp_latch)
        .with_caster_sight(200, true),
    effect!(debuff, BEX_ELDRITCH_GRASP_PULL)
        .with_fixed_duration()
        .with_states(StateRow::always(State::PHASED)),
    effect!(buff, BEX_SHRIEK)
        .with_fixed_duration()
        .with_states(StateRow::always(State::DISARMED)),
    effect!(buff, BEX_SHRIEK_RADIAL).with_fixed_duration(),
    effect!(buff, BEX_HOWLING_MASS_TRANSFORM)
        .with_fixed_duration()
        .with_states(StateRow::always(State::DISARMED)),
    effect!(buff, BEX_HOWLING_MASS)
        .with_fixed_duration()
        .with_stat(stats::howling_mass)
        .with_states(StateRow::always(
            State::DISARMED
                .union(State::PHASED)
                .union(State::FLYING_MOVEMENT),
        )),
    effect!(hidden, BEX_HOWLING_MASS_HORROR_RETALIATE_TRACKER).with_fixed_duration(),
    effect!(buff, BEX_ENGORGE).with_fixed_duration(),
    effect!(debuff, BEX_ENGORGE_VICTIM)
        .with_fixed_duration()
        .with_states(StateRow::always(
            State::OUT_OF_GAME
                .union(State::INVULNERABLE)
                .union(State::STUNNED)
                .union(State::HIDDEN_BODY),
        )),
    effect!(debuff, BEX_HOWLING_MASS_EJECTION_KNOCKBACK)
        .with_states(StateRow::always(State::STUNNED.union(State::PHASED))),
    effect!(hidden, BEX_TENDRIL_BEHAVIOR),
    effect!(dispellable_debuff, BEX_TENDRIL_SLOW).with_stat(stats::tendril_slow),
];

pub const HERO_DEF: HeroDef = hero_def!(
    registry,
    [
        BEX_COSMIC_HORRORS,
        BEX_ELDRITCH_GRASP,
        BEX_SHRIEK,
        BEX_TENDRIL,
        BEX_HOWLING_MASS,
        BEX_MADNESS,
    ],
    BEX_MADNESS,
    None
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
