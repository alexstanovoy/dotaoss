unit!(300);

const fn golem_unit(level: usize, scepter: bool) -> UnitDef {
    let golem = &data::WARLOCK_RAIN_OF_CHAOS_V;
    let (hp, dmg) = if scepter {
        (&golem.golem_hp_scepter, &golem.golem_dmg_scepter)
    } else {
        (&golem.golem_hp, &golem.golem_dmg)
    };
    let hp = hp.at(level).int();
    let dmg = dmg.at(level).int();
    let armor = data::WARLOCK_RAIN_OF_CHAOS
        .value("golem_armor")
        .at(level)
        .int();
    let ms = data::WARLOCK_RAIN_OF_CHAOS
        .value("golem_movement_speed")
        .at(level)
        .int();
    let regen = data::WARLOCK_RAIN_OF_CHAOS
        .value("golem_health_regen")
        .at(level)
        .int();
    let bounty = data::WARLOCK_RAIN_OF_CHAOS
        .value("golem_gold_bounty")
        .at(level)
        .int();
    UnitDef {
        template: crate::Template::Unit("npc_dota_warlock_golem"),
        kind: UnitKind::CreepNeutral,
        ancient: true,
        creep_hero: true,
        max_hp: if hp > 0 { hp } else { 1500 },
        hp_regen: dotaoss_proto::Fixed {
            raw: (regen * dotaoss_proto::Fixed::from_int(1).raw)
                / crate::rules::TICKS_PER_SECOND as i32,
        },
        max_mana: 0,
        damage: if dmg > 0 { dmg } else { 100 },
        damage_spread: 0,
        attack_range: 225,
        acquisition: 500,
        attack_time: 1200,
        attack_speed: 100,
        attack_point: 260,
        attack_backswing: 740,
        armor,
        magic_resist_pct: 33,
        move_speed: ms,
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: 1800,
        night_vision: 1800,
        collision: crate::rules::HERO_COLLISION,
        bound: crate::rules::HERO_BOUND,
        bounty_gold: GoldRange::exactly(bounty),
        bounty_xp: 98,
        ..crate::unit::BARE_UNIT
    }
}

pub const WARLOCK_GOLEM_UNITS: [UnitDef; 3] = [
    golem_unit(0, false),
    golem_unit(1, false),
    golem_unit(2, false),
];

pub const WARLOCK_GOLEM_SCEPTER_UNITS: [UnitDef; 3] = [
    UnitDef {
        damage: 80,
        ..golem_unit(0, false)
    },
    UnitDef {
        damage: 120,
        ..golem_unit(1, false)
    },
    UnitDef {
        damage: 160,
        ..golem_unit(2, false)
    },
];

pub const WARLOCK_IMP_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_warlock_minor_imp"),
    kind: UnitKind::CreepNeutral,
    max_hp: 5,
    max_mana: 0,
    damage: 10,
    damage_spread: 1,
    attack_range: 80,
    acquisition: 500,
    attack_time: 1000,
    attack_speed: 100,
    attack_point: 300,
    attack_backswing: 300,
    armor: 1,
    magic_resist_pct: 0,
    move_speed: 297,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 800,
    night_vision: 800,
    collision: crate::rules::MELEE_CREEP_COLLISION,
    bound: crate::rules::MELEE_CREEP_BOUND,
    bounty_gold: GoldRange::exactly(3),
    bounty_xp: 17,
    ..crate::unit::BARE_UNIT
};

abilities!(
    imported,
    FATAL_BONDS.with_block(BlockTiming::Cast),
    SHADOW_WORD
        .with_block(BlockTiming::Cast)
        .with_cast_range(CastRange::Levels(data::WARLOCK_SHADOW_WORD.cast_range)),
    ELDRITCH_SUMMONING.with_granted_at(1),
);

pub const HERO_DEF: HeroDef = hero_def!(data, imported, ELDRITCH_SUMMONING, None,);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, FATAL_BONDS),
    effect!(dispellable_debuff, SHADOW_WORD).with_stat(stats::shadow_word),
    effect!(dispellable_debuff, UPHEAVAL).with_stat(stats::upheaval),
    EffectDef {
        dispellable: true,
        ..effect!(buff, UPHEAVAL_ALLY).with_stat(stats::upheaval_ally)
    },
    effect!(buff, WARLOCK_GOLEM_IMMOLATION).with_stat(stats::golem_immolation),
    effect!(buff, WARLOCK_IMP_SPEED).with_stat(stats::imp_speed),
];

hero_entry!(HERO_DEF, declared, EFFECTS);
