//! Pure formulas for Earthshaker's abilities.

use super::numbers::{
    SLUGGER_CREEP_BASE, SLUGGER_CREEP_PER_LEVEL, SLUGGER_HERO_BASE, SLUGGER_HERO_PER_LEVEL,
    SLUGGER_MAX_HP_PCT,
};

/// Magical damage dealt by a Slugger flying body (`(27 + 3*lvl)` for creeps or
/// `(135 + 15*lvl)` for heroes, plus `7%` of the slain unit's max HP).
#[inline]
pub const fn slugger_body_damage(hero_level: u8, victim_is_hero: bool, victim_max_hp: i32) -> i32 {
    let level = hero_level as i32;
    let base = if victim_is_hero {
        SLUGGER_HERO_BASE + SLUGGER_HERO_PER_LEVEL * level
    } else {
        SLUGGER_CREEP_BASE + SLUGGER_CREEP_PER_LEVEL * level
    };
    let hp_bonus = if victim_max_hp > 0 {
        (victim_max_hp as i64 * SLUGGER_MAX_HP_PCT as i64 / 100) as i32
    } else {
        0
    };
    base + hp_bonus
}
