//! Lua bot bindings over filtered client sessions. The interpreter is provided by luagee.

#![forbid(unsafe_code)]

#[cfg(test)]
extern crate self as dotaoss_lua;
/// The fixtures the integration test binaries share, compiled once for the in-crate tests too.
#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod test_support;

#[path = "../aot_host_spec.rs"]
pub(crate) mod aot_host_spec;
#[cfg(test)]
mod aot_tests;
mod api;
mod catalogue_keys;
mod cell_sight;
mod defaults;
mod engine;
mod handles;
mod math;
mod modules;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
pub mod native;
mod state;
pub mod statistics;
mod team;
mod vector;

pub use crate::engine::{GcStress, Keys, Limits, Loader, MathMode, ModuleName, aot_pack_count};

/// Whether this crate was built with ahead-of-time Lua compilation support (`feature = "aot"`).
#[must_use]
pub const fn aot_enabled() -> bool {
    cfg!(feature = "aot")
}

/// Conservative native thread stack size assumed by a newly created [`LuaTeam`] before the host
/// announces a larger stack via [`LuaTeam::set_stack_bytes`] (2 MiB, matching `std::thread`'s
/// default). This ensures callers on default-sized threads receive a catchable Lua `"stack
/// overflow"` error rather than a native stack overflow abort.
pub const DEFAULT_ASSUMED_STACK_BYTES: usize = 2 << 20;

/// Recommended native thread stack size in bytes (16 MiB) for worker and arena threads running a
/// [`LuaTeam`].
pub const RECOMMENDED_STACK_BYTES: usize = 16 << 20;

/// Recommended native thread stack size in bytes for running a [`LuaTeam`] under `limits`.
///
/// Spawn dedicated worker or arena threads with this stack size (16 MiB) and call
/// [`LuaTeam::set_stack_bytes`] near the top of that thread so `luagee_aot_rt`'s stack guard
/// matches the thread's real stack. Newly constructed [`LuaTeam`] instances conservatively assume
/// [`DEFAULT_ASSUMED_STACK_BYTES`] (2 MiB) until [`LuaTeam::set_stack_bytes`] is called.
///
/// Under `feature = "aot"`, 16 MiB handles normal bot packs cleanly while turning unbounded
/// recursion into a catchable Lua `"stack overflow"` error without multi-gigabyte stacks.
/// **Parity exception:** deeply recursive Lua functions with large native frames (e.g. ~60 live
/// table-valued locals across each recursive call) hit the 16 MiB native stack guard earlier
/// (~1,750 frames) and spend less fuel than the interpreter's 10,000-frame limit; exact fuel and
/// depth parity on such deep recursion requires a thread stack of at least 128 MiB (with a
/// matching [`LuaTeam::set_stack_bytes`] call).
#[must_use]
pub fn required_stack_size(_limits: &Limits) -> usize {
    RECOMMENDED_STACK_BYTES
}

pub use crate::aot_host_spec::{SCRIPT_LIMITS, SCRIPT_UPVALUES};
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
    Lua(crate::engine::Error),
    Callback(crate::engine::LuaError),
}

impl From<crate::engine::Error> for BindingError {
    fn from(error: crate::engine::Error) -> Self {
        Self::Lua(error)
    }
}

impl From<crate::engine::LuaError> for BindingError {
    fn from(error: crate::engine::LuaError) -> Self {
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
