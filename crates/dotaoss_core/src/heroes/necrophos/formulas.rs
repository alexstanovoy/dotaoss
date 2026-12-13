//! Pure integer formulas for Necrophos's abilities, shared by server and clients.

use super::numbers::{SADIST_REGEN_BASE_MILLI, SADIST_REGEN_PER_LEVEL_MILLI};

/// Sadist HP & Mana regeneration per stack in thousandths (`3.3 + 0.2 * hero_level`).
#[inline]
pub const fn sadist_regen_milli(hero_level: u8) -> u16 {
    (SADIST_REGEN_BASE_MILLI + SADIST_REGEN_PER_LEVEL_MILLI * hero_level as i32) as u16
}

/// Reaper's Scythe Magical damage from `missing_hp` and `damage_per_hp_milli` (e.g. `700` = `0.7`).
#[inline]
pub const fn reapers_scythe_damage(max_hp: i32, current_hp: i32, damage_per_hp_milli: i32) -> i32 {
    let missing = max_hp - current_hp;
    if missing <= 0 || damage_per_hp_milli <= 0 {
        return 0;
    }
    let dmg = (missing as i64) * (damage_per_hp_milli as i64) / 1000;
    if dmg > i32::MAX as i64 {
        i32::MAX
    } else {
        dmg as i32
    }
}

/// Heartstopper Aura 0.2s tick HP-removal damage from `max_hp`, `decay_milli_pct` (e.g. `2300` = `2.3%`),
/// and optional Scepter regen-to-DPS bonus in milli-HP/s.
#[inline]
pub const fn heartstopper_tick_damage(
    max_hp: i32,
    decay_milli_pct: u16,
    scepter_bonus_dps_milli: i32,
) -> i32 {
    let max_hp = if max_hp > 0 { max_hp as i64 } else { 0 };
    let decay_dps_milli = max_hp * (decay_milli_pct as i64) / 100;
    let bonus = if scepter_bonus_dps_milli > 0 {
        scepter_bonus_dps_milli as i64
    } else {
        0
    };
    let total_dps_milli = decay_dps_milli + bonus;
    if total_dps_milli <= 0 {
        return 0;
    }
    let tick = (total_dps_milli + 2500) / 5000;
    if tick < 1 {
        1
    } else if tick > i32::MAX as i64 {
        i32::MAX
    } else {
        tick as i32
    }
}

/// Converts per-tick HP regen (`raw` fixed-point units) into Scepter Heartstopper bonus milli-DPS.
#[inline]
pub const fn heartstopper_scepter_dps_milli(hp_regen_raw: i32, scepter_pct: i32) -> i32 {
    if hp_regen_raw <= 0 || scepter_pct <= 0 {
        return 0;
    }
    let mps = (hp_regen_raw as i64) * (crate::rules::TICKS_PER_SECOND as i64) * 1000
        / (dotaoss_proto::Fixed::ONE.raw as i64);
    let bonus = mps * (scepter_pct as i64) / 100;
    if bonus > i32::MAX as i64 {
        i32::MAX
    } else {
        bonus as i32
    }
}
