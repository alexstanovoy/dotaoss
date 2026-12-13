unit!(500);

const fn regen_per_tick(tenths_per_sec: i32) -> Fixed {
    Fixed {
        raw: (tenths_per_sec * Fixed::from_int(1).raw) / (10 * rules::TICKS_PER_SECOND as i32),
    }
}

const fn spiderling_unit(level: usize) -> UnitDef {
    let base_hp = data::BROODMOTHER_SPAWN_SPIDERLINGS
        .value("tooltip_spiderling_hp")
        .at(0)
        .int();
    let dmg_bonus = data::BROODMOTHER_SPAWN_SPIDERLINGS
        .value("damage_bonus")
        .at(level)
        .int();
    UnitDef {
        template: crate::Template::Unit("npc_dota_broodmother_spiderling"),
        kind: UnitKind::CreepNeutral,
        max_hp: base_hp,
        hp_regen: regen_per_tick(20),
        max_mana: 0,
        damage: 17 + dmg_bonus,
        damage_spread: 3,
        attack_range: 100,
        acquisition: 500,
        attack_time: 1600,
        attack_speed: 100,
        attack_point: 500,
        attack_backswing: 500,
        armor: 0,
        magic_resist_pct: 25,
        move_speed: 350,
        turn_rate: rules::TURN_RATE_BRADS,
        day_vision: 400,
        night_vision: 400,
        collision: rules::MELEE_CREEP_COLLISION,
        bound: rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange::exactly(9),
        bounty_xp: 9,
        ..crate::unit::BARE_UNIT
    }
}

pub const SPIDERLING_UNITS: [UnitDef; 3] =
    [spiderling_unit(0), spiderling_unit(1), spiderling_unit(2)];

pub const SPIDERITE_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_broodmother_spiderite"),
    kind: UnitKind::CreepNeutral,
    max_hp: 120,
    hp_regen: regen_per_tick(20),
    max_mana: 0,
    damage: 12,
    damage_spread: 1,
    attack_range: 100,
    acquisition: 500,
    attack_time: 1600,
    attack_speed: 100,
    attack_point: 500,
    attack_backswing: 500,
    armor: 0,
    magic_resist_pct: 25,
    move_speed: 350,
    turn_rate: rules::TURN_RATE_BRADS,
    day_vision: 400,
    night_vision: 400,
    collision: rules::MELEE_CREEP_COLLISION,
    bound: rules::MELEE_CREEP_BOUND,
    bounty_gold: GoldRange::exactly(3),
    bounty_xp: 3,
    ..crate::unit::BARE_UNIT
};

abilities!(INSATIABLE_HUNGER);

pub const WEB_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_broodmother_web"),
    kind: UnitKind::Ward,
    blocks_camp: false,
    max_hp: 1,
    invulnerable: true,
    ..crate::unit::BARE_UNIT
};

const DESTROY_SPIN_WEB: AbilityDef = AbilityDef {
    behavior: crate::ability::BARE_ABILITY.behavior.and(crate::Behavior::IMMEDIATE),
    id: AbilityId::DESTROY_SPIN_WEB,
    key: "broodmother_spin_web_destroy",
    passive: false,
    max_level: 1,
    granted_at: Some(1),
    ..crate::ability::BARE_ABILITY
};

abilities!(
    SPIN_WEB,
    INCAPACITATING_BITE,
    STICKY_SNARE
        .with_aim(Aim::Vector)
        .with_scepter(true)
        .with_hidden(false),
    SPIDERS_MILK.with_granted_at(1),
    SPAWN_SPIDERLINGS.with_block(BlockTiming::Cast),
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        INSATIABLE_HUNGER,
        SPIN_WEB,
        INCAPACITATING_BITE,
        STICKY_SNARE,
        SPAWN_SPIDERLINGS,
        SPIDERS_MILK,
    ],
    SPIDERS_MILK,
    None
);

const EFFECTS: &[EffectDef] = &[
    effect!(buff, INSATIABLE_HUNGER).with_stat(stats::insatiable_hunger),
    effect!(buff, SPIN_WEB)
        .with_stat(stats::spin_web)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(dispellable_debuff, INCAPACITATING_BITE).with_stat(stats::incapacitating_bite),
    effect!(dispellable_debuff, STICKY_SNARE_ROOT)
        .with_states(crate::StateRow::always(crate::State::ROOTED)),
    effect!(buff, SPIDERS_MILK_HEAL),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, SPAWN_SPIDERLINGS)
    },
    effect!(dispellable_debuff, SPAWN_SPIDERLINGS_SLOW).with_stat(stats::spawn_spiderlings_slow),
    effect!(dispellable_debuff, SPIDERLING_POISON_STING).with_stat(stats::spiderling_poison_sting),
    EffectDef {
        per_source: true,
        ..effect!(dispellable_debuff, SPAWN_SPIDERITE_DEBUFF)
    },
];

hero_entry!(
    HERO_DEF,
    &[
        INSATIABLE_HUNGER,
        SPIN_WEB,
        INCAPACITATING_BITE,
        STICKY_SNARE,
        SPAWN_SPIDERLINGS,
        SPIDERS_MILK,
        DESTROY_SPIN_WEB,
    ],
    EFFECTS,
);
