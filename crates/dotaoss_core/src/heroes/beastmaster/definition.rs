unit!(700);

const fn regen_per_tick(tenths_per_sec: i32) -> Fixed {
    Fixed {
        raw: (tenths_per_sec * Fixed::from_int(1).raw) / (10 * rules::TICKS_PER_SECOND as i32),
    }
}

const fn razorback_unit(level: usize) -> UnitDef {
    let hp = data::BEASTMASTER_SUMMON_RAZORBACK
        .value("boar_base_max_health")
        .at(level)
        .int();
    let dmg = data::BEASTMASTER_SUMMON_RAZORBACK
        .value("boar_base_damage")
        .at(level)
        .int();
    let ms = data::BEASTMASTER_SUMMON_RAZORBACK
        .value("boar_base_movespeed")
        .at(level)
        .int();
    let xp = data::BEASTMASTER_SUMMON_RAZORBACK
        .value("boar_base_xp_bounty")
        .at(level)
        .int();
    UnitDef {
        template: crate::Template::Unit("npc_dota_beastmaster_boar"),
        kind: UnitKind::CreepNeutral,
        max_hp: hp,
        hp_regen: regen_per_tick(15),
        max_mana: 0,
        damage: dmg,
        damage_spread: 0,
        attack_range: 550,
        acquisition: 600,
        attack_time: 1350,
        attack_speed: 100,
        attack_point: 500,
        attack_backswing: 500,
        projectile_speed: Some(1500),
        armor: 1,
        magic_resist_pct: 0,
        move_speed: ms,
        turn_rate: crate::turn_rate_brads(crate::Dec::of("0.6")), // KV of `npc_dota_beastmaster_boar`
        day_vision: 1400,
        night_vision: 800,
        collision: rules::MELEE_CREEP_COLLISION,
        bound: rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange { min: 26, max: 38 },
        bounty_xp: xp,
        ..crate::unit::BARE_UNIT
    }
}

pub const RAZORBACK_UNITS: [UnitDef; 4] = [
    razorback_unit(0),
    razorback_unit(1),
    razorback_unit(2),
    razorback_unit(3),
];

const fn raptor_unit(level: usize) -> UnitDef {
    let hp = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_max_health")
        .at(level)
        .int();
    let gold = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_gold_bounty")
        .at(level)
        .int();
    let xp = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_xp_bounty")
        .at(level)
        .int();
    let mr = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_magic_resist")
        .at(level)
        .int();
    let vision = data::BEASTMASTER_SUMMON_RAPTOR
        .value("hawk_base_vision_range")
        .at(level)
        .int();
    let ms = data::BEASTMASTER_SUMMON_RAPTOR
        .value("min_move_speed")
        .at(0)
        .int();
    UnitDef {
        template: crate::Template::Unit("npc_dota_beastmaster_hawk"),
        kind: UnitKind::CreepNeutral,
        max_hp: hp,
        hp_regen: regen_per_tick(15),
        max_mana: 0,
        damage: 0,
        damage_spread: 0,
        attack_range: 0,
        acquisition: 0,
        attack_time: 1700,
        attack_speed: 100,
        attack_point: 300,
        attack_backswing: 500,
        armor: 6,
        magic_resist_pct: mr,
        move_speed: ms,
        turn_rate: crate::turn_rate_brads(crate::Dec::of("0.6")), // KV 0.6 of the family (`npc_dota_beastmaster_hawk`)
        day_vision: vision,
        night_vision: vision,
        collision: rules::MELEE_CREEP_COLLISION,
        bound: rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange::exactly(gold),
        bounty_xp: xp,
        ..crate::unit::BARE_UNIT
    }
}

pub const RAPTOR_UNITS: [UnitDef; 4] = [
    raptor_unit(0),
    raptor_unit(1),
    raptor_unit(2),
    raptor_unit(3),
];

pub const THUNDERHIDE_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_beastmaster_thunderhide"),
    kind: UnitKind::CreepNeutral,
    ancient: true,
    creep_hero: true,
    max_hp: data::BEASTMASTER_SUMMON_THUNDERHIDE
        .value("thunderhide_base_max_health")
        .at(0)
        .int(),
    hp_regen: regen_per_tick(5),
    max_mana: 400,
    mana_regen: regen_per_tick(10),
    damage: data::BEASTMASTER_SUMMON_THUNDERHIDE
        .value("thunderhide_base_damage")
        .at(0)
        .int(),
    damage_spread: 0,
    attack_range: 525,
    acquisition: 525,
    attack_time: 1250,
    attack_speed: 120,
    attack_point: 300,
    attack_backswing: 500,
    projectile_speed: Some(1500),
    armor: 7,
    magic_resist_pct: 30,
    move_speed: data::BEASTMASTER_SUMMON_THUNDERHIDE
        .value("thunderhide_base_movespeed")
        .at(0)
        .int(),
    turn_rate: rules::FAST_TURN_RATE_BRADS, // KV 0.9 of `npc_dota_beastmaster_thunderhide`
    day_vision: 1400,
    night_vision: 800,
    collision: rules::HERO_COLLISION,
    bound: rules::HERO_BOUND,
    bounty_gold: GoldRange::exactly(175),
    bounty_xp: data::BEASTMASTER_SUMMON_THUNDERHIDE
        .value("thunderhide_base_xp_bounty")
        .at(0)
        .int(),
    ..crate::unit::BARE_UNIT
};

abilities!(
    imported,
    INNER_BEAST.with_granted_at(1),
    SUMMON_THUNDERHIDE.with_scepter(true).with_hidden(false),
    PRIMAL_ROAR.with_block(BlockTiming::Cast),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        WILD_AXES,
        SUMMON_RAZORBACK,
        SUMMON_RAPTOR,
        SUMMON_THUNDERHIDE,
        PRIMAL_ROAR,
        INNER_BEAST,
    ],
    INNER_BEAST,
    None
);

const EFFECTS: &[EffectDef] = &[
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, WILD_AXES_AMP)
    },
    effect!(dispellable_debuff, BOAR_POISON).with_stat(stats::boar_poison),
    effect!(dispellable_debuff, RAPTOR_ROOT),
    effect!(buff, INNER_BEAST).with_stat(stats::inner_beast),
    effect!(gathered, THUNDERHIDE_DRUM).with_stat(stats::thunderhide_drum),
    effect!(dispellable_debuff, THUNDERHIDE_SLAM).with_stat(stats::thunderhide_slam),
    effect!(dispellable_debuff, PRIMAL_ROAR_SLOW).with_stat(stats::primal_roar_slow),
    EffectDef {
        dispellable: true,
        ..effect!(buff, PRIMAL_ROAR_SPEED)
    }
    .with_stat(stats::primal_roar_speed),
];

hero_entry!(
    HERO_DEF,
    &[
        WILD_AXES,
        SUMMON_RAZORBACK,
        SUMMON_RAPTOR,
        SUMMON_THUNDERHIDE,
        PRIMAL_ROAR,
        INNER_BEAST,
    ],
    EFFECTS,
);
