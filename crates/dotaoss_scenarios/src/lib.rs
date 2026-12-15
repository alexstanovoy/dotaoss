//! Quantization and shared setup/assertion helpers for black-box E2E scenario suites.

#![forbid(unsafe_code)]

pub mod helpers;

use std::time::Duration;

/// Recover an integral interval between observations on the 30 Hz grid. Each endpoint
/// was independently rounded to nanoseconds, so truncating the difference loses a frame.
#[must_use]
pub fn frames(elapsed: Duration) -> i32 {
    i32::try_from((elapsed.as_nanos() * 30 + 500_000_000) / 1_000_000_000)
        .expect("scenario interval fits in i32 frames")
}

/// Whole HP gained from one lifesteal event and constant regeneration. The damage
/// packet rounds up, so actual damage is in (packet - 1, packet]. Health snapshots
/// floor independently. Regeneration is reported in Q16.16 per second.
#[track_caller]
pub fn assert_lifesteal(gained: i32, packet: i32, percent: i32, regen_raw: i32, elapsed: Duration) {
    assert!(packet > 0);
    let unit = 1_i64 << 16;
    let regen = i64::from(regen_raw) * i64::from(frames(elapsed)) / 30;
    let high = i64::from(packet) * unit;
    let low = high - unit + 1;
    let total = |raw: i64| raw * i64::from(percent) / 100 + regen;
    let range = total(low) / unit..=(total(high) + unit - 1) / unit;
    assert!(
        range.contains(&i64::from(gained)),
        "{gained} HP outside {range:?} for {percent}% of {packet} damage over {elapsed:?}"
    );
}
