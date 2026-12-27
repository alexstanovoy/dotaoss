//! Dota 7.42a VScript oracle compilation, native `DotaOSS` IR execution, opt-in `dotaoss_testkit`
//! scenario recording (`DOTAOSS_EXPORT_VSCRIPT`), Rust test emission, and differential fuzzing.

pub mod catalog;
pub mod compiler;
pub mod fuzzer;
mod fuzzer_expanded;
pub mod ir;
pub mod order_encode;
pub(crate) mod recorder;
pub mod runner;
pub mod rust_emit;

pub use compiler::{CompileError, VscriptOptions, compile_to_vscript};
pub use fuzzer::{FuzzConfig, FuzzRng, generate_calibrated_scenario, shrink_scenario};
pub use ir::{
    ActorProps, AssertionIr, AssertionKind, AssertionOutcome, CheatOpIr, CheckpointCapture,
    CheckpointIr, ControlKindIr, CreepTierIr, DamageByKind, DamageKindIr, DotaBugRef,
    DotaOSSRunResult, HeroSetupIr, LaneCreepKindIr, LearnedAbilityIr, ModifierSetupIr,
    NeutralItemIr, OracleEvidence, OrderIr, Pos2, PropertyDiff, SCENARIO_IR_SCHEMA_VERSION,
    ScenarioIr, SpawnUnitKindIr, StatusFlagKind, StepIr, TeamIr, TreeSetupIr, UnitSetupIr,
    UnsupportedReason, WaitEventIr,
};
pub use recorder::export_dir;
pub use runner::run_in_dotaoss_with;
pub use rust_emit::{emit_dotaoss_testkit_rust, hero_const_expr};
