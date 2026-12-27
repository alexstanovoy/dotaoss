//! Re-exports closed item and script value types from [`dotaoss_data`].

pub use dotaoss_data::{
    Behavior, Dispel, ITEM_CURIO_PREFIX, Immunity, ItemData, ItemLimits, Ms, ScriptData,
    ScriptValue, StockData, str_eq,
};

/// Re-exported closed script decimal type from [`dotaoss_data`].
pub type Dec = dotaoss_data::Dec;

/// Legacy compatibility bridge kept for unmigrated simulation-system and test callers while
/// `dotaoss_data::Dec` itself is `#[non_exhaustive]`. Enforced shrink-only across all production
/// crates by `tools/no_systems_gameplay_consts.py`.
#[doc(hidden)]
#[allow(
    non_snake_case,
    reason = "legacy Dec(...) constructor bridge for systems"
)]
#[must_use]
pub const fn Dec(milli: i32) -> Dec {
    dotaoss_data::Dec::from_legacy_milli(milli)
}
