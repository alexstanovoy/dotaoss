use crate::{State, StateRow};

data_refs!(
    BLADE_FURY_DATA = JUGGERNAUT_BLADE_FURY,
    HEALING_WARD_DATA = JUGGERNAUT_HEALING_WARD,
    BLADE_DANCE_DATA = JUGGERNAUT_BLADE_DANCE,
    BLADEFORM_DATA = JUGGERNAUT_BLADEFORM,
    OMNI_SLASH_DATA = JUGGERNAUT_OMNI_SLASH,
);

unit!(840);

pub const HEALING_WARD_UNIT: UnitDef = UnitDef {
    template: crate::Template::Unit("npc_dota_juggernaut_healing_ward"),
    kind: UnitKind::Ward,
    blocks_camp: true,
    max_hp: 4,
    max_mana: 0,
    damage: 0,
    damage_spread: 0,
    attack_range: 0,
    acquisition: 0,
    attack_time: 0,
    attack_speed: 0,
    attack_point: 0,
    attack_backswing: 0,
    armor: 0,
    magic_resist_pct: 0,
    move_speed: 325,
    turn_rate: crate::rules::TURN_RATE_BRADS,
    day_vision: 600,
    night_vision: 600,
    collision: crate::rules::COURIER_COLLISION,
    bound: crate::rules::COURIER_BOUND,
    bounty_gold: GoldRange::exactly(75),
    bounty_xp: 75,
    hit_count: Some(HitCount::pips(false)),
    ..crate::unit::BARE_UNIT
};

abilities!(imported, OMNISLASH.with_block(BlockTiming::Cast),);

const ABILITY_IDS: &[AbilityId] = &[
    AbilityId::BLADE_FURY,
    AbilityId::HEALING_WARD,
    AbilityId::BLADE_DANCE,
    AbilityId::BLADEFORM,
    AbilityId::OMNISLASH,
];

const ABILITIES: &[AbilityDef] = &[BLADE_FURY, HEALING_WARD, BLADE_DANCE, BLADEFORM, OMNISLASH];

const EFFECTS: &[EffectDef] = &[
    effect!(buff, BLADE_FURY)
        .with_states(StateRow::always(State::MAGIC_IMMUNE.union(State::DEBUFF_IMMUNE))),
    effect!(buff, HEALING_WARD_HEAL).with_stat(stats::healing_ward_heal),
    effect!(buff, BLADEFORM).with_stat(stats::bladeform),
    effect!(buff, BLADEFORM_LINGER).with_stat(stats::bladeform),
    effect!(buff, OMNISLASH).with_states(StateRow::always(
        State::ROOTED
            .union(State::DISARMED)
            .union(State::MAGIC_IMMUNE)
            .union(State::INVULNERABLE)
            .union(State::PHASED),
    )),
];

hero_entry!(
    hero_def!(data, ABILITY_IDS, BLADEFORM, None),
    ABILITIES,
    EFFECTS
);
