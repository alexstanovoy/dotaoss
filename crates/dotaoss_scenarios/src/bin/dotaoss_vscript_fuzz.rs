//! Differential fuzzer and VScript oracle CLI for `dotaoss_testkit` <-> Dota 7.42a.
//!
//! Subcommands:
//!   - `fuzz`: Generate calibrated scenarios across all 128 heroes, run in `DotaOSS` and live
//!     headless Dota 7.42a (via `tools/vscript_oracle.py`), shrink mismatches, and auto-emit
//!     standalone compiling `dotaoss_testkit` Rust `#[test]` files. Supports `--count N` and
//!     `--infinite` continuous fuzzing mode.
//!   - `compile`: Compile `.scenario.json` files into Dota 7.42a `.lua` VScripts.
//!   - `run-dotaoss`: Execute `.scenario.json` files natively in `DotaOSS` and dump `DotaOSSRunResult` JSON.
//!   - `emit-test`: Emit a standalone `dotaoss_testkit` Rust `#[test]` from a scenario + evidence JSON.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

use dotaoss_testkit::vscript::{
    DotaOSSRunResult, FuzzConfig, OracleEvidence, PropertyDiff, ScenarioIr, VscriptOptions,
    compile_to_vscript, emit_dotaoss_testkit_rust, generate_calibrated_scenario,
    run_in_dotaoss_with, shrink_scenario,
};
use serde::{Deserialize, Serialize};

use dotaoss_testkit::vscript::fuzzer::{
    generate_hero_ability_scenario, generate_item_passive_scenario,
    generate_neutral_passive_scenario,
};

// Per-case documents and aggregate reports share the Python runner's byte budgets.
const MAX_SCENARIO_BYTES: u64 = 16 << 20;
const MAX_REPORT_BYTES: u64 = 64 << 20;

fn read_json<T: serde::de::DeserializeOwned>(path: &Path, limit: u64) -> Result<T, String> {
    let file = fs::File::open(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    decode_json(path, file, limit)
}

fn decode_json<T: serde::de::DeserializeOwned>(
    path: &Path,
    reader: impl Read,
    limit: u64,
) -> Result<T, String> {
    // Limit the stream itself. A stat alone would miss growth and non-regular files.
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("read {}: {error}", path.display()))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{} exceeds {limit} bytes", path.display()));
    }
    serde_json::from_slice(&bytes).map_err(|error| format!("parse {}: {error}", path.display()))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        print_usage();
        return ExitCode::SUCCESS;
    }
    let res = match args[0].as_str() {
        "fuzz" => cmd_fuzz(&args[1..]),
        "compile" => cmd_compile(&args[1..]),
        "run-dotaoss" => cmd_run_dotaoss(&args[1..]),
        "emit-test" => cmd_emit_test(&args[1..]),
        other => Err(format!(
            "unknown subcommand '{other}' (use fuzz|compile|run-dotaoss|emit-test)"
        )),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dotaoss_vscript_fuzz: {err}");
            ExitCode::FAILURE
        }
    }
}

fn print_usage() {
    println!(
        "Usage:\n\
         \x20 dotaoss_vscript_fuzz fuzz --seed <u64> [--count <N> | --infinite] --batch-size <K> --out-dir <dir>\n\
         \x20   [--dota-game-dir <dir>] [--work-dir <dir>] [--home-dir <dir>] [--steamclient-so <path>]\n\
         \x20   [--oracle-script <path>] [--timescale <f64>] [--port <u16>] [--netcon-port <u16>] [--dotaoss-only]\n\
         \x20   [--item-passives | --hero-abilities | --neutral-passives] [--start-index <N>]\n\
         \x20 dotaoss_vscript_fuzz compile <in-file-or-dir> <out-dir>\n\
         \x20 dotaoss_vscript_fuzz run-dotaoss <in-file-or-dir> <out-json>\n\
         \x20 dotaoss_vscript_fuzz emit-test <scenario.json> <evidence.json> <out.rs>"
    );
}

struct FuzzCli {
    seed: u64,
    count: usize,
    infinite: bool,
    batch_size: usize,
    out_dir: PathBuf,
    dota_game_dir: Option<PathBuf>,
    work_dir: Option<PathBuf>,
    home_dir: Option<PathBuf>,
    steamclient_so: Option<PathBuf>,
    oracle_script: PathBuf,
    timescale: f64,
    port: u16,
    netcon_port: u16,
    dotaoss_only: bool,
    item_passives: bool,
    hero_abilities: bool,
    neutral_passives: bool,
    start_index: usize,
}

fn parse_fuzz_cli(args: &[String]) -> Result<FuzzCli, String> {
    let mut seed = 1u64;
    let mut count = 100usize;
    let mut infinite = false;
    let mut batch_size = 40usize;
    let mut out_dir: Option<PathBuf> = None;
    let mut dota_game_dir: Option<PathBuf> = None;
    let mut work_dir: Option<PathBuf> = None;
    let mut home_dir: Option<PathBuf> = None;
    let mut steamclient_so: Option<PathBuf> = None;
    let mut oracle_script = PathBuf::from("tools/vscript_oracle.py");
    let mut timescale = 10.0f64;
    let mut port = 0u16;
    let mut netcon_port = 0u16;
    let mut dotaoss_only = false;
    let mut item_passives = false;
    let mut hero_abilities = false;
    let mut neutral_passives = false;
    let mut start_index = 0usize;

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let next = |i: &mut usize, name: &str| -> Result<String, String> {
            *i += 1;
            args.get(*i)
                .cloned()
                .ok_or_else(|| format!("missing value for {name}"))
        };
        match flag {
            "--seed" => {
                seed = next(&mut i, "--seed")?
                    .parse()
                    .map_err(|e| format!("bad --seed: {e}"))?
            }
            "--count" => {
                count = next(&mut i, "--count")?
                    .parse()
                    .map_err(|e| format!("bad --count: {e}"))?
            }
            "--infinite" => infinite = true,
            "--batch-size" => {
                batch_size = next(&mut i, "--batch-size")?
                    .parse()
                    .map_err(|e| format!("bad --batch-size: {e}"))?
            }
            "--out-dir" => out_dir = Some(PathBuf::from(next(&mut i, "--out-dir")?)),
            "--dota-game-dir" => {
                dota_game_dir = Some(PathBuf::from(next(&mut i, "--dota-game-dir")?))
            }
            "--work-dir" => work_dir = Some(PathBuf::from(next(&mut i, "--work-dir")?)),
            "--home-dir" => home_dir = Some(PathBuf::from(next(&mut i, "--home-dir")?)),
            "--steamclient-so" => {
                steamclient_so = Some(PathBuf::from(next(&mut i, "--steamclient-so")?))
            }
            "--oracle-script" => oracle_script = PathBuf::from(next(&mut i, "--oracle-script")?),
            "--timescale" => {
                timescale = next(&mut i, "--timescale")?
                    .parse()
                    .map_err(|e| format!("bad --timescale: {e}"))?
            }
            "--port" => {
                port = next(&mut i, "--port")?
                    .parse()
                    .map_err(|e| format!("bad --port: {e}"))?
            }
            "--netcon-port" => {
                netcon_port = next(&mut i, "--netcon-port")?
                    .parse()
                    .map_err(|e| format!("bad --netcon-port: {e}"))?
            }
            "--dotaoss-only" => dotaoss_only = true,
            "--item-passives" => item_passives = true,
            "--hero-abilities" => hero_abilities = true,
            "--neutral-passives" => neutral_passives = true,
            "--start-index" => {
                start_index = next(&mut i, "--start-index")?
                    .parse()
                    .map_err(|e| format!("bad --start-index: {e}"))?;
            }
            other => return Err(format!("unknown flag '{other}'")),
        }
        i += 1;
    }

    let out_dir = out_dir.ok_or_else(|| "--out-dir is required".to_string())?;
    if [item_passives, hero_abilities, neutral_passives]
        .into_iter()
        .filter(|&enabled| enabled)
        .count()
        > 1
    {
        return Err("choose only one catalogue".into());
    }
    Ok(FuzzCli {
        seed,
        count: count.max(1),
        infinite,
        batch_size: batch_size.max(1),
        out_dir,
        dota_game_dir,
        work_dir,
        home_dir,
        steamclient_so,
        oracle_script,
        timescale,
        port,
        netcon_port,
        dotaoss_only,
        item_passives,
        hero_abilities,
        neutral_passives,
        start_index,
    })
}

#[derive(Debug, Deserialize)]
struct OracleReport {
    #[serde(default)]
    dota_build: String,
    #[serde(default)]
    wall_secs: f64,
    #[serde(default)]
    cases: Vec<OracleCaseReport>,
}

#[derive(Debug, Deserialize)]
struct OracleCaseReport {
    scenario: String,
    status: String,
    #[serde(default)]
    error: Option<String>,
    #[serde(default)]
    failed_assertions: Vec<OracleAssertionFail>,
    #[serde(default)]
    diffs: Vec<PropertyDiff>,
}

#[derive(Debug, Deserialize)]
struct OracleAssertionFail {
    #[serde(default)]
    checkpoint: String,
    #[serde(default)]
    actor: String,
    #[serde(default)]
    property: String,
    #[serde(default)]
    expected: String,
    #[serde(default)]
    actual: String,
}

#[derive(Debug, Serialize)]
struct FuzzSummary {
    seed: u64,
    batches_completed: usize,
    total_generated: usize,
    dotaoss_wall_secs: f64,
    dotaoss_scenarios_per_sec: f64,
    dota_executed: usize,
    dota_passed: usize,
    dota_xfail: usize,
    dota_xpass: usize,
    dota_mismatches: usize,
    dota_errors: usize,
    dota_wall_secs: f64,
    dota_scenarios_per_min: f64,
    mismatch_files: Vec<String>,
}

#[allow(
    clippy::float_arithmetic,
    reason = "throughput and elapsed duration reporting"
)]
fn cmd_fuzz(args: &[String]) -> Result<(), String> {
    let cli = parse_fuzz_cli(args)?;
    fs::create_dir_all(&cli.out_dir).map_err(|e| format!("create out-dir: {e}"))?;
    let mismatches_dir = cli.out_dir.join("mismatches");
    fs::create_dir_all(&mismatches_dir).map_err(|e| format!("create mismatches dir: {e}"))?;

    let mut total_generated = 0usize;
    let mut dotaoss_wall = 0.0f64;
    let mut dota_executed = 0usize;
    let mut dota_passed = 0usize;
    let mut dota_xfail = 0usize;
    let mut dota_xpass = 0usize;
    let mut dota_mismatches = 0usize;
    let mut dota_errors = 0usize;
    let mut dota_wall = 0.0f64;
    let mut mismatch_files: Vec<String> = Vec::new();
    let mut next_index = cli.start_index;
    let mut batch_idx = 0usize;

    let cfg = FuzzConfig {
        seed: cli.seed,
        ..FuzzConfig::default()
    };

    while cli.infinite || total_generated < cli.count {
        batch_idx += 1;
        let want = if cli.infinite {
            cli.batch_size
        } else {
            cli.batch_size.min(cli.count - total_generated)
        };
        let batch_dir = cli.out_dir.join(format!("batch_{batch_idx:04}"));
        fs::create_dir_all(&batch_dir).map_err(|e| format!("create batch dir: {e}"))?;

        let t_dotaoss = Instant::now();
        let mut batch_scenarios: Vec<(ScenarioIr, DotaOSSRunResult)> = Vec::with_capacity(want);
        let mut attempts = 0usize;
        while batch_scenarios.len() < want && attempts < want * 4 {
            let idx = next_index;
            next_index += 1;
            attempts += 1;
            let generated = if cli.item_passives {
                generate_item_passive_scenario(&dotaoss_world::KITS, idx, &cfg)
            } else if cli.hero_abilities {
                generate_hero_ability_scenario(&dotaoss_world::KITS, idx, &cfg)
            } else if cli.neutral_passives {
                generate_neutral_passive_scenario(&dotaoss_world::KITS, idx, &cfg)
            } else {
                generate_calibrated_scenario(&dotaoss_world::KITS, idx, &cfg)
            };
            match generated {
                Ok((sc, res)) => {
                    if let Ok(lua) = compile_to_vscript(&sc, &VscriptOptions::default()) {
                        let json_path = batch_dir.join(format!("{}.scenario.json", sc.name));
                        let lua_path = batch_dir.join(format!("{}.lua", sc.name));
                        fs::write(
                            &json_path,
                            serde_json::to_string_pretty(&sc).unwrap_or_default(),
                        )
                        .map_err(|e| format!("write scenario json: {e}"))?;
                        fs::write(&lua_path, lua).map_err(|e| format!("write lua: {e}"))?;
                        batch_scenarios.push((sc, res));
                    }
                }
                Err(error)
                    if (cli.item_passives || cli.hero_abilities || cli.neutral_passives)
                        && error.starts_with("end of ") =>
                {
                    break;
                }
                Err(error) if cli.item_passives || cli.hero_abilities || cli.neutral_passives => {
                    eprintln!("  [skip] catalogue index {idx}: {error}");
                }
                Err(_) => continue,
            }
        }
        if batch_scenarios.is_empty() {
            break;
        }
        dotaoss_wall += t_dotaoss.elapsed().as_secs_f64();
        total_generated += batch_scenarios.len();

        let dotaoss_results_path = batch_dir.join("dotaoss_results.json");
        let dotaoss_list: Vec<&DotaOSSRunResult> = batch_scenarios.iter().map(|(_, r)| r).collect();
        fs::write(
            &dotaoss_results_path,
            serde_json::to_string_pretty(&dotaoss_list).map_err(|e| format!("json: {e}"))?,
        )
        .map_err(|e| format!("write dotaoss_results.json: {e}"))?;

        if !cli.dotaoss_only {
            let oracle_out = batch_dir.join("oracle_report.json");
            let work_dir = cli
                .work_dir
                .clone()
                .unwrap_or_else(|| cli.out_dir.join("oracle_work"));
            let mut cmd = Command::new("python3");
            cmd.arg(&cli.oracle_script)
                .arg("--work-dir")
                .arg(&work_dir)
                .arg("--scenarios")
                .arg(&batch_dir)
                .arg("--dotaoss-results")
                .arg(&dotaoss_results_path)
                .arg("--out-json")
                .arg(&oracle_out)
                .arg("--batch-size")
                .arg(cli.batch_size.to_string())
                .arg("--timescale")
                .arg(format!("{:.2}", cli.timescale))
                .arg("--port")
                .arg(cli.port.to_string())
                .arg("--netcon-port")
                .arg(cli.netcon_port.to_string());
            if let Some(d) = &cli.dota_game_dir {
                cmd.arg("--dota-game-dir").arg(d);
            }
            if let Some(h) = &cli.home_dir {
                cmd.arg("--home-dir").arg(h);
            }
            if let Some(s) = &cli.steamclient_so {
                cmd.arg("--steamclient-so").arg(s);
            }
            let status = cmd
                .status()
                .map_err(|e| format!("spawn {}: {e}", cli.oracle_script.display()))?;
            if !status.success() {
                return Err(format!("vscript_oracle.py exited with {status}"));
            }
            let report: OracleReport = read_json(&oracle_out, MAX_REPORT_BYTES)?;
            dota_wall += report.wall_secs;

            for case in &report.cases {
                dota_executed += 1;
                match case.status.as_str() {
                    "pass" => dota_passed += 1,
                    "xfail" => dota_xfail += 1,
                    "xpass" => {
                        dota_xpass += 1;
                        eprintln!(
                            "  [xpass] {}: expected Dota bug PASSED in live Dota (check if Valve fixed it)",
                            case.scenario
                        );
                    }
                    "mismatch" => {
                        dota_mismatches += 1;
                        if let Some((sc, _)) = batch_scenarios
                            .iter()
                            .find(|(s, _)| s.name == case.scenario)
                        {
                            let first_cp = case
                                .failed_assertions
                                .first()
                                .map(|a| a.checkpoint.as_str())
                                .or_else(|| case.diffs.first().map(|d| d.checkpoint.as_str()));
                            let shrunk = shrink_scenario(sc, first_cp);
                            let mut diffs = case.diffs.clone();
                            for fa in &case.failed_assertions {
                                diffs.push(PropertyDiff {
                                    checkpoint: fa.checkpoint.clone(),
                                    actor: fa.actor.clone(),
                                    property: fa.property.clone(),
                                    dotaoss_value: fa.expected.clone(),
                                    dota_value: fa.actual.clone(),
                                });
                            }
                            let evidence = OracleEvidence {
                                dota_build: if report.dota_build.is_empty() {
                                    "7.42a (build unknown)".to_string()
                                } else {
                                    report.dota_build.clone()
                                },
                                seed: Some(cli.seed),
                                summary: format!(
                                    "{} mismatch(es) between DotaOSS and Dota 7.42a",
                                    diffs.len()
                                ),
                                diffs,
                            };
                            let stem = &shrunk.name;
                            let sc_file = mismatches_dir.join(format!("{stem}.scenario.json"));
                            let ev_file = mismatches_dir.join(format!("{stem}.evidence.json"));
                            let rs_file = mismatches_dir.join(format!("{stem}.rs"));
                            if let Err(err) = fs::write(
                                &sc_file,
                                serde_json::to_string_pretty(&shrunk).unwrap_or_default(),
                            ) {
                                eprintln!(
                                    "dotaoss_vscript_fuzz: failed to write {}: {err}",
                                    sc_file.display()
                                );
                            }
                            if let Err(err) = fs::write(
                                &ev_file,
                                serde_json::to_string_pretty(&evidence).unwrap_or_default(),
                            ) {
                                eprintln!(
                                    "dotaoss_vscript_fuzz: failed to write {}: {err}",
                                    ev_file.display()
                                );
                            }
                            let rust_src = emit_dotaoss_testkit_rust(&shrunk, &evidence);
                            if let Err(err) = fs::write(&rs_file, rust_src) {
                                eprintln!(
                                    "dotaoss_vscript_fuzz: failed to write {}: {err}",
                                    rs_file.display()
                                );
                            }
                            mismatch_files.push(rs_file.display().to_string());
                        }
                    }
                    _ => {
                        dota_errors += 1;
                        if let Some(err) = &case.error {
                            eprintln!("  [error] {}: {err}", case.scenario);
                        }
                    }
                }
            }
        }

        let summary = FuzzSummary {
            seed: cli.seed,
            batches_completed: batch_idx,
            total_generated,
            dotaoss_wall_secs: (dotaoss_wall * 1000.0).round() / 1000.0,
            dotaoss_scenarios_per_sec: if dotaoss_wall > 0.0 {
                ((total_generated as f64 / dotaoss_wall) * 100.0).round() / 100.0
            } else {
                0.0
            },
            dota_executed,
            dota_passed,
            dota_xfail,
            dota_xpass,
            dota_mismatches,
            dota_errors,
            dota_wall_secs: (dota_wall * 1000.0).round() / 1000.0,
            dota_scenarios_per_min: if dota_wall > 0.0 {
                ((dota_executed as f64 / dota_wall * 60.0) * 100.0).round() / 100.0
            } else {
                0.0
            },
            mismatch_files: mismatch_files.clone(),
        };
        let summary_path = cli.out_dir.join("fuzz_summary.json");
        fs::write(
            &summary_path,
            serde_json::to_string_pretty(&summary).unwrap_or_default(),
        )
        .map_err(|e| format!("write fuzz_summary.json: {e}"))?;
        println!(
            "batch {batch_idx}: generated={total_generated} ({:.1} sc/s in DotaOSS) | dota exec={dota_executed} pass={dota_passed} xfail={dota_xfail} xpass={dota_xpass} mismatch={dota_mismatches} err={dota_errors} ({:.1} sc/min)",
            summary.dotaoss_scenarios_per_sec, summary.dota_scenarios_per_min
        );
    }

    Ok(())
}

fn collect_scenario_files(input: &Path) -> Result<Vec<PathBuf>, String> {
    if input.is_file() {
        return Ok(vec![input.to_path_buf()]);
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(input).map_err(|e| format!("read_dir {}: {e}", input.display()))? {
        let p = entry.map_err(|e| e.to_string())?.path();
        if p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".scenario.json"))
        {
            out.push(p);
        }
    }
    out.sort();
    Ok(out)
}

fn cmd_compile(args: &[String]) -> Result<(), String> {
    if args.len() != 2 {
        return Err("usage: dotaoss_vscript_fuzz compile <in-file-or-dir> <out-dir>".to_string());
    }
    let files = collect_scenario_files(Path::new(&args[0]))?;
    let out_dir = Path::new(&args[1]);
    fs::create_dir_all(out_dir).map_err(|e| format!("create {}: {e}", out_dir.display()))?;
    let mut ok_count = 0usize;
    let mut skip_count = 0usize;
    for file in files {
        let sc: ScenarioIr = read_json(&file, MAX_SCENARIO_BYTES)?;
        match compile_to_vscript(&sc, &VscriptOptions::default()) {
            Ok(lua) => {
                let stem = file
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("scenario.scenario.json")
                    .trim_end_matches(".scenario.json");
                fs::write(out_dir.join(format!("{stem}.lua")), lua)
                    .map_err(|e| format!("write lua: {e}"))?;
                ok_count += 1;
            }
            Err(_) => skip_count += 1,
        }
    }
    println!("compiled {ok_count} scenarios ({skip_count} skipped/unsupported)");
    Ok(())
}

fn cmd_run_dotaoss(args: &[String]) -> Result<(), String> {
    if args.len() != 2 {
        return Err(
            "usage: dotaoss_vscript_fuzz run-dotaoss <in-file-or-dir> <out-json>".to_string(),
        );
    }
    let files = collect_scenario_files(Path::new(&args[0]))?;
    let mut results = Vec::new();
    for file in files {
        let sc: ScenarioIr = read_json(&file, MAX_SCENARIO_BYTES)?;
        if let Ok(res) = run_in_dotaoss_with(&dotaoss_world::KITS, &sc) {
            results.push(res);
        }
    }
    let out_path = Path::new(&args[1]);
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("create parent: {e}"))?;
    }
    fs::write(
        out_path,
        serde_json::to_string_pretty(&results).map_err(|e| format!("json: {e}"))?,
    )
    .map_err(|e| format!("write {}: {e}", out_path.display()))?;
    println!(
        "ran {} scenarios in DotaOSS -> {}",
        results.len(),
        out_path.display()
    );
    Ok(())
}

fn cmd_emit_test(args: &[String]) -> Result<(), String> {
    if args.len() != 3 {
        return Err(
            "usage: dotaoss_vscript_fuzz emit-test <scenario.json> <evidence.json> <out.rs>"
                .to_string(),
        );
    }
    let sc: ScenarioIr = read_json(Path::new(&args[0]), MAX_SCENARIO_BYTES)?;
    let ev: OracleEvidence = read_json(Path::new(&args[1]), MAX_SCENARIO_BYTES)?;
    let code = emit_dotaoss_testkit_rust(&sc, &ev);
    fs::write(&args[2], code).map_err(|e| format!("write {}: {e}", args[2]))?;
    println!("emitted Rust test -> {}", args[2]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_json_at_the_limit_is_accepted_and_extra_bytes_are_charged_before_parsing() {
        let path = Path::new("input.json");
        let value: u32 = decode_json(path, &b"42"[..], 2).expect("exactly at the byte limit");
        assert_eq!(value, 42);
        let mut input = &b"not json"[..];
        let error = decode_json::<u32>(path, &mut input, 2).unwrap_err();
        assert_eq!(error, "input.json exceeds 2 bytes");
        assert_eq!(input, b" json");
    }

    #[test]
    fn a_short_invalid_document_has_a_parse_error_with_its_path() {
        let error = decode_json::<u32>(Path::new("report.json"), &b"!"[..], 2).unwrap_err();
        assert!(
            error.starts_with("parse report.json: expected value"),
            "{error}"
        );
    }
}
