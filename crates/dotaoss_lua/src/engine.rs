//! Unified Lua execution engine facade: `luagee` interpreter by default, or `luagee_aot_rt::host`
//! when compiled with feature `aot`.

#[cfg(not(feature = "aot"))]
pub use luagee::{
    Args, Error, GcStress, HostFunction, Keys, Limit, Limits, Loader, Lua, LuaError, MathMode,
    ModuleName, StrId, TableId, Value, Vm, number,
};

#[cfg(all(not(feature = "aot"), feature = "native", target_os = "linux"))]
pub use luagee::ModuleNameError;

#[cfg(feature = "aot")]
use luagee as _;

#[cfg(feature = "aot")]
pub use luagee_aot_rt::host::{
    Args, Error, GcStress, HostFunction, Keys, Limit, Limits, Loader, Lua, LuaError, MathMode,
    ModuleName, StrId, TableId, Value, Vm, number,
};

#[cfg(all(feature = "aot", feature = "native", target_os = "linux"))]
pub use luagee_aot_rt::host::ModuleNameError;

#[cfg(feature = "aot")]
#[allow(
    clippy::all,
    reason = "generated AOT module registry and machine-emitted Lua program modules"
)]
pub(crate) mod aot_registry {
    include!(concat!(env!("OUT_DIR"), "/aot_registry.rs"));
}

#[cfg(not(feature = "aot"))]
pub(crate) fn open_fallback(limits: Limits, keys: Keys) -> Result<Lua, Error> {
    Lua::new(limits, keys)
}

#[cfg(feature = "aot")]
pub(crate) fn open_fallback(limits: Limits, keys: Keys) -> Result<Lua, Error> {
    open_program(
        &aot_registry::fallback::PROGRAM,
        limits,
        keys,
        crate::DEFAULT_ASSUMED_STACK_BYTES,
    )
}

#[cfg(feature = "aot")]
pub(crate) fn open_program(
    program: &'static luagee_aot_rt::rt::Program,
    limits: Limits,
    keys: Keys,
    stack_bytes: usize,
) -> Result<Lua, Error> {
    limits.validate().map_err(Error::InvalidLimits)?;
    let mut lua = Lua::open(program, limits, keys);
    lua.set_stack_bytes(stack_bytes);
    Ok(lua)
}

#[cfg(feature = "aot")]
pub(crate) fn non_fuel_limits_match_compiled(limits: Limits) -> bool {
    let compiled = crate::SCRIPT_LIMITS;
    limits
        .with_fuel_per_call(compiled.fuel_per_call)
        .with_fuel_per_tick(compiled.fuel_per_tick)
        == compiled
}

#[cfg(feature = "aot")]
pub(crate) fn lookup_pack(
    fingerprint: &[u8; 32],
    prepare: bool,
    limits: Limits,
) -> Option<&'static luagee_aot_rt::rt::Program> {
    if !prepare {
        warn_unmatched_pack_once("module bank was not prepared with prepare_workshop()");
        return None;
    }
    if !non_fuel_limits_match_compiled(limits) {
        warn_unmatched_pack_once("non-fuel runtime limits differ from compiled SCRIPT_LIMITS");
        return None;
    }
    if let Some((_, program)) = aot_registry::PACKS.iter().find(|(fp, _)| fp == fingerprint) {
        return Some(program);
    }
    #[cfg(test)]
    if let Some((_, program)) = aot_registry::TEST_FIXTURES
        .iter()
        .find(|(fp, _)| fp == fingerprint)
    {
        return Some(program);
    }
    warn_unmatched_pack_once(
        "source fingerprint did not match any compiled pack (check pack root and bots/ or game/ key prefixes)",
    );
    None
}

#[cfg(feature = "aot")]
fn warn_unmatched_pack_once(reason: &str) {
    use std::sync::atomic::{AtomicBool, Ordering};

    static WARNED: AtomicBool = AtomicBool::new(false);
    let compiled_packs = aot_pack_count();
    if compiled_packs == 0 || WARNED.swap(true, Ordering::Relaxed) {
        return;
    }
    #[cfg(feature = "native")]
    tracing::warn!(
        compiled_packs,
        reason,
        "AOT packs were compiled into this binary but a loaded module bank fell back to open-mode evaluator"
    );
    #[cfg(not(feature = "native"))]
    eprintln!(
        "warning: dotaoss_lua: {compiled_packs} AOT pack(s) compiled into binary but loaded module bank fell back to open-mode evaluator ({reason})"
    );
}

/// Number of user bot packs compiled ahead of time into this binary via `DOTAOSS_AOT_PACKS`.
#[must_use]
pub fn aot_pack_count() -> usize {
    #[cfg(feature = "aot")]
    {
        aot_registry::PACK_COUNT
    }
    #[cfg(not(feature = "aot"))]
    {
        0
    }
}

#[cfg(not(feature = "aot"))]
#[inline(always)]
pub(crate) fn with_vm<R>(lua: &mut Lua, f: impl FnOnce(&mut Vm) -> R) -> R {
    f(lua.vm())
}

#[cfg(feature = "aot")]
#[inline(always)]
pub(crate) fn with_vm<R>(lua: &mut Lua, f: impl FnOnce(&mut Vm<'_>) -> R) -> R {
    let mut vm = lua.vm();
    f(&mut vm)
}

#[cfg(feature = "aot")]
pub(crate) fn explain(lua: &mut Lua, enabled: bool) {
    lua.explain(enabled);
}

#[cfg(not(feature = "aot"))]
pub(crate) fn explain(_lua: &mut Lua, _enabled: bool) {}

#[cfg(feature = "aot")]
pub(crate) fn take_explained(lua: &mut Lua) -> Vec<String> {
    lua.explained()
}

#[cfg(not(feature = "aot"))]
pub(crate) fn take_explained(_lua: &mut Lua) -> Vec<String> {
    Vec::new()
}
