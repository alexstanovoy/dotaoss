unit!(550);

const fn horror_unit(row: ScriptData, lesser: bool) -> UnitDef {
    let base_hp = data::BEX_COSMIC_HORRORS.value("horror_health").at(0).int();
    let dmg_min = data::BEX_COSMIC_HORRORS
        .value("horror_damage_min")
        .at(0)
        .int();
    let dmg_max = data::BEX_COSMIC_HORRORS
        .value("horror_damage_max")
        .at(0)
        .int();
    let gold_min = data::BEX_COSMIC_HORRORS
        .value("horror_gold_bounty_min")
        .at(0)
        .int();
    let gold_max = data::BEX_COSMIC_HORRORS
        .value("horror_gold_bounty_max")
        .at(0)
        .int();
    let xp = data::BEX_COSMIC_HORRORS
        .value("horror_xp_bounty")
        .at(0)
        .int();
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
    UnitDef {
        template: crate::Template::Unit(row.key),
        kind: UnitKind::CreepNeutral,
        max_hp,
        max_mana: row.first("StatusMana").int(),
        damage,
        damage_spread,
        attack_range: row.first("AttackRange").int(),
        acquisition: row.first("AttackAcquisitionRange").int(),
        attack_time: row.first("AttackRate").0 as u32,
        attack_speed: 100,
        attack_point: row.first("AttackAnimationPoint").0 as u32,
        attack_backswing: 500,
        armor: row.first("ArmorPhysical").int(),
        magic_resist_pct: row.first("MagicalResistance").int(),
        move_speed: row.first("MovementSpeed").int(),
        turn_rate: rules::TURN_RATE_BRADS,
        day_vision: row.first("VisionDaytimeRange").int(),
        night_vision: row.first("VisionNighttimeRange").int(),
        collision: rules::RANGED_CREEP_COLLISION,
        bound: rules::RANGED_CREEP_BOUND,
        bounty_gold,
        bounty_xp,
        ..crate::unit::BARE_UNIT
    }
}

pub const BEX_COSMIC_HORROR_UNIT: UnitDef =
    horror_unit(crate::unit_data::BEX_COSMIC_HORROR_UNIT, false);

pub const BEX_COSMIC_HORROR_LESSER_UNIT: UnitDef =
    horror_unit(crate::unit_data::BEX_COSMIC_HORROR_LESSER_UNIT, true);

const fn tendril_unit(row: ScriptData) -> UnitDef {
    UnitDef {
        template: crate::Template::Unit(row.key),
        kind: UnitKind::Ward,
        max_hp: data::BEX_TENDRIL.value("tentacle_health").at(0).int(),
        max_mana: 0,
        armor: row.first("ArmorPhysical").int(),
        magic_resist_pct: row.first("MagicalResistance").int(),
        move_speed: row.first("MovementSpeed").int(),
        turn_rate: rules::TURN_RATE_BRADS,
        day_vision: row.first("VisionDaytimeRange").int(),
        night_vision: row.first("VisionNighttimeRange").int(),
        collision: rules::HERO_COLLISION,
        bound: rules::HERO_BOUND,
        bounty_gold: GoldRange::new(
            row.first("BountyGoldMin").int(),
            row.first("BountyGoldMax").int(),
        ),
        bounty_xp: row.first("BountyXP").int(),
        hit_count: Some(crate::HitCount::pips(false)),
        spell_immune: true,
        blocks_camp: false,
        ..crate::unit::BARE_UNIT
    }
}

pub const BEX_TENDRIL_UNIT: UnitDef = tendril_unit(crate::unit_data::BEX_TENDRIL_UNIT);

abilities!(
    BEX_COSMIC_HORRORS,
    BEX_ELDRITCH_GRASP.with_at_an_enemy(false),
    BEX_SHRIEK,
    BEX_TENDRIL.with_scepter(true).with_hidden(false),
    BEX_SHRIEK_STOP,
    BEX_HOWLING_MASS,
    BEX_ENGORGE,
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
        BEX_SHRIEK_STOP,
        BEX_HOWLING_MASS,
        BEX_ENGORGE,
        BEX_MADNESS,
    ],
    BEX_MADNESS,
    None
);

hero_entry!(HERO_DEF, ABILITIES, EFFECTS);
