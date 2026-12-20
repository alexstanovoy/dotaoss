#![expect(clippy::unwrap_used, reason = "integration test helpers")]

#[path = "../support/mod.rs"]
mod support;

mod ability_slots;
mod callback_commits;
#[cfg(feature = "native")]
mod census;
mod deterministic_math;
mod dota_conformance;
mod dota_leniency;
mod dota_surface;
#[cfg(all(feature = "native", target_os = "linux"))]
mod embedding_statistics;
#[cfg(all(feature = "native", target_os = "linux"))]
mod fixed_hero;
mod fixed_script_fuel;
#[cfg(feature = "native")]
mod full_team;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod function_upvalues;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod gameplay_audit_regressions;
mod handle_retention;
mod hostile;
#[cfg(feature = "native")]
mod live_draft;
#[cfg(all(feature = "native", target_os = "linux"))]
mod local_scripts;
mod modules;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod movement_stability;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod native_driver;
#[cfg(all(feature = "native", target_os = "linux"))]
mod native_files;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod native_worker;
mod observation_invariance;
#[cfg(all(feature = "native", not(target_arch = "wasm32")))]
mod pack_callback_contract;
mod r10_audit;
mod r11_audit;
mod r6_abilities;
mod r6_actions_shop;
mod r7_audit;
mod r8_audit;
mod r9_audit;
mod scheduling;
mod stage3_workshop;
mod workshop_audit_regressions;
mod workshop_host;
