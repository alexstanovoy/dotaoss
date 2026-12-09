//! Dota 7.42a VScript oracle compilation, native `bota` IR execution, opt-in `bota_testkit`
//! scenario recording (`BOTA_EXPORT_VSCRIPT`), Rust test emission, and differential fuzzing.

pub mod catalog;
pub mod compiler;
pub mod fuzzer;
mod fuzzer_expanded;
pub mod ir;
pub(crate) mod recorder;
pub mod runner;
pub mod rust_emit;

pub use compiler::{CompileError, VscriptOptions, compile_to_vscript};
pub use fuzzer::{FuzzConfig, FuzzRng, generate_calibrated_scenario, shrink_scenario};
pub use ir::{
    ActorProps, AssertionIr, AssertionKind, AssertionOutcome, BotaRunResult, CheatOpIr,
    CheckpointCapture, CheckpointIr, ControlKindIr, CreepTierIr, DamageKindIr, DotaBugRef,
    HeroSetupIr, LaneCreepKindIr, LearnedAbilityIr, ModifierSetupIr, NeutralItemIr, OracleEvidence,
    OrderIr, Pos2, PropertyDiff, SCENARIO_IR_SCHEMA_VERSION, ScenarioIr, SpawnUnitKindIr,
    StatusFlagKind, StepIr, TeamIr, TreeSetupIr, UnitSetupIr, UnsupportedReason, WaitEventIr,
};
pub use recorder::export_dir;
pub use runner::run_in_bota;
pub use rust_emit::{emit_bota_testkit_rust, hero_const_expr};
