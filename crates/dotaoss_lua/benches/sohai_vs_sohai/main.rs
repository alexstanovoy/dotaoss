//! Whole five-against-five matches of a public Workshop bot pack, Supercharged OpenHyperAI (SOHAI), against itself: what a
//! match of real scripts costs, with the world, every seat's view and both teams' Lua.
//!
//! ```text
//! cargo bench -p dotaoss_lua --features native --bench sohai_vs_sohai
//! cargo bench -p dotaoss_lua --features native --bench sohai_vs_sohai -- --seeds 1 --max-ticks 18000 --json
//! cargo bench -p dotaoss_lua --features native --bench sohai_vs_sohai -- --verify
//! ```
//!
//! The scripts are those of the commit in `packs.json`, and no others are measured. They are read from `--bot-dir`, else from
//! `DOTAOSS_SOHAI_DIR`, else from the cache of Workshop packs, into which `tools/bisect_workshop_determinism.py` fetches
//! them the first time.
//!
//! Scripts compiled ahead of time must play the same matches, so `--verify` holds them to the same pins. Cargo compiles them
//! when it builds the bench, and no speedup counts that time: for a pack of this size `rustc` needs well over half an hour and
//! 7 GiB of memory.
//!
//! ```text
//! DOTAOSS_AOT_PACKS=/a/checkout/bots cargo bench -p dotaoss_lua --features native,aot --bench sohai_vs_sohai -- --bot-dir /a/checkout/bots
//! ```
//!
//! `--test`, which the gate runs, needs neither the scripts nor a network: it plays a short match of a script of its own twice.

#![forbid(unsafe_code)]

#[cfg(target_os = "linux")]
mod duel;
#[cfg(target_os = "linux")]
mod pack;
#[cfg(target_os = "linux")]
#[path = "../../../dotaoss_world/benches/support/speedup.rs"]
mod speedup;
#[cfg(target_os = "linux")]
#[path = "../../tests/support/mod.rs"]
mod support;
#[cfg(target_os = "linux")]
#[path = "../../tests/support/workshop.rs"]
mod workshop;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    duel::main()
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    eprintln!("sohai_vs_sohai: the host loads bot packs from a directory on Linux alone");
    std::process::ExitCode::FAILURE
}
