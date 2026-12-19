#![forbid(unsafe_code)]

use dotaoss_client::{Net, Seated, join_seat};
use dotaoss_lua::{
    BotSeat, SCRIPT_LIMITS,
    native::{
        HeroSelection, NativeConfig, NativeTeam, TeamOutcome,
        cli::{self, escape_diagnostic as diagnostic},
        load_modules, play_team_recorded, prepare_team_lobby, random_keys,
    },
};
use dotaoss_proto::{HeroId, MapId, Role, RulePreset, SeatKey, Team};
use std::{path::PathBuf, process::ExitCode, time::Duration};

struct Credential {
    name: String,
    key: Option<SeatKey>,
}
struct Options {
    scripts: PathBuf,
    runtime: Option<PathBuf>,
    address: String,
    team: Team,
    map: Option<MapId>,
    rules: Option<RulePreset>,
    hero: HeroId,
    think_ms: Option<u64>,
    hero_selection: HeroSelection,
    hash_keys: Option<[u64; 2]>,
    rng_seed: Option<u64>,
    summary: Option<PathBuf>,
    replay: Option<PathBuf>,
    replay_team: bool,
    recording: Option<PathBuf>,
    seat: u8,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            scripts: PathBuf::new(),
            runtime: None,
            address: "127.0.0.1:4455".to_owned(),
            team: Team::Radiant,
            map: None,
            rules: None,
            hero: HeroId::SHADOW_FIEND,
            think_ms: None,
            hero_selection: HeroSelection::Pack,
            hash_keys: None,
            rng_seed: None,
            summary: None,
            replay: None,
            replay_team: false,
            recording: None,
            seat: 0,
        }
    }
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", diagnostic(error.as_ref()));
            ExitCode::FAILURE
        }
    }
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;

    let mut invalid_env = None;
    let filter = match std::env::var_os(EnvFilter::DEFAULT_ENV) {
        Some(_) => match EnvFilter::try_from_default_env() {
            Ok(filter) => filter,
            Err(err) => {
                invalid_env = Some(err.to_string());
                EnvFilter::new("warn")
            }
        },
        None => EnvFilter::new("warn"),
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    if let Some(error) = invalid_env {
        tracing::warn!(error = %error, "invalid RUST_LOG filter; falling back to warn");
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).take(33).collect();
    match args.as_slice() {
        [flag] if flag == "--help" => {
            println!(
                "dotaoss_botscript --scripts DIR [--hash-keys A,B --rng-seed N] [--summary-json PATH] [--record-views PATH | --replay-in PATH --seat N --replay-scope seat|team] [--selection pack|fixed] [--map dota|demo] [--rules default|solo_mid|hero_demo|captains_mode] [--team radiant|dire] [--address HOST:PORT] [--think-ms N] [--runtime-scripts DIR] [--hero KEY]\nDefault: hash keys and random seed come from OS entropy (printed at startup) and each turn is bounded by fuel and a wall deadline (--think-ms), so two runs of a match can differ.\nSupply both --hash-keys and --rng-seed for a reproducible fuel-only run without wall deadlines: the same pack, binary, keys, seed and game give the same orders. One of them alone changes nothing about the deadline.\nSummary measurement costs under 0.1 microseconds per API call and may change live discard timing; measured and unmeasured strength results are not comparable."
            );
            return Ok(());
        }
        [flag] if flag == "--api-catalogue" => {
            print!("{}", dotaoss_lua::LuaTeam::api_catalogue()?);
            return Ok(());
        }
        _ => {}
    }
    init_tracing();
    let options = options_from(args)?;
    let keys = match (options.hash_keys, options.rng_seed) {
        (Some(hash), Some(random)) => dotaoss_lua::Keys { hash, random },
        (hash, random) => {
            let fresh = random_keys()?;
            dotaoss_lua::Keys {
                hash: hash.unwrap_or(fresh.hash),
                random: random.unwrap_or(fresh.random),
            }
        }
    };
    println!(
        "script_keys hash_keys={},{} rng_seed={}",
        keys.hash[0], keys.hash[1], keys.random
    );
    let result = run_match(&options, keys);
    if let Err(error) = &result
        && let Some(path) = &options.summary
    {
        let mut stats = dotaoss_lua::statistics::RunStatistics::default();
        stats.failure(&error.to_string());
        stats.write_atomic(path, keys, serde_json::json!({"error":stats.first_error}))?;
    }
    result
}
fn run_match(options: &Options, keys: dotaoss_lua::Keys) -> Result<(), Box<dyn std::error::Error>> {
    if options.replay.is_some() {
        return run_recorded(options, keys);
    }
    run_live(options, keys)
}
fn run_recorded(
    options: &Options,
    keys: dotaoss_lua::Keys,
) -> Result<(), Box<dyn std::error::Error>> {
    let path = options.replay.as_ref().expect("recorded input");
    let modules = load_modules(&options.scripts, options.runtime.as_deref(), SCRIPT_LIMITS)?;
    let player = dotaoss_client::ReplayPlayer::load(path)?;
    let slot = dotaoss_proto::SlotId(options.seat);
    let result = if options.replay_team {
        dotaoss_lua::native::refeed_fixed_team(player, slot, modules, keys, |_, _| {})?
    } else {
        dotaoss_lua::native::refeed(
            player,
            slot,
            modules,
            keys,
            options.hero_selection,
            |_, _| {},
        )?
    };
    if let Some(path) = &options.summary {
        result.statistics.write_atomic(
            path,
            keys,
            serde_json::json!({
                "winner":format!("{:?}",result.winner),"ticks":result.ticks,"orders":result.orders,"seats":result.seats,
                "aborted":result.aborted.map(|reason| format!("{reason:?}")),"offline":true
            }),
        )?;
    }
    println!(
        "refeed_result seats={} ticks={} orders={} script_failures={}",
        result.seats, result.ticks, result.orders, result.statistics.script_failures
    );
    Ok(())
}
fn run_live(options: &Options, keys: dotaoss_lua::Keys) -> Result<(), Box<dyn std::error::Error>> {
    let modules = load_modules(&options.scripts, options.runtime.as_deref(), SCRIPT_LIMITS)?;
    let joined = join(options)?;
    let seats = joined
        .iter()
        .map(|(_, seated)| BotSeat {
            slot: seated.slot,
            hero: options.hero,
        })
        .collect();
    let mut config = NativeConfig::new(options.team, seats, keys);
    config.hero_selection = options.hero_selection;
    config.statistics = options.summary.is_some();
    if let Some(think_ms) = options.think_ms
        && !(options.hash_keys.is_some() && options.rng_seed.is_some())
    {
        config = config.with_live_deadline(Duration::from_millis(think_ms));
    }
    let (joined, mut worker) =
        prepare_team_lobby(config, modules, joined, options.map, options.rules)?;
    let mut recording = options
        .recording
        .as_ref()
        .map(|path| dotaoss_lua::native::ReplayOutput::create(path, None, false, false))
        .transpose()?;
    let result = play_team_recorded(
        joined,
        &mut worker,
        recording.as_mut().map(|(_, writer)| writer),
    )?;
    if let Some((output, writer)) = recording {
        output.commit(writer, result.last_tick.is_some())?;
    }
    report_live(options, keys, &worker, result)
}

fn report_live(
    options: &Options,
    keys: dotaoss_lua::Keys,
    worker: &NativeTeam,
    result: TeamOutcome,
) -> Result<(), Box<dyn std::error::Error>> {
    if let (Some(path), Some(stats)) = (&options.summary, worker.statistics()) {
        let selected: Vec<_> = worker.seats().iter().map(|seat| {
            serde_json::json!({"slot": seat.slot.0, "hero": dotaoss_core::hero_def(seat.hero).expect("registered hero").key})
        }).collect();
        stats.write_atomic(path,keys,serde_json::json!({
            "retired":result.retired,
            "orders":result.orders_sent,
            "last_tick":result.last_tick,
            "aborted":result.aborted.map(|reason| format!("{reason:?}")),
            "selected": selected,
            "seats":result.outcomes.iter().map(|outcome| serde_json::json!({"slot":outcome.slot.0,"winner":format!("{:?}",outcome.winner),"ticks":outcome.ticks})).collect::<Vec<_>>()
        }))?;
    }
    println!(
        "match_result seats={} last_tick={:?} aborted={:?} orders={} script_failures={} retired={} script_initializations={} script_hooks={} native_hooks={} suppressed_team_errors={} deadline_ticks={}",
        worker.seats().len(),
        result.last_tick,
        result.aborted,
        result.orders_sent,
        result.script_failures,
        result.retired,
        result.hook_activity.initializations,
        result.hook_activity.scripted,
        result.hook_activity.native,
        result.hook_activity.suppressed_team_errors,
        worker.deadline_ticks(),
    );
    Ok(())
}

fn join(options: &Options) -> Result<Vec<(Net, Seated)>, Box<dyn std::error::Error>> {
    credentials(options.team)?
        .into_iter()
        .map(|credential| {
            let mut link = Net::connect(&options.address)?;
            let seated = join_seat(&mut link, Role::Bot, &credential.name, credential.key)?;
            Ok((link, seated))
        })
        .collect()
}

fn options_from(args: Vec<std::ffi::OsString>) -> Result<Options, Box<dyn std::error::Error>> {
    if args.len() > 32 || !args.len().is_multiple_of(2) {
        return Err("usage: dotaoss_botscript --scripts DIR [--runtime-scripts DIR] [--address HOST:PORT] [--team radiant|dire] [--hero KEY] [--selection pack|fixed] [--think-ms N]".into());
    }
    let mut options = Options::default();
    for [key, value] in args.as_chunks::<2>().0 {
        let text = |err: &'static str| value.to_str().ok_or(err);
        match key.to_str().ok_or("invalid option")? {
            "--scripts" => options.scripts = PathBuf::from(value),
            "--runtime-scripts" => options.runtime = Some(PathBuf::from(value)),
            "--summary-json" => options.summary = Some(PathBuf::from(value)),
            "--record-views" => options.recording = Some(PathBuf::from(value)),
            "--replay-in" => options.replay = Some(PathBuf::from(value)),
            "--address" => options.address = text("invalid address")?.to_owned(),
            "--team" => {
                options.team = match value.to_str() {
                    Some("radiant" | "0") => Team::Radiant,
                    Some("dire" | "1") => Team::Dire,
                    _ => return Err("invalid team".into()),
                }
            }
            "--selection" => {
                options.hero_selection =
                    cli::parse_selection(text("invalid hero selection policy")?)
                        .map_err(|_| "invalid hero selection policy")?;
            }
            "--map" => options.map = Some(cli::parse_map(text("invalid --map")?)?),
            "--rules" => options.rules = Some(cli::parse_rules(text("invalid --rules")?, true)?),
            "--hero" => {
                options.hero =
                    cli::parse_hero(text("unregistered hero")?).map_err(|_| "unregistered hero")?;
            }
            "--think-ms" => options.think_ms = Some(text("invalid budget")?.parse()?),
            "--hash-keys" => {
                options.hash_keys = Some(cli::parse_hash_keys(text("invalid hash keys")?)?);
            }
            "--rng-seed" => options.rng_seed = Some(text("invalid RNG seed")?.parse()?),
            "--replay-scope" => {
                options.replay_team = match value.to_str() {
                    Some("seat") => false,
                    Some("team") => true,
                    _ => return Err("invalid replay scope".into()),
                }
            }
            "--seat" => {
                options.seat = text("invalid seat")?.parse()?;
                if options.seat >= 10 {
                    return Err("invalid seat".into());
                }
            }
            _ => return Err("unknown option".into()),
        }
    }
    if options.replay.is_some() && options.recording.is_some() {
        return Err("--replay-in and --record-views are mutually exclusive".into());
    }
    if options.replay.is_some() && (options.hash_keys.is_none() || options.rng_seed.is_none()) {
        return Err("--replay-in requires --hash-keys and --rng-seed".into());
    }
    if options.replay.is_some() && options.summary.is_none() {
        return Err("--replay-in requires --summary-json".into());
    }
    if options.replay_team
        && (options.replay.is_none() || options.hero_selection != HeroSelection::Fixed)
    {
        return Err("--replay-scope team requires --replay-in and --selection fixed".into());
    }
    if options.scripts.as_os_str().is_empty() {
        return Err("--scripts is required".into());
    }
    Ok(options)
}
fn credentials(team: Team) -> Result<Vec<Credential>, Box<dyn std::error::Error>> {
    let text = match std::env::var("DOTAOSS_SEATS") {
        Ok(text) => text,
        Err(std::env::VarError::NotPresent) => {
            return Ok(vec![Credential {
                name: "lua".to_owned(),
                key: None,
            }]);
        }
        Err(_) => return Err("invalid DOTAOSS_SEATS".into()),
    };
    if text.len() > 4096 {
        return Err("too many seat credentials".into());
    }
    let mut seats = Vec::new();
    for (index, entry) in text.split(',').enumerate() {
        if index >= 10 {
            return Err("too many seat credentials".into());
        }
        let fields: Vec<_> = entry.split(':').collect();
        let (side, name, kind) = match fields.as_slice() {
            [_, name] => (
                if index % 2 == 0 {
                    Team::Radiant
                } else {
                    Team::Dire
                },
                *name,
                "bot",
            ),
            [_, side, name] => (parse_team(side)?, *name, "bot"),
            [_, side, name, kind] => (parse_team(side)?, *name, *kind),
            _ => return Err("invalid seat credential format".into()),
        };
        if side != team || kind == "human" {
            continue;
        }
        if kind != "bot" {
            return Err("invalid seat kind".into());
        }
        let key = SeatKey::from_hex(fields[0]).ok_or("invalid seat credential")?;
        seats.push(Credential {
            name: name.to_owned(),
            key: Some(key),
        });
    }
    if seats.is_empty() {
        return Err("no bot credentials for the selected team".into());
    }
    Ok(seats)
}
fn parse_team(text: &str) -> Result<Team, &'static str> {
    match text {
        "0" => Ok(Team::Radiant),
        "1" => Ok(Team::Dire),
        _ => Err("invalid credential team"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_lua::{Keys, ModuleBank, native::NativeError};

    #[test]
    fn replay_options_preserve_exact_keys_seed_and_output_path() {
        let options = options_from(
            [
                "--scripts",
                "pack",
                "--hash-keys",
                "18446744073709551615,0",
                "--rng-seed",
                "17",
                "--summary-json",
                "out.json",
                "--replay-in",
                "match.drp",
                "--seat",
                "1",
            ]
            .into_iter()
            .map(Into::into)
            .collect(),
        )
        .unwrap();
        assert_eq!(options.hash_keys, Some([u64::MAX, 0]));
        assert_eq!(options.rng_seed, Some(17));
        assert_eq!(options.seat, 1);
        assert_eq!(options.summary, Some(PathBuf::from("out.json")));
        assert!(
            options_from(
                ["--scripts", "pack", "--replay-in", "match.drp"]
                    .into_iter()
                    .map(Into::into)
                    .collect()
            )
            .is_err()
        );
    }
    #[test]
    fn recording_and_refeeding_are_explicitly_mutually_exclusive() {
        let result = options_from(
            [
                "--scripts",
                "pack",
                "--replay-in",
                "in.drp",
                "--record-views",
                "out.drp",
            ]
            .into_iter()
            .map(Into::into)
            .collect(),
        );
        assert_eq!(
            result.err().unwrap().to_string(),
            "--replay-in and --record-views are mutually exclusive"
        );
    }
    #[test]
    fn startup_diagnostics_escape_script_control_characters() {
        let mut modules = ModuleBank::new(SCRIPT_LIMITS);
        modules
            .insert(
                "bots/bot_generic",
                b"local x = 1 [[bad\x1b[31mcolour\x07\r\nnext]]",
            )
            .expect("source");
        let config = NativeConfig::new(
            Team::Radiant,
            vec![BotSeat {
                slot: dotaoss_proto::SlotId(0),
                hero: HeroId::SHADOW_FIEND,
            }],
            Keys {
                hash: [17, 19],
                random: 23,
            },
        );
        let compile_error = NativeTeam::new(config, modules)
            .err()
            .expect("syntax error in bot_generic rejects startup");
        assert!(
            !diagnostic(&compile_error).chars().any(char::is_control),
            "compile startup diagnostics must not emit raw control characters"
        );
        let error = NativeError::Setup("bad\x1b[31mcolour\x07\r\nnext".to_owned());
        let raw = error.to_string();
        assert!(raw.contains('\x1b'), "the script supplied an escape byte");
        assert!(raw.contains('\x07'), "the script supplied a bell byte");
        let rendered = diagnostic(&error);
        assert!(
            !rendered.chars().any(char::is_control),
            "startup diagnostics must not emit raw control characters"
        );
        for escaped in ["\\u{1b}", "\\u{7}", "\\r", "\\n"] {
            assert!(
                rendered.contains(escaped),
                "the diagnostic preserves the escaped control spelling"
            );
        }
    }

    #[test]
    fn startup_diagnostics_preserve_ordinary_text_and_unicode() {
        let error = NativeError::Setup("plain café λ".to_owned());
        assert_eq!(diagnostic(&error), "plain café λ");
    }
}
