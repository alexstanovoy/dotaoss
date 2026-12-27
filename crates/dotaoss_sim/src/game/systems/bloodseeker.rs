//! Bloodseeker (`npc_dota_hero_bloodseeker`): Bloodrage, Blood Rite, Thirst,
//! Sanguivore (innate), and Rupture.

/// Maximum single-tick displacement (world units) that deals Rupture movement damage.
/// Teleports and long blinks exceeding 1300 units deal zero damage.
pub const RUPTURE_MAX_STEP_UNITS: i64 = 1300;

/// Ticks between Rupture movement damage instances (~0.25s at 30 TPS).
pub const RUPTURE_BEAT_TICKS: u8 = 8;
