//! Standalone CLI runner for the built-in deterministic [`dotaoss_bot::StockBot`].
#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use dotaoss_bot::StockBot;
use dotaoss_bot_sdk::draft::BotSeat;
use dotaoss_bot_sdk::play::lobby::{DraftConfig, LiveDraft};
use dotaoss_bot_sdk::play::seats::{BotCredential, SEATS_ENV_VAR, select_bot_credentials};
use dotaoss_bot_sdk::play::{
    AtomicOutput, Played, ReplayOutput, escape_diagnostic, init_tracing, write_stdout_line,
};
use dotaoss_client::{LobbyLink, LobbyTiming, Net, Seated, join_seat, monotonic_clock};
use dotaoss_core::rules;
use dotaoss_proto::{HeroId, MapId, MatchInfo, Role, RulePreset, SeatKey, SlotId, Team};
use serde::Serialize;

const MAX_CLI_ARGS: usize = 32;
const MAX_ADDRESS_BYTES: usize = 256;
const MAX_TEAM_SEATS: usize = dotaoss_proto::limits::MAX_SEATS / 2;
const MAX_TOTAL_SEATS: usize = dotaoss_proto::limits::MAX_SEATS;
const KEY_ENV_VAR: &str = "DOTAOSS_KEY";

#[derive(Debug, PartialEq, Eq)]
struct Options {
    address: String,
    team: Option<Team>,
    seats: Option<Vec<SlotId>>,
    hero: HeroId,
    name: String,
    map: Option<MapId>,
    rules: Option<RulePreset>,
    rng_seed: u64,
    replay: Option<PathBuf>,
    summary: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            address: "127.0.0.1:4455".to_owned(),
            team: None,
            seats: None,
            hero: HeroId::SHADOW_FIEND,
            name: "dotaoss_bot".to_owned(),
            map: None,
            rules: None,
            rng_seed: 0,
            replay: None,
            summary: None,
        }
    }
}

#[derive(Serialize)]
struct SeatSummary {
    slot: u8,
    team: String,
    winner: String,
    ticks: u32,
    rejections: u32,
    unsent_while_dead: u32,
}

#[derive(Serialize)]
struct MatchSummary {
    rng_seed: u64,
    orders: u64,
    last_tick: Option<u32>,
    aborted: Option<String>,
    seats: Vec<SeatSummary>,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let line = escape_diagnostic(error.as_ref());
            drop(writeln!(io::stderr().lock(), "{line}"));
            ExitCode::FAILURE
        }
    }
}

fn usage() -> &'static str {
    "Usage: dotaoss_bot [--address HOST:PORT] [--team radiant|dire] [--seat N | --seats A,B,...] \
[--hero KEY] [--name NAME] [--map dota|demo] \
[--rules default|solo_mid|hero_demo|captains_mode] [--rng-seed N] \
[--replay PATH] [--summary PATH]\n\
Environment (keys come from the environment only, never argv):\n  \
DOTAOSS_SEATS  reserved seats in server format (key_hex:team:name[:kind[:v=HEX]] or key_hex:name, comma separated)\n  \
DOTAOSS_KEY    optional 64-hex key for a single reserved seat (mutually exclusive with DOTAOSS_SEATS)"
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).take(MAX_CLI_ARGS + 1).collect();
    if matches!(args.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        write_stdout_line(usage())?;
        return Ok(());
    }
    init_tracing();
    let options = parse_options(args)?;
    let env_seats = read_optional_env(SEATS_ENV_VAR)?;
    let env_key = read_optional_env(KEY_ENV_VAR)?;
    let resolved = resolve_credentials(&options, env_seats.as_deref(), env_key.as_deref())?;

    // Open requested output files before connecting so bad paths never abandon a joined seat
    // or discard a completed match.
    let mut replay = options
        .replay
        .as_deref()
        .map(|path| {
            ReplayOutput::create(path, None, false, false)
                .map_err(|err| format!("failed to open --replay output: {err}"))
        })
        .transpose()?;
    let summary_output = options
        .summary
        .as_deref()
        .map(|path| {
            AtomicOutput::create(path)
                .map_err(|err| format!("failed to open --summary output: {err}"))
        })
        .transpose()?;

    let played = run_live(
        &options,
        &resolved,
        replay.as_mut().map(|(_, writer)| writer),
    )?;
    if let Some((output, writer)) = replay {
        output.commit(writer, played.last_tick.is_some())?;
    }
    report(&options, summary_output, &played)?;
    Ok(())
}

fn read_optional_env(var: &str) -> Result<Option<String>, Box<dyn std::error::Error>> {
    match std::env::var(var) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(_) => Err(format!("invalid {var} encoding").into()),
    }
}

fn parse_options(args: Vec<std::ffi::OsString>) -> Result<Options, Box<dyn std::error::Error>> {
    if args.len() > MAX_CLI_ARGS || !args.len().is_multiple_of(2) {
        return Err(usage().into());
    }
    let mut options = Options::default();
    let mut saw_seat = false;
    let mut saw_seats = false;
    for [key_os, raw_value] in args.as_chunks::<2>().0 {
        let key = key_os.to_str().ok_or("invalid option name")?;
        let text = |err: &'static str| raw_value.to_str().ok_or(err);
        match key {
            "--address" => {
                let addr = text("invalid --address")?;
                if addr.is_empty()
                    || addr.len() > MAX_ADDRESS_BYTES
                    || addr.chars().any(char::is_control)
                {
                    return Err(format!(
                        "--address must be 1..={MAX_ADDRESS_BYTES} printable bytes without control characters"
                    )
                    .into());
                }
                options.address = addr.to_owned();
            }
            "--team" => {
                options.team = Some(parse_team_flag(text("invalid --team")?)?);
            }
            "--seat" => {
                if saw_seat || saw_seats {
                    return Err("--seat and --seats cannot be combined or repeated".into());
                }
                saw_seat = true;
                options.seats = Some(vec![parse_slot(text("invalid --seat")?)?]);
            }
            "--seats" => {
                if saw_seat || saw_seats {
                    return Err("--seat and --seats cannot be combined or repeated".into());
                }
                saw_seats = true;
                options.seats = Some(parse_slot_list(text("invalid --seats")?)?);
            }
            "--hero" => {
                let hero_key = text("invalid --hero")?;
                options.hero = dotaoss_core::hero_by_key(hero_key)
                    .ok_or_else(|| format!("unknown hero {:?}", hero_key))?;
            }
            "--name" => {
                let name = text("invalid --name")?;
                if let Some(fault) = dotaoss_core::name_fault(name) {
                    return Err(format!(
                        "--name takes 1..={} bytes of printable text ({fault:?})",
                        rules::MAX_ANNOUNCED_NAME_BYTES
                    )
                    .into());
                }
                options.name = name.to_owned();
            }
            "--map" => {
                let name = text("invalid --map")?;
                options.map = Some(
                    dotaoss_core::parse_map_name(name)
                        .map_err(|err| format!("invalid --map: {err}"))?,
                );
            }
            "--rules" => {
                let name = text("invalid --rules")?;
                options.rules =
                    Some(RulePreset::parse(name).map_err(|err| format!("invalid --rules: {err}"))?);
            }
            "--rng-seed" => {
                options.rng_seed = text("invalid --rng-seed")?
                    .parse()
                    .map_err(|_| "invalid --rng-seed")?;
            }
            "--replay" => {
                if raw_value.is_empty() {
                    return Err("invalid --replay path".into());
                }
                options.replay = Some(PathBuf::from(raw_value));
            }
            "--summary" => {
                if raw_value.is_empty() {
                    return Err("invalid --summary path".into());
                }
                options.summary = Some(PathBuf::from(raw_value));
            }
            _ => return Err(format!("unknown option {key:?}").into()),
        }
    }
    if options.replay.is_some() && options.replay == options.summary {
        return Err("--replay and --summary must be distinct paths".into());
    }
    Ok(options)
}

fn parse_team_flag(value: &str) -> Result<Team, &'static str> {
    match value {
        "radiant" | "0" => Ok(Team::Radiant),
        "dire" | "1" => Ok(Team::Dire),
        _ => Err("invalid --team (expected radiant|dire|0|1)"),
    }
}

fn parse_slot(value: &str) -> Result<SlotId, &'static str> {
    let slot: u8 = value.parse().map_err(|_| "seat index must be 0..=9")?;
    if usize::from(slot) >= MAX_TOTAL_SEATS {
        return Err("seat index must be 0..=9");
    }
    Ok(SlotId(slot))
}

fn parse_slot_list(value: &str) -> Result<Vec<SlotId>, &'static str> {
    if value.is_empty() {
        return Err("--seats requires at least one slot index");
    }
    let mut slots = Vec::new();
    for entry in value.split(',') {
        if slots.len() >= MAX_TEAM_SEATS {
            return Err("--seats supports at most 5 seats per team");
        }
        let slot = parse_slot(entry)?;
        if slots.contains(&slot) {
            return Err("--seats contains duplicate slot indices");
        }
        slots.push(slot);
    }
    slots.sort_unstable_by_key(|slot| slot.0);
    Ok(slots)
}

#[derive(Debug)]
struct ResolvedCredentials {
    draft_team: Team,
    enforce_team: Option<Team>,
    credentials: Vec<BotCredential>,
}

/// Resolves credentials and decides the target team once.
fn resolve_credentials(
    options: &Options,
    env_seats: Option<&str>,
    env_key: Option<&str>,
) -> Result<ResolvedCredentials, Box<dyn std::error::Error>> {
    if let Some(text) = env_seats {
        if env_key.is_some() {
            return Err(format!("{KEY_ENV_VAR} cannot be combined with {SEATS_ENV_VAR}").into());
        }
        let (team, credentials) =
            select_bot_credentials(text, options.team, options.seats.as_deref())?;
        return Ok(ResolvedCredentials {
            draft_team: team,
            enforce_team: Some(team),
            credentials,
        });
    }
    if options.seats.as_ref().is_some_and(|s| s.len() > 1) {
        return Err(
            format!("multi-seat --seats requires {SEATS_ENV_VAR} seat reservations").into(),
        );
    }
    let key = match env_key {
        Some(hex) => Some(
            SeatKey::from_hex(hex.trim())
                .ok_or_else(|| format!("invalid {KEY_ENV_VAR} (expected 64 hex digits)"))?,
        ),
        None => None,
    };
    let slot = options.seats.as_deref().and_then(|s| s.first().copied());
    let inferred = options.team.unwrap_or_else(|| {
        if slot.is_none_or(|s| s.0.is_multiple_of(2)) {
            Team::Radiant
        } else {
            Team::Dire
        }
    });
    Ok(ResolvedCredentials {
        draft_team: inferred,
        enforce_team: options.team,
        credentials: vec![BotCredential {
            slot,
            team: inferred,
            name: options.name.clone(),
            key,
        }],
    })
}

fn run_live(
    options: &Options,
    resolved: &ResolvedCredentials,
    recording: Option<&mut dotaoss_bot_sdk::play::ReplayWriter>,
) -> Result<Played, Box<dyn std::error::Error>> {
    let mut connections = Vec::with_capacity(resolved.credentials.len());
    for credential in &resolved.credentials {
        let mut link = Net::connect(&options.address)?;
        let seated = join_seat(&mut link, Role::Bot, &credential.name, credential.key)?;
        if let Some(expected) = credential.slot
            && seated.slot != expected
        {
            return Err(format!(
                "expected seat slot {}, server assigned slot {}",
                expected.0, seated.slot.0
            )
            .into());
        }
        connections.push((link, seated));
    }
    connections.sort_unstable_by_key(|(_, seated)| seated.slot.0);
    if connections
        .windows(2)
        .any(|pair| pair[0].1.slot == pair[1].1.slot)
    {
        return Err("server assigned duplicate seat slots".into());
    }
    let slots: Vec<SlotId> = connections.iter().map(|(_, seated)| seated.slot).collect();
    let draft_seats: Vec<BotSeat> = slots
        .iter()
        .map(|&slot| BotSeat {
            slot,
            hero: options.hero,
        })
        .collect();
    let timing = LobbyTiming::for_seat(&connections[0].1);
    tracing::info!(
        address = %options.address,
        seats = slots.len(),
        team = ?resolved.draft_team,
        rng_seed = options.rng_seed,
        "joined lobby; waiting for draft and match start"
    );
    let mut draft = LiveDraft::new(None);
    let info = draft.run(
        &mut connections,
        &DraftConfig {
            team: resolved.draft_team,
            seats: &draft_seats,
        },
        options.map,
        options.rules,
        timing,
        monotonic_clock(),
    )?;
    confirm_picks(&mut connections, &info, resolved.enforce_team)?;
    let links = LobbyLink::resume(connections, info);
    let mut bot = StockBot::new(slots)?;
    let played = dotaoss_bot_sdk::play_recorded(links, &mut bot, options.rng_seed, recording)?;
    Ok(played)
}

fn confirm_picks(
    connections: &mut [(Net, Seated)],
    info: &MatchInfo,
    expected_team: Option<Team>,
) -> io::Result<()> {
    let mut team: Option<Team> = expected_team;
    for (_, seated) in connections.iter_mut() {
        let pick = info
            .picks
            .iter()
            .find(|pick| pick.slot == seated.slot)
            .ok_or_else(|| io::Error::other("match start omitted a controlled seat"))?;
        if let Some(required) = team
            && pick.team != required
        {
            return Err(io::Error::other(
                "controlled seats do not match the selected team",
            ));
        }
        team = Some(pick.team);
        seated.hero = Some(pick.hero);
    }
    Ok(())
}

fn report(
    options: &Options,
    summary_output: Option<AtomicOutput>,
    played: &Played,
) -> Result<(), Box<dyn std::error::Error>> {
    let winner = played.outcomes.first().map(|outcome| outcome.winner);
    if let Some(mut output) = summary_output {
        let json = render_summary_json(options.rng_seed, played)?;
        output.write_all(json.as_bytes())?;
        output.commit()?;
    }
    tracing::info!(
        seats = played.outcomes.len(),
        last_tick = ?played.last_tick,
        orders = played.orders_sent,
        aborted = ?played.aborted,
        winner = ?winner,
        "match complete"
    );
    write_stdout_line(&format!(
        "match_result seats={} last_tick={:?} orders={} aborted={:?} winner={:?}",
        played.outcomes.len(),
        played.last_tick,
        played.orders_sent,
        played.aborted,
        winner,
    ))?;
    Ok(())
}

fn render_summary_json(rng_seed: u64, played: &Played) -> Result<String, serde_json::Error> {
    let summary = MatchSummary {
        rng_seed,
        orders: played.orders_sent,
        last_tick: played.last_tick,
        aborted: played.aborted.map(|reason| format!("{reason:?}")),
        seats: played
            .outcomes
            .iter()
            .map(|outcome| SeatSummary {
                slot: outcome.slot.0,
                team: format!("{:?}", outcome.team),
                winner: format!("{:?}", outcome.winner),
                ticks: outcome.ticks,
                rejections: outcome.rejections,
                unsent_while_dead: outcome.unsent_while_dead,
            })
            .collect(),
    };
    let mut rendered = serde_json::to_string(&summary)?;
    rendered.push('\n');
    Ok(rendered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_bot_sdk::Outcome;

    fn args(items: &[&str]) -> Vec<std::ffi::OsString> {
        items.iter().map(Into::into).collect()
    }

    #[test]
    fn parses_all_cli_options() {
        let parsed = parse_options(args(&[
            "--address",
            "127.0.0.1:5555",
            "--team",
            "dire",
            "--seat",
            "1",
            "--hero",
            "npc_dota_hero_sven",
            "--name",
            "bot-1",
            "--map",
            "dota",
            "--rules",
            "solo_mid",
            "--rng-seed",
            "42",
            "--replay",
            "out.drp",
            "--summary",
            "summary.json",
        ]))
        .expect("valid options");
        assert_eq!(parsed.address, "127.0.0.1:5555");
        assert_eq!(parsed.team, Some(Team::Dire));
        assert_eq!(parsed.seats, Some(vec![SlotId(1)]));
        assert_eq!(parsed.hero, HeroId::SVEN);
        assert_eq!(parsed.name, "bot-1");
        assert_eq!(parsed.map, Some(dotaoss_core::DOTA_ID));
        assert_eq!(parsed.rules, Some(RulePreset::SoloMid));
        assert_eq!(parsed.rng_seed, 42);
        assert_eq!(parsed.replay, Some(PathBuf::from("out.drp")));
        assert_eq!(parsed.summary, Some(PathBuf::from("summary.json")));
    }

    #[test]
    fn rejects_cli_key_flag_and_conflicting_arguments() {
        let key_hex = "a".repeat(64);
        assert!(parse_options(args(&["--key", &key_hex])).is_err());
        assert!(parse_options(args(&["--seat", "0", "--seats", "0,2"])).is_err());
        assert!(parse_options(args(&["--seats", "0,0"])).is_err());
        assert!(parse_options(args(&["--seats", "0,2,4,6,8,1"])).is_err());
        assert!(parse_options(args(&["--seat", "10"])).is_err());
        assert!(parse_options(args(&["--team", "neutral"])).is_err());
        assert!(parse_options(args(&["--hero", "npc_dota_hero_missing"])).is_err());
        let long_name = "a".repeat(rules::MAX_ANNOUNCED_NAME_BYTES + 1);
        assert!(parse_options(args(&["--name", &long_name])).is_err());
    }

    #[test]
    fn rejects_keyless_multi_seat_and_invalid_env_key_without_leaking_secret() {
        let multi = parse_options(args(&["--seats", "0,2"])).expect("parses seats");
        let err = resolve_credentials(&multi, None, None)
            .expect_err("keyless multi-seat must be rejected")
            .to_string();
        assert!(err.contains("DOTAOSS_SEATS"));

        let single = Options::default();
        let bad_key = "secret_bad_key_material_0123456789";
        let err = resolve_credentials(&single, None, Some(bad_key))
            .expect_err("invalid DOTAOSS_KEY must fail")
            .to_string();
        assert!(
            !err.contains(bad_key),
            "DOTAOSS_KEY error must never echo raw key material"
        );

        let good_key = "b".repeat(64);
        let env = format!("{good_key}:0:rad0:bot");
        assert!(resolve_credentials(&single, Some(&env), Some(&good_key)).is_err());
    }

    #[test]
    fn renders_and_parses_valid_summary_json() {
        let played = Played {
            outcomes: vec![Outcome {
                slot: SlotId(0),
                team: Team::Radiant,
                winner: Team::Radiant,
                ticks: 900,
                rejections: 0,
                unsent_while_dead: 1,
            }],
            orders_sent: 123,
            aborted: None,
            last_tick: Some(900),
        };
        let rendered = render_summary_json(7, &played).expect("serialize summary");
        let parsed: serde_json::Value =
            serde_json::from_str(&rendered).expect("summary must be valid JSON");
        assert_eq!(parsed["rng_seed"], 7);
        assert_eq!(parsed["orders"], 123);
        assert_eq!(parsed["last_tick"], 900);
        assert!(parsed["aborted"].is_null());
        assert_eq!(parsed["seats"][0]["slot"], 0);
        assert_eq!(parsed["seats"][0]["team"], "Radiant");
        assert_eq!(parsed["seats"][0]["winner"], "Radiant");
        assert_eq!(parsed["seats"][0]["ticks"], 900);
        assert_eq!(parsed["seats"][0]["rejections"], 0);
        assert_eq!(parsed["seats"][0]["unsent_while_dead"], 1);
    }
}
