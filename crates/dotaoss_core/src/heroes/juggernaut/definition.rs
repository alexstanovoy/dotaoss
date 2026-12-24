use crate::{State, StateRow};

data_refs!(
    BLADE_FURY_DATA = JUGGERNAUT_BLADE_FURY,
    HEALING_WARD_DATA = JUGGERNAUT_HEALING_WARD,
    BLADE_DANCE_DATA = JUGGERNAUT_BLADE_DANCE,
    BLADEFORM_DATA = JUGGERNAUT_BLADEFORM,
    OMNI_SLASH_DATA = JUGGERNAUT_OMNI_SLASH,
);

unit!(840);

pub const HEALING_WARD_UNIT: UnitDef = crate::unit_data::JUGGERNAUT_HEALING_WARD_DEF
    .with_kind(UnitKind::Ward)
    .with_blocks_camp(true)
    .with_attack_speed(0)
    .with_hit_count(Some(HitCount::pips(false)));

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
        .with_stat(stats::blade_fury)
        
        .with_states(StateRow::always(State::MAGIC_IMMUNE.union(State::DEBUFF_IMMUNE))),
    effect!(buff, HEALING_WARD_HEAL).with_stat(stats::healing_ward_heal),
    effect!(buff, BLADEFORM).with_stat(stats::bladeform),
    effect!(buff, BLADEFORM_LINGER).with_stat(stats::bladeform),
    effect!(buff, OMNISLASH)
        .with_stat(stats::omnislash)
        .with_states(StateRow::always(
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
