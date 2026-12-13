//! Pure integer formulas for Witch Doctor's abilities.

/// Paralyzing Cask damage on hit `bounce_index` (`0` = primary hit, `1` = first bounce, ...):
/// `base_damage + bounce_index * bounce_bonus_damage`.
#[inline]
pub const fn paralyzing_cask_damage(
    base_damage: i32,
    bounce_bonus_damage: i32,
    bounce_index: u8,
) -> i32 {
    base_damage + bounce_bonus_damage * bounce_index as i32
}

/// Maledict burst damage from `start_hp` to `current_hp` at `burst_pct` (`16/24/32/40%`).
/// Never negative if the victim gained health.
#[inline]
pub const fn maledict_burst_damage(start_hp: i32, current_hp: i32, burst_pct: u8) -> i32 {
    let lost = start_hp - current_hp;
    if lost <= 0 {
        return 0;
    }
    (lost as i64 * burst_pct as i64 / 100) as i32
}

/// Death Ward attack interval in units of `1/3 ms` (`1 tick = 100` units = `33.333... ms`).
/// Base BAT is `0.22s` (`220ms` = `660` units); Voodoo Switcheroo applies `-as_reduction` attack
/// speed (`base_as = 100`, so `100 - 45 = 55` => `660 * 100 / 55 = 1200` units = `0.40s` exact).
#[inline]
pub const fn death_ward_interval_third_ms(as_reduction: i32) -> u16 {
    let effective_as = 100 - as_reduction;
    assert!(effective_as > 0, "positive attack speed");
    (660 * 100 / effective_as) as u16
}
