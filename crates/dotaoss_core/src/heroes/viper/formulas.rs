//! Pure functions of Viper's abilities, shared between server and clients.

use dotaoss_proto::Fixed;

use super::numbers::{
    NETHERTOXIN_MAX_DURATION_TICKS, PREDATOR_BASE_DAMAGE_MILLI, PREDATOR_PER_LEVEL_MILLI,
};

/// Linearly decaying slow magnitude of Viper Strike at `ticks_left` of `ticks_total`.
pub const fn viper_strike_slow(initial: i32, ticks_left: u32, ticks_total: u32) -> i32 {
    if initial <= 0 || ticks_left == 0 || ticks_total == 0 {
        return 0;
    }
    let clamped = if ticks_left > ticks_total {
        ticks_total
    } else {
        ticks_left
    };
    ((initial as i64) * (clamped as i64) / (ticks_total as i64)) as i32
}

/// Ramping Nethertoxin Magical DPS after `elapsed_ticks` inside the pool (clamped to
/// [`NETHERTOXIN_MAX_DURATION_TICKS`]).
pub const fn nethertoxin_dps(min_dps: i32, max_dps: i32, elapsed_ticks: u16) -> i32 {
    let max_t = NETHERTOXIN_MAX_DURATION_TICKS as i64;
    if max_t <= 0 || max_dps <= min_dps {
        return min_dps;
    }
    let clamped = if elapsed_ticks as i64 > max_t {
        max_t
    } else {
        elapsed_ticks as i64
    };
    (min_dps as i64 + (max_dps - min_dps) as i64 * clamped / max_t) as i32
}

/// Physical bonus damage dealt by Viper's Predator innate on an attack against a target with
/// `hp` out of `max_hp`: `(0.24 + 0.06 * hero_level + talent_milli / 1000)` per `%` missing HP.
pub const fn predator_damage(
    hero_level: u8,
    talent_bonus_milli: i32,
    hp: Fixed,
    max_hp: Fixed,
) -> i32 {
    if max_hp.raw <= 0 || hp.raw >= max_hp.raw {
        return 0;
    }
    let missing_raw = (max_hp.raw - hp.raw) as i64;
    let missing_pct_milli = missing_raw * 100_000 / (max_hp.raw as i64);
    let per_pct_milli = (PREDATOR_BASE_DAMAGE_MILLI
        + PREDATOR_PER_LEVEL_MILLI * (hero_level as i32)
        + talent_bonus_milli) as i64;
    ((per_pct_milli * missing_pct_milli) / 1_000_000) as i32
}
