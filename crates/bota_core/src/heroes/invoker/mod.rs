//! Invoker (`npc_dota_hero_invoker`), Dota 7.42a.
//!
//! Quas, Wex and Exort conjure orbs; Invoke turns the three active orbs into one of ten spells.
//! The spells read their numbers at the levels of the orbs their `levelkey`s name
//! ([`LevelKey`]), never at a rank of their own.

pub mod data;

use bota_proto::{AbilityId, EffectId, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, GoldRange, HeroDef, LevelKey, UnitDef, ability_from_data,
    unit_from_hero_data,
};

pub const INVOKER: UnitDef = unit_from_hero_data(&data::NPC_DOTA_HERO_INVOKER, 700);

/// The orbs in the order a recipe counts them.
pub const ORBS: [AbilityId; 3] = [AbilityId::QUAS, AbilityId::WEX, AbilityId::EXORT];

/// The ten spells Invoke makes, in the order of the hero script's slots.
pub const INVOKED_SPELLS: [AbilityId; 10] = [
    AbilityId::COLD_SNAP,
    AbilityId::GHOST_WALK,
    AbilityId::TORNADO,
    AbilityId::EMP,
    AbilityId::ALACRITY,
    AbilityId::CHAOS_METEOR,
    AbilityId::SUN_STRIKE,
    AbilityId::FORGE_SPIRIT,
    AbilityId::ICE_WALL,
    AbilityId::DEAFENING_BLAST,
];

/// How many Quas, Wex and Exort orbs make each of [`INVOKED_SPELLS`].
const RECIPES: [[u8; 3]; 10] = [
    [3, 0, 0],
    [2, 1, 0],
    [1, 2, 0],
    [0, 3, 0],
    [0, 2, 1],
    [0, 1, 2],
    [0, 0, 3],
    [1, 0, 2],
    [2, 0, 1],
    [1, 1, 1],
];

/// The spell three orbs make, whatever their order: `counts` holds how many of each of
/// [`ORBS`] are active.
#[must_use]
pub const fn invoked_spell(counts: [u8; 3]) -> Option<AbilityId> {
    let mut at = 0;
    while at < RECIPES.len() {
        let recipe = RECIPES[at];
        if recipe[0] == counts[0] && recipe[1] == counts[1] && recipe[2] == counts[2] {
            return Some(INVOKED_SPELLS[at]);
        }
        at += 1;
    }
    None
}

/// The orbs a spell is made of, counted as [`invoked_spell`] counts them.
#[must_use]
pub const fn recipe(spell: AbilityId) -> Option<[u8; 3]> {
    let mut at = 0;
    while at < INVOKED_SPELLS.len() {
        if INVOKED_SPELLS[at].0 == spell.0 {
            return Some(RECIPES[at]);
        }
        at += 1;
    }
    None
}

/// The orb whose level a [`LevelKey`] reads, if it reads one.
#[must_use]
pub const fn orb_of(key: LevelKey) -> Option<AbilityId> {
    match key {
        LevelKey::Rank => None,
        LevelKey::Quas => Some(AbilityId::QUAS),
        LevelKey::Wex => Some(AbilityId::WEX),
        LevelKey::Exort => Some(AbilityId::EXORT),
    }
}

/// The most orb levels a spell value lists: eight ranks and the one Aghanim's Scepter adds.
pub const ORB_VALUE_LEVELS: usize = 9;

const fn spirit_value(value: &crate::Lv, at: usize) -> i32 {
    value.at(at).int()
}

const fn unit_dec(key: &str) -> crate::Dec {
    crate::unit_data::INVOKER_FORGED_SPIRIT_UNIT.value(key)[0]
}

const fn unit_value(key: &str) -> i32 {
    unit_dec(key).int()
}

/// A Forged Spirit made at orb levels `quas` and `exort` (counted from zero): its hit points
/// and attack range follow Quas, its damage, mana and armor Exort.
const fn forged_spirit(quas: usize, exort: usize) -> UnitDef {
    UnitDef {
        kind: UnitKind::CreepNeutral,
        max_hp: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_hp, quas),
        max_mana: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_mana, exort),
        hp_regen: crate::per_tick_of(unit_dec("StatusHealthRegen")),
        mana_regen: crate::per_tick_of(unit_dec("StatusManaRegen")),
        damage: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_damage, exort),
        damage_spread: 0,
        attack_range: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_attack_range, quas),
        acquisition: unit_value("AttackAcquisitionRange"),
        attack_time: unit_dec("AttackRate").0 as u32,
        attack_speed: 100,
        attack_point: unit_dec("AttackAnimationPoint").0 as u32,
        attack_backswing: 400,
        projectile_speed: Some(unit_value("ProjectileSpeed")),
        armor: spirit_value(&data::INVOKER_FORGE_SPIRIT_V.spirit_armor, exort),
        magic_resist_pct: unit_value("MagicalResistance"),
        move_speed: unit_value("MovementSpeed"),
        turn_rate: crate::rules::TURN_RATE_BRADS,
        day_vision: unit_value("VisionDaytimeRange"),
        night_vision: unit_value("VisionNighttimeRange"),
        collision: crate::rules::MELEE_CREEP_COLLISION,
        bound: crate::rules::MELEE_CREEP_BOUND,
        bounty_gold: GoldRange {
            min: unit_value("BountyGoldMin"),
            max: unit_value("BountyGoldMax"),
        },
        bounty_xp: unit_value("BountyXP"),
        ..crate::unit::BARE_UNIT
    }
}

const fn forged_spirit_row(quas: usize) -> [UnitDef; ORB_VALUE_LEVELS] {
    let mut row = [forged_spirit(quas, 0); ORB_VALUE_LEVELS];
    let mut exort = 1;
    while exort < ORB_VALUE_LEVELS {
        row[exort] = forged_spirit(quas, exort);
        exort += 1;
    }
    row
}

/// Every Forged Spirit, by Quas and then Exort level counted from zero.
pub static FORGED_SPIRIT_UNITS: [[UnitDef; ORB_VALUE_LEVELS]; ORB_VALUE_LEVELS] = {
    let mut table = [forged_spirit_row(0); ORB_VALUE_LEVELS];
    let mut quas = 1;
    while quas < ORB_VALUE_LEVELS {
        table[quas] = forged_spirit_row(quas);
        quas += 1;
    }
    table
};

pub const QUAS: AbilityDef = ability_from_data(AbilityId::QUAS, &data::INVOKER_QUAS);
pub const WEX: AbilityDef = ability_from_data(AbilityId::WEX, &data::INVOKER_WEX);
pub const EXORT: AbilityDef = ability_from_data(AbilityId::EXORT, &data::INVOKER_EXORT);

/// The script marks Invoke innate. Bota's Ability Draft deals each hero three basics and an
/// ultimate, and Invoke is Invoker's: drafted, it brings the ten spells with it, and the orbs
/// the drafter holds make them.
pub const INVOKE: AbilityDef = AbilityDef {
    innate: false,
    ..ability_from_data(AbilityId::INVOKE, &data::INVOKER_INVOKE)
}
.with_granted_at(1);

pub const COLD_SNAP: AbilityDef =
    ability_from_data(AbilityId::COLD_SNAP, &data::INVOKER_COLD_SNAP).with_block(BlockTiming::Cast);
pub const GHOST_WALK: AbilityDef =
    ability_from_data(AbilityId::GHOST_WALK, &data::INVOKER_GHOST_WALK);
pub const TORNADO: AbilityDef = ability_from_data(AbilityId::TORNADO, &data::INVOKER_TORNADO);
pub const EMP: AbilityDef = ability_from_data(AbilityId::EMP, &data::INVOKER_EMP);
pub const ALACRITY: AbilityDef = ability_from_data(AbilityId::ALACRITY, &data::INVOKER_ALACRITY);
pub const CHAOS_METEOR: AbilityDef =
    ability_from_data(AbilityId::CHAOS_METEOR, &data::INVOKER_CHAOS_METEOR);
/// Aimed at a point, or with Aghanim's Scepter at the caster for Cataclysm.
pub const SUN_STRIKE: AbilityDef =
    ability_from_data(AbilityId::SUN_STRIKE, &data::INVOKER_SUN_STRIKE).with_point_or_unit(true);
pub const FORGE_SPIRIT: AbilityDef =
    ability_from_data(AbilityId::FORGE_SPIRIT, &data::INVOKER_FORGE_SPIRIT);
pub const ICE_WALL: AbilityDef = ability_from_data(AbilityId::ICE_WALL, &data::INVOKER_ICE_WALL);
pub const DEAFENING_BLAST: AbilityDef =
    ability_from_data(AbilityId::DEAFENING_BLAST, &data::INVOKER_DEAFENING_BLAST);
pub const FORGED_SPIRIT_MELTING_STRIKE: AbilityDef = ability_from_data(
    AbilityId::FORGED_SPIRIT_MELTING_STRIKE,
    &data::FORGED_SPIRIT_MELTING_STRIKE,
);

pub const HERO_DEF: HeroDef = HeroDef {
    id: HeroId::INVOKER,
    key: data::NPC_DOTA_HERO_INVOKER.key,
    unit: &INVOKER,
    abilities: &[
        AbilityId::QUAS,
        AbilityId::WEX,
        AbilityId::EXORT,
        AbilityId::INVOKE,
    ],
    innate: None,
    talents: None,
};

/// An orb's modifier: its passive attribute and its active instances, which death does not
/// take, as the orbs it stands for stay with the hero.
const fn orb_effect(id: u16, key: &'static str) -> EffectDef {
    EffectDef {
        kept_through_death: true,
        ..buff(id, key)
    }
}

const EFFECTS: &[EffectDef] = &[
    orb_effect(
        EffectId::INVOKER_QUAS_INSTANCE.0,
        "modifier_invoker_quas_instance",
    ),
    orb_effect(
        EffectId::INVOKER_WEX_INSTANCE.0,
        "modifier_invoker_wex_instance",
    ),
    orb_effect(
        EffectId::INVOKER_EXORT_INSTANCE.0,
        "modifier_invoker_exort_instance",
    ),
    dispellable_debuff(EffectId::COLD_SNAP.0, "modifier_invoker_cold_snap"),
    buff(EffectId::GHOST_WALK.0, "modifier_invoker_ghost_walk_self"),
    crate::effect::debuff(
        EffectId::GHOST_WALK_SLOW.0,
        "modifier_invoker_ghost_walk_enemy",
    ),
    dispellable_debuff(EffectId::INVOKER_TORNADO.0, "modifier_invoker_tornado"),
    EffectDef {
        dispellable: true,
        ..buff(EffectId::ALACRITY.0, "modifier_invoker_alacrity")
    },
    dispellable_debuff(
        EffectId::CHAOS_METEOR_BURN.0,
        "modifier_invoker_chaos_meteor_burn",
    ),
    crate::effect::debuff(
        EffectId::ICE_WALL_SLOW.0,
        "modifier_invoker_ice_wall_slow_debuff",
    ),
    crate::effect::debuff(
        EffectId::MELTING_STRIKE.0,
        "modifier_forged_spirit_melting_strike_debuff",
    ),
    dispellable_debuff(
        EffectId::DEAFENING_BLAST_DISARM.0,
        "modifier_invoker_deafening_blast_disarm",
    ),
];

pub const HERO: HeroEntry = HeroEntry {
    def: HERO_DEF,
    abilities: &[
        QUAS,
        WEX,
        EXORT,
        INVOKE,
        COLD_SNAP,
        GHOST_WALK,
        TORNADO,
        EMP,
        ALACRITY,
        CHAOS_METEOR,
        SUN_STRIKE,
        FORGE_SPIRIT,
        ICE_WALL,
        DEAFENING_BLAST,
        FORGED_SPIRIT_MELTING_STRIKE,
    ],
    effects: EFFECTS,
    data: &data::NPC_DOTA_HERO_INVOKER,
    ability_data: data::ABILITY_ROWS,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_orb_triple_makes_exactly_one_spell() {
        let mut made = Vec::new();
        for quas in 0..=3u8 {
            for wex in 0..=3 - quas {
                let spell = invoked_spell([quas, wex, 3 - quas - wex]).expect("a recipe");
                assert_eq!(recipe(spell), Some([quas, wex, 3 - quas - wex]));
                made.push(spell);
            }
        }
        made.sort_unstable_by_key(|id| id.0);
        made.dedup();
        assert_eq!(made.len(), INVOKED_SPELLS.len());
        assert_eq!(invoked_spell([1, 1, 0]), None);
    }

    #[test]
    fn every_orb_a_spell_value_reads_is_part_of_its_recipe() {
        for (spell, data) in INVOKED_SPELLS.iter().zip(&data::ABILITY_ROWS[6..16]) {
            let counts = recipe(*spell).expect("an invoked spell");
            for value in data.values {
                if let Some(orb) = orb_of(value.level_key) {
                    let at = ORBS.iter().position(|&o| o == orb).expect("an orb");
                    assert!(
                        counts[at] > 0,
                        "{} {} reads an orb it lacks",
                        data.key,
                        value.name
                    );
                    assert!(value.levels.len() == 1 || value.levels.len() == ORB_VALUE_LEVELS);
                }
            }
        }
    }
}
