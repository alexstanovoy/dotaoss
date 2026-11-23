//! Pure Tidehunter formulas shared by server and clients.

use super::numbers::{
    ANCHOR_SMASH_ADDITIONAL_RANGE, KRAKEN_SHELL_ACTIVE_EFFECTIVENESS_PCT, KRAKEN_SHELL_BLOCK,
    KRAKEN_SHELL_CREEP_PENALTY_PCT, LEVIATHANS_CATCH_ATTACK_RANGE, LEVIATHANS_CATCH_DAMAGE_BLOCK,
    LEVIATHANS_CATCH_HEALTH_BONUS,
};

/// Effective physical attack damage blocked by Kraken Shell at 0-based `level`,
/// accounting for active boost (`200%`), creep penalty (`50%`), and Leviathan's Catch stacks.
pub const fn kraken_shell_block(
    level: usize,
    active_boost: bool,
    vs_creep: bool,
    catch_stacks: u32,
) -> i32 {
    let idx = if level < KRAKEN_SHELL_BLOCK.len() {
        level
    } else {
        KRAKEN_SHELL_BLOCK.len() - 1
    };
    let mut block = KRAKEN_SHELL_BLOCK[idx];
    if active_boost {
        block = block * KRAKEN_SHELL_ACTIVE_EFFECTIVENESS_PCT / 100;
    }
    let bonus = (catch_stacks as i64 * LEVIATHANS_CATCH_DAMAGE_BLOCK as i64) as i32;
    block = block.saturating_add(bonus);
    if vs_creep {
        block * (100 - KRAKEN_SHELL_CREEP_PENALTY_PCT) / 100
    } else {
        block
    }
}

/// Effective Anchor Smash radius in world units: Tidehunter's current attack range
/// plus the AoE-widened additional range (`225 + aoe_bonus`).
pub const fn anchor_smash_radius(attack_range: i32, aoe_bonus: i32) -> i32 {
    attack_range + ANCHOR_SMASH_ADDITIONAL_RANGE + aoe_bonus
}

/// Permanent `(max_hp, attack_range, damage_block)` bonuses from `stacks` of Leviathan's Catch.
pub const fn leviathans_catch_bonuses(stacks: u32) -> (i32, i32, i32) {
    let s = if stacks > i32::MAX as u32 {
        i32::MAX
    } else {
        stacks as i32
    };
    (
        s.saturating_mul(LEVIATHANS_CATCH_HEALTH_BONUS),
        s.saturating_mul(LEVIATHANS_CATCH_ATTACK_RANGE),
        s.saturating_mul(LEVIATHANS_CATCH_DAMAGE_BLOCK),
    )
}
