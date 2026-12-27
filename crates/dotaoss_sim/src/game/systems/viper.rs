//! Viper's abilities: Poison Attack, Nethertoxin, Corrosive Skin,
//! Viper Strike, Scepter Nose Dive, and innate Predator.

use super::cadence::{beats, period_of};

/// Whether a burn laid `elapsed` ticks ago beats now: every `interval` ticks, the first of them a
/// whole interval in.
pub fn burn_beats(elapsed: u32, interval: u32) -> bool {
    elapsed > 0 && beats(elapsed, period_of(interval))
}
