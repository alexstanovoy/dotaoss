//! Invoker (`npc_dota_hero_invoker`), Dota 7.42a.
//!
//! Quas, Wex and Exort conjure orbs; Invoke turns the three active orbs into one of ten spells.
//! The spells read their numbers at the levels of the orbs their `levelkey`s name
//! ([`LevelKey`]), never at a rank of their own.

pub mod data {
    include!(concat!(env!("OUT_DIR"), "/invoker_data.rs"));
}
pub mod stats;

use dotaoss_proto::{AbilityId, EffectId, Fixed, HeroId, UnitKind};

use crate::effect::{buff, dispellable_debuff};
use crate::heroes::HeroEntry;
use crate::{
    AbilityDef, BlockTiming, EffectDef, HeroDef, LevelKey, UnitDef, ability_from_data, rules,
    unit_from_hero_data,
};

include!(concat!(env!("OUT_DIR"), "/hero_invoker.rs"));

/// World units a second a Deafening Blast first knocks a unit back at (measured on build 7029).
pub const BLAST_PUSH_SPEED: i32 = 200;

/// How many of a Deafening Blast's `ticks` of knockback pass before it begins to slow down: a
/// third of them (measured on build 7029).
pub const fn blast_steady_ticks(ticks: u32) -> u32 {
    ticks / 3
}

/// The speed of a Deafening Blast's knockback a tick on, once it slows down: two thirds of it go
/// in a second (measured on build 7029).
pub fn slowed_blast_push(speed: Fixed) -> Fixed {
    speed - speed.mul_ratio(2, 3 * rules::TICKS_PER_SECOND as i32)
}

/// World units a Deafening Blast knocks a unit back over `ticks`.
pub fn blast_push_distance(ticks: u32) -> i32 {
    let steady = blast_steady_ticks(ticks);
    let full = crate::per_tick(rules::units(BLAST_PUSH_SPEED));
    let mut step = full;
    let mut distance = full.mul_ratio(steady as i32, 1);
    for _ in steady..ticks.min(MAX_BLAST_PUSH_TICKS) {
        step = slowed_blast_push(step);
        distance += step;
    }
    distance.to_int()
}

/// More ticks than any Deafening Blast knocks back for.
const MAX_BLAST_PUSH_TICKS: u32 = 10 * rules::TICKS_PER_SECOND;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deafening_blast_knocks_back_as_far_as_live() {
        // Quas 1, 4, 6 and 8: 1.1, 1.4, 1.6 and 1.8 seconds.
        assert_eq!(
            [33, 42, 48, 54].map(blast_push_distance),
            [187, 230, 257, 282]
        );
    }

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

    /// Edda's fifth-rank half step belongs to four-rank tables: every table of Invoker's
    /// that lists a number for each orb level reads that number at every level, the fifth
    /// included (`edda_value`).
    #[test]
    fn every_orb_levelled_table_reads_its_own_number_at_each_of_its_nine_levels() {
        let mut tables = 0;
        for data in data::ABILITY_ROWS {
            for value in data
                .values
                .iter()
                .filter(|v| v.levels.len() > crate::EDDA_RANKS)
            {
                assert_eq!(value.levels.len(), ORB_VALUE_LEVELS, "{}", value.name);
                for (rank, &number) in value.levels.iter().enumerate() {
                    let read = value.talented_at_rank(rank, |_| false);
                    assert_eq!(
                        read,
                        number,
                        "{} {} at level {}",
                        data.key,
                        value.name,
                        rank + 1
                    );
                }
                tables += 1;
            }
        }
        assert!(tables > 20, "Invoker's orb-levelled tables: {tables}");
    }

    /// Build 6997's `npc_dota_hero_invoker.txt`, read at every orb level 1 to 9: Cold Snap's
    /// `freeze_damage` (Quas), Tornado's `travel_distance` and `wex_damage` and E.M.P.'s
    /// `mana_burned` (Wex), Chaos Meteor's `main_damage`, Sun Strike's `damage` and Deafening
    /// Blast's `damage` (Exort).
    #[test]
    fn invoked_values_at_orb_levels_one_to_nine_are_the_6997_scripts() {
        let kv: [(&crate::Lv, [i32; ORB_VALUE_LEVELS]); 7] = [
            (
                &data::INVOKER_COLD_SNAP_V.freeze_damage,
                [28, 36, 44, 52, 60, 68, 76, 84, 92],
            ),
            (
                &data::INVOKER_TORNADO_V.travel_distance,
                [1500, 1800, 2100, 2400, 2700, 3000, 3300, 3600, 3900],
            ),
            (
                &data::INVOKER_TORNADO_V.wex_damage,
                [45, 90, 135, 180, 225, 270, 315, 360, 405],
            ),
            (
                &data::INVOKER_EMP_V.mana_burned,
                [100, 175, 250, 325, 400, 475, 550, 625, 700],
            ),
            (
                &data::INVOKER_CHAOS_METEOR_V.main_damage,
                [55, 75, 95, 115, 135, 155, 175, 195, 215],
            ),
            (
                &data::INVOKER_SUN_STRIKE_V.damage,
                [175, 215, 255, 295, 335, 375, 415, 455, 495],
            ),
            (
                &data::INVOKER_DEAFENING_BLAST_V.damage,
                [70, 110, 150, 190, 230, 270, 310, 350, 390],
            ),
        ];
        for (value, numbers) in kv {
            for (rank, number) in numbers.into_iter().enumerate() {
                let read = value.value.talented_at_rank(rank, |_| false);
                assert_eq!(
                    read.int(),
                    number,
                    "{} at level {}",
                    value.value.name,
                    rank + 1
                );
            }
        }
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
