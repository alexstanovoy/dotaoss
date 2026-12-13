unit!(450);

const fn wolf_unit(level: usize) -> UnitDef {
    let hp = [325, 375, 425, 475][level];
    let damage = [21, 27, 33, 39][level];
    let speed = [400, 420, 440, 460][level];
    let bounty = [21, 26, 36, 41][level];
    UnitDef {
        template: crate::Template::Unit(
            [
                "npc_dota_lycan_wolf1",
                "npc_dota_lycan_wolf2",
                "npc_dota_lycan_wolf3",
                "npc_dota_lycan_wolf4",
            ][level],
        ),
        kind: UnitKind::CreepNeutral,
        max_hp: hp,
        hp_regen: dotaoss_proto::Fixed::from_ratio(1, 2),
        max_mana: 0,
        damage,
        damage_spread: 2,
        attack_range: 90,
        acquisition: 500,
        attack_time: data::LYCAN_SUMMON_WOLVES_V.wolf_bat.at(level).secs().0,
        attack_speed: 100,
        attack_point: 330,
        attack_backswing: 640,
        armor: 0,
        magic_resist_pct: [45, 50, 55, 60][level],
        move_speed: speed,
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: 1200,
        night_vision: 800,
        collision: crate::rules::MELEE_CREEP_COLLISION,
        bound: crate::rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange::exactly(bounty),
        bounty_xp: 20,
        ..crate::unit::BARE_UNIT
    }
}

pub const LYCAN_WOLF_UNITS: [UnitDef; 4] = [wolf_unit(0), wolf_unit(1), wolf_unit(2), wolf_unit(3)];

abilities!(
    SUMMON_WOLVES,
    HOWL,
    FERAL_IMPULSE,
    WOLF_BITE.with_scepter(true).with_hidden(false),
    PACK_HUNTER.with_granted_at(1),
    SHAPESHIFT,
);

const HIGHTAIL: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_HIGHTAIL,
    &data::LYCAN_SUMMON_WOLVES_HIGHTAIL,
);
const CRIPPLE: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_CRIPPLE,
    &data::LYCAN_SUMMON_WOLVES_CRITICAL_STRIKE,
);
const WOLF_INVISIBILITY: AbilityDef = ability_from_data(
    AbilityId::LYCAN_WOLF_INVISIBILITY,
    &data::LYCAN_SUMMON_WOLVES_INVISIBILITY,
);

pub const HERO_DEF: HeroDef = hero_def!(
    data,
    [
        SUMMON_WOLVES,
        HOWL,
        FERAL_IMPULSE,
        WOLF_BITE,
        PACK_HUNTER,
        SHAPESHIFT
    ],
    PACK_HUNTER,
    None,
);

const EFFECTS: &[EffectDef] = &[
    effect!(dispellable_debuff, PACK_HUNTER_MARKED),
    effect!(buff, LYCAN_WOLF),
    effect!(buff, LYCAN_WOLF_INVIS).with_states(crate::StateRow::always(crate::State::INVISIBLE)),
    effect!(dispellable_debuff, HOWL).with_stat(stats::howl),
    effect!(buff, FERAL_IMPULSE).with_stat(stats::feral_impulse),
    effect!(buff, SHAPESHIFT),
    effect!(buff, SHAPESHIFT_SPEED),
    effect!(buff, WOLF_BITE),
    effect!(buff, LYCAN_WOLF_HIGHTAIL)
        .with_stat(stats::wolf_hightail)
        .with_states(crate::StateRow::always(crate::State::PHASED)),
    effect!(dispellable_debuff, LYCAN_WOLF_CRIPPLE).with_stat(stats::wolf_cripple),
    effect!(hidden, SHAPESHIFT_TRANSFORM)
        .with_states(crate::StateRow::always(crate::State::STUNNED)),
];

hero_entry!(
    HERO_DEF,
    &[
        SUMMON_WOLVES,
        HOWL,
        FERAL_IMPULSE,
        WOLF_BITE,
        PACK_HUNTER,
        SHAPESHIFT,
        HIGHTAIL,
        CRIPPLE,
        WOLF_INVISIBILITY,
    ],
    EFFECTS,
);
