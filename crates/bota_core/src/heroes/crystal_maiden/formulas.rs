//! Pure formulas for Crystal Maiden's abilities and innate.

use super::numbers::{
    BRILLIANCE_AURA_BASE_REGEN_HUNDREDTHS, BRILLIANCE_AURA_PROX_FACTOR, FREEZING_FIELD_EXPLOSIONS,
    FROSTBITE_CREEP_MULTIPLIER, FROSTBITE_DPS, FROSTBITE_TICK_INTERVAL_MS,
    GLACIAL_GUARD_PER_LEVEL_PCT,
};

/// Magical damage dealt per `0.25s` Frostbite tick (`25` vs heroes/ancients, `100` vs basic creeps).
#[inline]
pub const fn frostbite_tick_damage(non_ancient_creep: bool) -> i32 {
    let base = FROSTBITE_DPS * FROSTBITE_TICK_INTERVAL_MS / 1000;
    if non_ancient_creep {
        base * FROSTBITE_CREEP_MULTIPLIER
    } else {
        base
    }
}

/// Arcane Aura mana regeneration in hundredths/sec (`base` globally, `3x` within proximity radius).
#[inline]
pub const fn brilliance_aura_regen_hundredths(level: usize, in_proximity: bool) -> i32 {
    let idx = if level < BRILLIANCE_AURA_BASE_REGEN_HUNDREDTHS.len() {
        level
    } else {
        BRILLIANCE_AURA_BASE_REGEN_HUNDREDTHS.len() - 1
    };
    let base = BRILLIANCE_AURA_BASE_REGEN_HUNDREDTHS[idx];
    if in_proximity {
        base * BRILLIANCE_AURA_PROX_FACTOR
    } else {
        base
    }
}

/// Glacial Guard mana-to-physical-barrier conversion percent: `base_pct + 2 * hero_level`.
#[inline]
pub const fn glacial_guard_barrier_pct(base_pct: i32, hero_level: u8) -> i32 {
    base_pct + (hero_level as i32) * GLACIAL_GUARD_PER_LEVEL_PCT
}

/// Physical barrier amount granted by Glacial Guard when spending `mana_spent` mana.
#[inline]
pub const fn glacial_guard_barrier_amount(mana_spent: i32, barrier_pct: i32) -> i32 {
    if mana_spent <= 0 || barrier_pct <= 0 {
        return 0;
    }
    mana_spent * barrier_pct / 100
}

/// Total Freezing Field explosions (`100` base, `120` with `+20%` Scepter bonus).
#[inline]
pub const fn freezing_field_total_explosions(bonus_pct: i32) -> u8 {
    let total = (FREEZING_FIELD_EXPLOSIONS as i32) * (100 + bonus_pct) / 100;
    if total > 255 { 255 } else { total as u8 }
}

/// Cumulative `0.25s` Frostbite DoT beats due after `elapsed` ticks (`+1` on the final tick).
#[inline]
pub const fn frostbite_beats_due(elapsed: u32, last_tick: bool) -> u8 {
    let ticks = elapsed + if last_tick { 1 } else { 0 };
    let due = (ticks * 4) / crate::rules::TICKS_PER_SECOND;
    if due > 255 { 255 } else { due as u8 }
}

/// Cumulative Freezing Field explosions due after `elapsed` ticks.
#[inline]
pub const fn freezing_field_explosions_due(elapsed: u32, bonus_pct: i32) -> u8 {
    let total = freezing_field_total_explosions(bonus_pct) as u32;
    let due = (elapsed * total) / super::numbers::FREEZING_FIELD_CHANNEL_TICKS;
    if due > total { total as u8 } else { due as u8 }
}
