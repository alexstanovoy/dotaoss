//! Lua bot bindings over filtered client sessions. The interpreter is provided by luagee.

#![forbid(unsafe_code)]

#[cfg(test)]
extern crate self as dotaoss_lua;
/// The fixtures the integration test binaries share, compiled once for the in-crate tests too.
#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod test_support;

mod api;
mod catalogue_keys;
mod cell_sight;
mod defaults;
mod handles;
mod math;
mod modules;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub mod native;
mod state;
pub mod statistics;
mod team;
mod vector;

pub use luagee::{GcStress, Keys, Limits, Loader, MathMode, ModuleName};

/// The outer locals one script function may capture in the host: the reference game's script runtime accepts up to 120
/// upvalues per function, and scripts written for it rely on that.
pub const SCRIPT_UPVALUES: u8 = 120;
/// The Workshop host budget admits the 30 million iterations observed in one Dota 7.42a Think.
/// A team tick can also cover that budget for each of the five seats and the team hook.
/// Transcendental math is bit-identical across platforms for seeded runs and re-fed replays.
pub const SCRIPT_LIMITS: Limits = Limits::DEFAULT
    .with_fuel_per_call(100_000_000)
    .with_fuel_per_tick(600_000_000)
    .with_function_upvalues(SCRIPT_UPVALUES)
    .with_module_size(4 << 20)
    .with_math_mode(MathMode::Deterministic);
const _: () = assert!(matches!(SCRIPT_LIMITS.math_mode, MathMode::Deterministic));
pub use modules::ModuleBank;
pub use state::CmAction;
pub use team::*;

/// A setup or session contract error; script failures are reported per bot in `TeamTurn`.
#[derive(Debug)]
pub enum BindingError {
    Configuration(&'static str),
    Session {
        slot: dotaoss_proto::SlotId,
        error: dotaoss_client_sdk::SessionError,
    },
    Source {
        path: String,
        reason: String,
    },
    Lua(luagee::Error),
    Callback(luagee::LuaError),
}

impl From<luagee::Error> for BindingError {
    fn from(error: luagee::Error) -> Self {
        Self::Lua(error)
    }
}

impl From<luagee::LuaError> for BindingError {
    fn from(error: luagee::LuaError) -> Self {
        Self::Callback(error)
    }
}

impl std::fmt::Display for BindingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Configuration(message) => f.write_str(message),
            Self::Session { slot, error } => write!(f, "seat {}: {error}", slot.index()),
            Self::Source { path, reason } => write!(f, "module source {path:?}: {reason}"),
            Self::Lua(error) => error.fmt(f),
            Self::Callback(error) => write!(f, "callback setup failed: {error:?}"),
        }
    }
}

impl std::error::Error for BindingError {}
