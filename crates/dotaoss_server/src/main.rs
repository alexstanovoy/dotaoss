//! Command line entry point of the server.

#![forbid(unsafe_code)]

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, TcpListener};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, ValueEnum};

use dotaoss_core::rules;
use dotaoss_proto::{AbortReason, HeroId, Role, SeatKey, Team, encode_match_report};
use dotaoss_server::OrderDelay;
use dotaoss_server::chat::{ChatOpts, SeatChat};
use dotaoss_server::game_loop::{
    DEFAULT_IDLE_TIMEOUT, DEFAULT_SPECTATORS_PER_SEAT, MatchEnd, ServerOpts, check_opts, run_with,
    run_with_profiles,
};
use dotaoss_server::lobby::ReservedSeat;
use dotaoss_server::net::{DEFAULT_MESSAGES_PER_SEC, Listeners};
use dotaoss_server::outside::{
    DEFAULT_END_LINGER, DEFAULT_WARNING, MAX_END_LINGER, Outside, StopRequest, TimeLimit,
};
use dotaoss_server::spectators::Spectators;

/// The exit code of a server that failed for whatever has no code of its own.
const EXIT_FAILURE: u8 = 1;
/// The exit code of a match nobody played: no result, nothing to rate.
const EXIT_ABANDONED: u8 = 3;
/// The exit code of a match the service ended before it was played out, to a launcher that cannot
/// read the `aborted` field of the result line (no result is printed then): a failure to it, which
/// rates nothing either.
const EXIT_ABORTED: u8 = 4;
/// The exit code of a match ended by an internal simulation panic: never reported as abandoned
/// (`EXIT_ABANDONED`) and never emitted as a `RESULT` line so the launcher records it as a crash.
const EXIT_INTERNAL: u8 = 5;
/// The exit code of a server whose supervised accept loop panicked or exited fatally before its
/// match was decided: there is no `RESULT` line, and the launcher restarts the server instead of
/// leaving it deaf.
const EXIT_LISTENER: u8 = 6;

/// Connections held at once unless the command line says otherwise.
const DEFAULT_MAX_CONNECTIONS: usize = 64;

#[cfg(test)]
mod map_cli_tests;

/// How the server advances ticks.
#[derive(Clone, Copy, Debug, ValueEnum)]
enum Mode {
    /// A fixed rate on the wall clock.
    Realtime,
    /// Wait for every participant each tick.
    Lockstep,
}

/// The environment variables that carry keys: an argument would show in every
/// process listing, so keys are taken from nowhere else.
const SEATS_VAR: &str = "DOTAOSS_SEATS";
const REFEREE_VAR: &str = "DOTAOSS_REFEREE_KEY";

/// DotaOSS match server: one lobby, one match, then exit.
#[derive(Parser, Debug)]
#[command(
    after_help = "Keys come from the environment only (an argument shows in process lists):
  DOTAOSS_SEATS        reserve the seats, in slot order: key_hex:team:name[:kind[:v=HEX]] or key_hex:name,
                    comma separated (team 0 Radiant, 1 Dire; key_hex is 64 hex digits; kind bot
                    or human admits only that kind of player to the seat). A Hello must then
                    carry a key, and a key may take its seat again after a disconnect.
  DOTAOSS_REFEREE_KEY  admit a referee with this key: told the lobby, the start, departures and
                    the end, never a tick."
)]
struct Args {
    /// Port to listen on.
    #[arg(long, default_value_t = 4455)]
    port: u16,
    /// Address every listener binds to. Loopback keeps the server to this machine; any other
    /// address needs a certificate on the WebSocket port (--tls-cert, --tls-key), and then the
    /// plain TCP port stays on loopback, or --insecure-plaintext.
    #[arg(long, default_value_t = IpAddr::V4(Ipv4Addr::LOCALHOST))]
    bind: IpAddr,
    /// Let plain text (TCP, ws://) listen on a --bind other machines reach. Keys and orders then
    /// cross the network in clear: only for a network you trust.
    #[arg(long)]
    insecure_plaintext: bool,
    /// Also listen for WebSocket connections on this port: one binary message per frame, and
    /// everything else as on the TCP port. Plain ws:// without --tls-cert and --tls-key, for
    /// local use; wss:// (TLS 1.3) with them.
    #[cfg(feature = "websocket")]
    #[arg(long)]
    ws_port: Option<u16>,
    /// PEM certificate chain of the WebSocket listener, leaf first.
    #[cfg(feature = "websocket")]
    #[arg(long, requires_all = ["ws_port", "tls_key"])]
    tls_cert: Option<PathBuf>,
    /// PEM private key of the WebSocket listener's certificate.
    #[cfg(feature = "websocket")]
    #[arg(long, requires_all = ["ws_port", "tls_cert"])]
    tls_key: Option<PathBuf>,
    /// How ticks advance.
    #[arg(long, value_enum, default_value_t = Mode::Realtime)]
    mode: Mode,
    /// Ticks per wall-clock second: the pace of the match. Game time keeps
    /// 30 ticks a second, so a higher rate plays the same game faster.
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u16).range(1..))]
    tick_rate: u16,
    /// Seats in the match. Implied by the seat reservations when there are any.
    #[arg(long, value_parser = clap::value_parser!(u8).range(1..))]
    players: Option<u8>,
    /// Write a replay to this file.
    #[arg(long)]
    replay: Option<PathBuf>,
    /// The most MiB the replay file may reach (1 to 256 MiB, defaulting to 256 MiB, the largest
    /// replay file a reader accepts). The replay is closed whole before it grows past this, the
    /// match goes on, a notice goes to stderr, and launchers of result version >= 2 see
    /// `replay=truncated` (players are not notified). Whoever limits file sizes (docker
    /// `--ulimit fsize`) sets this below the limit; the server also keeps under its own limit.
    #[arg(long, default_value_t = dotaoss_replay::limits::DEFAULT_REPLAY_MAX_MIB, requires = "replay", value_parser = parse_replay_max_mib)]
    replay_max_mib: u32,
    /// The newest version of the `RESULT` line the launcher reads (a launcher says so with this
    /// flag or the variable). Version 1 is the line of the first servers; fields added later
    /// (`replay=truncated`, version 2) are printed only for a launcher that knows them, so an
    /// older launcher reads every line, whatever the order the two are updated in.
    #[arg(long, env = "RADOVID_RESULT_VERSION", default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..))]
    result_version: u16,
    /// End the match at this many seconds of wall-clock time after the server's start (just before
    /// `READY`: a launcher that counts from `READY` sees the game's limit fall due first), in
    /// lockstep and realtime alike, not of game time, whatever is happening: every
    /// connection is told why and a warning goes out ahead
    /// (`--time-limit-warning-secs`), the replay is closed and the result line says
    /// `aborted=time_limit`. A launcher that runs matches for a limit says it in the variable.
    /// Absent: no limit.
    #[arg(long, env = "RADOVID_MAX_DURATION_SECS", value_parser = clap::value_parser!(u64).range(1..))]
    time_limit_secs: Option<u64>,
    /// How many seconds before the time limit every connection is warned (at most half of it).
    #[arg(long, default_value_t = DEFAULT_WARNING.as_secs(), requires = "time_limit_secs")]
    time_limit_warning_secs: u64,
    /// How many seconds at most the players are kept once a fallen Ancient decided the match,
    /// counted from the decision, which the result line is printed at: each leaves when its client
    /// is done showing the end, and the server exits when the last has left, at this bound, or
    /// when asked to stop, whichever comes first. The default
    /// covers the client's ending (up to 10 s) with a margin; 0 closes every connection at the
    /// end, as any other end does.
    #[arg(long, default_value_t = DEFAULT_END_LINGER.as_secs(), value_parser = clap::value_parser!(u64).range(0..=MAX_END_LINGER.as_secs()))]
    end_linger_secs: u64,
    /// Write the match's metadata file to this file: what each seat held and had earned every
    /// game minute, the kills, purchases, levels, buildings and final items, in a format that
    /// outlives the build (the `dotaoss_replay` crate). Refused before `READY` if it cannot be
    /// created.
    #[arg(long)]
    meta: Option<PathBuf>,
    /// Public matchmaker identity retained as text in replay metadata; never credentials.
    #[arg(long, env = "DOTAOSS_MATCHMAKER", value_parser = public_matchmaker)]
    matchmaker: Option<String>,
    /// Public account ids in slot order, comma separated; '-' means no profile.
    #[arg(long, env = "DOTAOSS_PROFILE_ACCOUNTS", value_parser = profile_accounts)]
    profile_accounts: Option<String>,
    /// Which map to play: `dota` (the full Dota 2 map) or `demo` (the hero demo map).
    #[arg(long, default_value = "dota", value_parser = dotaoss_core::parse_map_name)]
    map: dotaoss_proto::MapId,
    /// Named rule preset layered on top of the map: `default` (plain map rules),
    /// `solo_mid` (1v1 mid-only waves, two deaths or first tower, 30s pregame),
    /// `hero_demo` (every objective the map holds, no pregame, 4s fixed respawn where fallen, free universal shop, cheats required), or
    /// `captains_mode` (5v5 Dota 7.42a Captains Mode ban/pick draft).
    /// Pass `--ability-draft` separately to enable Ability Draft mode.
    #[arg(long, default_value = "default", value_parser = dotaoss_proto::RulePreset::parse)]
    rules: dotaoss_proto::RulePreset,
    /// Seed of the match randomness. Drawn from the operating system when absent, and then
    /// known to no one.
    #[arg(long)]
    seed: Option<u64>,
    /// Public label of the match. Drawn from the key when absent (the same for the same seed); no
    /// randomness comes from it.
    #[arg(long)]
    match_id: Option<u64>,
    /// Seat reservations, from `DOTAOSS_SEATS` only.
    #[arg(skip)]
    seats: Vec<String>,
    /// The referee's key, from `DOTAOSS_REFEREE_KEY` only.
    #[arg(skip)]
    referee_key: Option<String>,
    /// With reserved seats, end the lobby phase this many seconds after listening at the latest;
    /// a seat without a pick then gets the map's default hero or a random one.
    #[arg(long)]
    start_after_secs: Option<u64>,
    /// When the lobby phase runs out of time (--start-after-secs, or 60 s without it) with no
    /// seat held, or with a reserved seat not held, exit with code 3 instead of playing the match:
    /// nobody came, or a player did not and no hero is drawn to stand in for them. The slots of
    /// the absent seats are said on stdout as `ABANDONED absent=<slot>[,<slot>]...`.
    #[arg(long)]
    abandon_unjoined: bool,
    /// Exit with code 3 once every seat has been empty this many seconds during the match;
    /// without it an empty match whose seats may be taken back plays on to its end.
    #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
    empty_after_secs: Option<u64>,
    /// Who may watch without a seat's key: off, or open (everything live, for local tools only).
    /// A seat's key always watches its seat live, and only it is told that seat's orders live.
    #[arg(long, default_value_t = Spectators::Off)]
    spectators: Spectators,
    /// The heroes a seat may pick, by id, comma separated; a seat without a pick is given one of
    /// them. Every hero when absent.
    #[arg(long, value_delimiter = ',')]
    heroes: Option<Vec<u16>>,
    /// Seconds the seats have to pick once all are held (Dota's default). After that a seat
    /// without a hero loses 2 starting gold per second until it picks, and is given a random
    /// allowed hero after 30 more seconds.
    #[arg(long, default_value_t = dotaoss_core::rules::PICK_SECS)]
    pick_secs: u64,
    /// Seconds of tactical phase after the picks (Dota's default): the seats plan their start
    /// before the match begins. A match of bots alone has none.
    #[arg(long, default_value_t = dotaoss_core::rules::TACTICAL_SECS)]
    tactical_secs: u64,
    /// Whether two seats may pick the same hero (Dota's 1v1 Solo Mid and Mid Only allow it;
    /// defaults to `true`, or `false` for Captains Mode and Ability Draft). With `false`, a hero
    /// some seat holds is refused to the others.
    #[arg(long, action = clap::ArgAction::Set)]
    same_heroes_allowed: Option<bool>,
    /// Most connections held at once, a peer let go counted until its connection is closed. A
    /// quarter of them at most have not said Hello; a newcomer past that takes a stranger's place.
    #[arg(long, default_value_t = DEFAULT_MAX_CONNECTIONS)]
    max_connections: usize,
    /// Print the wire fingerprint of this build (its registries and its rules) and exit. Every
    /// client sends its own in its Hello, and one that differs is refused.
    #[arg(long)]
    wire_fingerprint: bool,
    /// Print the deterministic game rules identity and exit.
    #[arg(long)]
    rules_identity: bool,
    /// Lockstep: tick-lengths to wait for a straggler before moving on.
    #[arg(long, default_value_t = 150)]
    ack_timeout_ticks: u32,
    /// Seconds a connection may send nothing (the server pings every second and a client
    /// answers), or take nothing of what is sent, before it is dropped as dead and its seat
    /// waits for a reconnect. 0 waits for ever.
    #[arg(long, default_value_t = DEFAULT_IDLE_TIMEOUT.as_secs())]
    idle_timeout_secs: u64,
    /// Messages one connection may send a second, besides four for every tick it is sent and
    /// a burst of two seconds' worth; a peer that sends more is cut off.
    #[arg(long, default_value_t = DEFAULT_MESSAGES_PER_SEC)]
    messages_per_sec: NonZeroU32,
    /// Spectators that may watch through one reserved seat's key at once.
    #[arg(long, default_value_t = DEFAULT_SPECTATORS_PER_SEAT)]
    max_spectators_per_seat: usize,
    /// Honour cheat orders (Dota's -gold, -lvlup, -wtf, -refresh, -respawn, -item, -createhero,
    /// -spawncreeps, -startgame, -allvision and the rest, and Demo Hero's panel): for a match
    /// its host starts for itself, or for one reserved seat (a service's Demo Hero). Refused with
    /// several reserved seats, which a matchmaking service sets for people playing each other.
    #[arg(long)]
    cheats: bool,
    /// Honour cheat orders in a matchmaking service's lobby whose owner turned them on, every
    /// seat told before readying: as --cheats, and allowed with several reserved seats. The
    /// service adds it only for such a lobby, never for a queued match.
    #[arg(long)]
    lobby_cheats: bool,
    /// Structures take damage but never fall: no tower-loss ending, for practice.
    #[arg(long)]
    immortal_structures: bool,
    /// Heroes take damage but never die: no hero-death ending, for last-hit practice.
    #[arg(long)]
    immortal_heroes: bool,
    /// Enable Dota 7.42 neutral item crafting and Madstone (on by default for standard Dota).
    #[arg(long)]
    neutral_items: bool,
    /// Disable Dota 7.42 neutral item crafting and Madstone even on standard Dota.
    #[arg(long, conflicts_with = "neutral_items")]
    no_neutral_items: bool,
    /// Enable Dota 7.42 Ability Draft mode (off by default). Cannot be combined with
    /// `--rules captains_mode`, `--seated-start`, `--heroes`, or `--same-heroes-allowed true`.
    #[arg(long)]
    ability_draft: bool,
    /// Which of the map's objectives stand: all, none, or names separated by commas (roshan,
    /// tormentor, watchers, outposts, shrines, lotus_pools, twin_gates). The map's default when
    /// absent; one the map does not play is refused.
    #[arg(long, value_parser = dotaoss_proto::ObjectiveSet::parse)]
    objectives: Option<dotaoss_proto::ObjectiveSet>,
    /// Which kinds of rune spawn: all, none, or names separated by commas (water, bounty, haste,
    /// amplify_damage, arcane, regeneration, illusion, invisibility, shield). The map's default
    /// when absent; one the map does not spawn is refused.
    #[arg(long, value_parser = dotaoss_proto::RuneSet::parse)]
    runes: Option<dotaoss_proto::RuneSet>,
    /// Seat a dummy in the last seat: its hero stays put and never acts, so one player can practise alone.
    #[arg(long)]
    dummy_seat: bool,
    /// Start the match with the seats held: once every seat held is ready, the seats nobody
    /// holds are dropped, with no hero, bot or dummy in their place (--players is then the most
    /// seats, 1 to 10). Not with reserved seats or a dummy seat.
    #[arg(long)]
    seated_start: bool,
    /// What the seats may say: off, pings (team pings and calls), team (team chat),
    /// or all (team and all-chat). Defaults to pings with a reserved bot, all otherwise.
    #[arg(long)]
    chat: Option<SeatChat>,
    /// Whether spectators may talk among themselves; a seat never hears them.
    #[arg(long, default_value_t = ChatOpts::DEFAULT.spectators, action = clap::ArgAction::Set)]
    spectator_chat: bool,
    /// Whether the replay keeps the sides' team lines. Whoever holds the replay of the whole
    /// map reads both sides' then; a replay seen through one side's eyes shows only its own.
    #[arg(long, default_value_t = ChatOpts::DEFAULT.replay_team, action = clap::ArgAction::Set)]
    replay_team_chat: bool,
    /// Ticks every order waits past the earliest tick it could take effect on: one value for every seat, or one per seat in slot order.
    #[arg(long, value_delimiter = ',', default_value = "0")]
    order_delay_ticks: Vec<u32>,
    /// Most extra ticks one order waits on top of its delay, drawn per order from a hidden stream of the seed: one value for every seat, or one per seat.
    #[arg(long, value_delimiter = ',', default_value = "0")]
    order_jitter_ticks: Vec<u32>,
}

fn init_tracing() {
    use tracing_subscriber::EnvFilter;

    let mut invalid_env = None;
    let filter = match std::env::var_os(EnvFilter::DEFAULT_ENV) {
        Some(_) => match EnvFilter::try_from_default_env() {
            Ok(filter) => filter,
            Err(err) => {
                invalid_env = Some(err.to_string());
                EnvFilter::new("info")
            }
        },
        None => EnvFilter::new("info"),
    };
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();
    if let Some(error) = invalid_env {
        tracing::warn!(error = %error, "invalid RUST_LOG filter; falling back to info");
    }
}

fn main() -> ExitCode {
    let mut args = Args::parse();
    if args.rules_identity {
        println!(
            "{}",
            dotaoss_proto::fingerprint_to_hex(dotaoss_core::BUILD_FINGERPRINT)
        );
        return ExitCode::SUCCESS;
    }
    if args.wire_fingerprint {
        println!(
            "{}",
            dotaoss_proto::fingerprint_to_hex(dotaoss_core::BUILD_FINGERPRINT)
        );
        return ExitCode::SUCCESS;
    }
    init_tracing();
    survive_file_size_limit();
    let keys = secret_env(SEATS_VAR).and_then(|seats| Ok((seats, secret_env(REFEREE_VAR)?)));
    match keys {
        Ok((seats, referee_key)) => {
            args.seats = seats.map_or_else(Vec::new, |s| s.split(',').map(str::to_owned).collect());
            args.referee_key = referee_key;
        }
        Err(error) => {
            eprintln!("dotaoss_server: {error}");
            return ExitCode::FAILURE;
        }
    }
    let result_version = args.result_version;
    // The end is printed the moment it is known, for the service: the server may then keep its
    // players a while (`--end-linger-secs`) before it exits.
    let (told, ends) = std::sync::mpsc::channel::<MatchEnd>();
    let printer = std::thread::spawn(move || {
        for end in ends {
            for line in departure(&end, result_version).0 {
                println!("{line}");
            }
        }
    });
    let served = serve(args, told);
    // Every end told has been printed once the server has let go of its side of the channel.
    if let Err(panic) = printer.join() {
        tracing::error!(?panic, "result printer thread panicked");
    }
    match served {
        Ok(end) => ExitCode::from(departure(&end, result_version).1),
        Err(error) => {
            eprintln!("dotaoss_server: {error}");
            ExitCode::from(failed(&error))
        }
    }
}

/// The exit code of a server that ended with `error`, whatever wraps the cause it has.
fn failed(error: &std::io::Error) -> u8 {
    let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(error) = cause {
        if error.is::<dotaoss_server::net::ListenerFailure>() {
            return EXIT_LISTENER;
        }
        // An `io::Error` passes over the error it holds, and gives that one's source as its own.
        cause = match error.downcast_ref().and_then(std::io::Error::get_ref) {
            Some(held) => Some(held),
            None => error.source(),
        };
    }
    EXIT_FAILURE
}

/// The lines a match's end leaves on stdout, and its exit code.
fn departure(end: &MatchEnd, result_version: u16) -> (Vec<String>, u8) {
    match end {
        MatchEnd::Over {
            winner,
            report,
            left,
            replay_truncated,
        } => (
            vec![result_line(
                *winner,
                report,
                *left,
                *replay_truncated,
                result_version,
            )],
            0,
        ),
        MatchEnd::Aborted {
            reason,
            report,
            replay_truncated,
        } => aborted_departure(*reason, report.as_ref(), *replay_truncated, result_version),
        MatchEnd::Abandoned { leaves, absent } => {
            let mut line = String::new();
            if !leaves.is_empty() {
                let facts = leaves
                    .iter()
                    .map(|left| format!("{}@{}", left.slot.index(), left.tick.index()))
                    .collect::<Vec<_>>()
                    .join(",");
                line.push_str(&format!(" leaves={facts}"));
            }
            if !absent.is_empty() {
                let slots = absent
                    .iter()
                    .map(|slot| slot.index().to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                line.push_str(&format!(" absent={slots}"));
            }
            let lines = if line.is_empty() {
                Vec::new()
            } else {
                vec![format!("ABANDONED{line}")]
            };
            (lines, EXIT_ABANDONED)
        }
    }
}

/// What a match the service ended from outside leaves on stdout, and its exit code. One that
/// began reports itself as far as it went to a launcher that reads `aborted` (result version 3):
/// no winner, nothing rated, the report of its stats. One that did not begin, or a launcher that
/// cannot read the field, gets no result: the first is a match nobody played, the second a failure,
/// and the launcher rates neither. The replay file a launcher asked for is made at the server's
/// start, so one that never began leaves it holding only its header (32 bytes, a replay of no
/// match), not no file.
fn aborted_departure(
    reason: AbortReason,
    report: Option<&dotaoss_proto::MatchReport>,
    replay_truncated: bool,
    result_version: u16,
) -> (Vec<String>, u8) {
    let told = format!("ABORTED reason={}", aborted_word(reason));
    if reason == AbortReason::Internal {
        return (vec![told], EXIT_INTERNAL);
    }
    let Some(report) = report else {
        return (vec![told], EXIT_ABANDONED);
    };
    if result_version < 3 {
        return (vec![told], EXIT_ABORTED);
    }
    (
        vec![told, aborted_line(reason, report, replay_truncated)],
        0,
    )
}

/// How a launcher is told who ended the match (`aborted=<word>`).
fn aborted_word(reason: AbortReason) -> &'static str {
    match reason {
        AbortReason::TimeLimit => "time_limit",
        AbortReason::Stopped => "stopped",
        AbortReason::Internal => "internal",
    }
}

/// The result line of a match ended from outside, for a launcher of result version 3 or later.
fn aborted_line(
    reason: AbortReason,
    report: &dotaoss_proto::MatchReport,
    replay_truncated: bool,
) -> String {
    debug_assert_ne!(
        reason,
        AbortReason::Internal,
        "internal panics never emit a RESULT line"
    );
    let (duration_ms, hex) = report_fields(report);
    let truncated = if replay_truncated {
        " replay=truncated"
    } else {
        ""
    };
    format!(
        "RESULT winner=draw duration_ms={duration_ms} report={hex}{truncated}{CLOSED} aborted={} v=3",
        aborted_word(reason)
    )
}

/// The length of the match in milliseconds and its report as hex, as a result line carries them.
fn report_fields(report: &dotaoss_proto::MatchReport) -> (u32, String) {
    let ms = u64::from(report.stats.duration.count()) * 1000
        / u64::from(dotaoss_core::rules::TICKS_PER_SECOND);
    let duration_ms = u32::try_from(ms).unwrap_or(u32::MAX);
    let bytes = encode_match_report(report).expect("a report encodes");
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    (duration_ms, hex)
}

/// Listens, says `READY`, and plays the match; its end is also told to `told` as soon as it is
/// known.
fn serve(mut args: Args, told: std::sync::mpsc::Sender<MatchEnd>) -> std::io::Result<MatchEnd> {
    if args.matchmaker.is_none() {
        args.matchmaker = std::env::var("RADOVID_PUBLIC_IDENTITY")
            .ok()
            .filter(|value| !value.is_empty())
            .map(|value| public_matchmaker(&value))
            .transpose()
            .map_err(std::io::Error::other)?;
    }
    let opts = server_opts(&args)?;
    // Contradicting options fail before READY, never after.
    check_opts(&opts).map_err(std::io::Error::other)?;
    // A replay that cannot be written fails before the port is announced.
    dotaoss_server::replay::ReplayWriter::open(
        opts.replay.as_deref(),
        opts.replay_max_bytes,
        opts.meta.as_deref(),
        false,
    )?;
    let listeners = listen(&args)?;
    let outside = outside_of(&args)?.telling(told);
    println!("READY");
    let profiles = launch_profiles(&args, opts.players).map_err(std::io::Error::other)?;
    match profiles {
        Some(profiles) => run_with_profiles(listeners, opts, profiles, outside),
        None => run_with(listeners, opts, outside),
    }
}

fn public_matchmaker(value: &str) -> Result<String, String> {
    dotaoss_replay::meta::public_matchmaker(value).then(|| value.to_owned())
        .ok_or_else(|| "expected a public matchmaker URI of at most 512 bytes, without credentials, query or fragment".into())
}

fn profile_accounts(value: &str) -> Result<String, String> {
    if value.len() > 209
        || value.split(',').count() > dotaoss_replay::meta::MAX_PROFILE_SEATS
        || value
            .split(',')
            .any(|account| account != "-" && !account.parse::<u64>().is_ok_and(|id| id != 0))
    {
        return Err("expected at most ten nonzero public account ids or '-'".into());
    }
    Ok(value.to_owned())
}

fn launch_profiles(
    args: &Args,
    players: u8,
) -> Result<Option<dotaoss_replay::meta::Profiles>, String> {
    let seats = match args.profile_accounts.as_deref() {
        Some(accounts) => {
            let seats = accounts
                .split(',')
                .enumerate()
                .map(|(slot, account)| {
                    Ok((
                        slot as u8,
                        if account == "-" {
                            None
                        } else {
                            Some(
                                account
                                    .parse::<u64>()
                                    .map_err(|_| "invalid public account id")?,
                            )
                        },
                    ))
                })
                .collect::<Result<Vec<_>, &str>>()?;
            if seats.len() != usize::from(players) {
                return Err("profile accounts must match the roster in slot order".into());
            }
            seats
        }
        None => (0..players).map(|slot| (slot, None)).collect(),
    };
    if args.matchmaker.is_none() {
        return Ok(None);
    }
    let public = args
        .matchmaker
        .as_deref()
        .filter(|uri| dotaoss_replay::meta::shareable_matchmaker(uri));
    let profiles = match public {
        Some(uri) => dotaoss_replay::meta::Profiles::new(Some(uri.to_owned()), seats)
            .ok_or("invalid public account mapping")?,
        None => dotaoss_replay::meta::Profiles::default(),
    };
    Ok(Some(profiles))
}

/// What the service asks of the server from outside: its time limit, and SIGTERM, which asks
/// for the match to be ended now (the way a launcher stops a game it runs).
fn outside_of(args: &Args) -> std::io::Result<Outside> {
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    signal_hook::flag::register(signal_hook::consts::SIGTERM, std::sync::Arc::clone(&stop))?;
    let limit = args.time_limit_secs.and_then(|secs| {
        TimeLimit::new(
            Duration::from_secs(secs),
            Duration::from_secs(args.time_limit_warning_secs),
        )
    });
    Ok(Outside::new(limit, StopRequest::on(stop))
        .lingering(Duration::from_secs(args.end_linger_secs)))
}

/// A variable of the environment; absent when unset or empty.
fn secret_env(name: &str) -> Result<Option<String>, String> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value).filter(|value| !value.is_empty())),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(format!("{name} is not UTF-8")),
    }
}

/// The line a launcher reads the result from: the winning team (0 Radiant,
/// 1 Dire) or a draw, the game time the match lasted, and the
/// [`dotaoss_proto::MatchReport`] as hex versioned report bytes.
fn result_line(
    winner: Team,
    report: &dotaoss_proto::MatchReport,
    left: Option<u8>,
    replay_truncated: bool,
    result_version: u16,
) -> String {
    let winner = match winner {
        Team::Radiant => "0",
        Team::Dire => "1",
        Team::Neutral | Team::Demo => "draw",
    };
    let (duration_ms, hex) = report_fields(report);
    let left = left.map_or_else(String::new, |slot| format!(" left={slot}"));
    let (truncated, closed) = if result_version >= 2 {
        (
            if replay_truncated {
                " replay=truncated"
            } else {
                ""
            },
            CLOSED,
        )
    } else {
        ("", "")
    };
    format!(
        "RESULT winner={winner} duration_ms={duration_ms} report={hex}{left}{truncated}{closed}"
    )
}

/// What a result line says of the server's files: the replay and the metadata are closed before
/// the end is told (`serve`), so the launcher may serve them, and report the match, while the
/// server goes on showing its players the end. A launcher that reads keys it does not know as
/// nothing (result version 2 or later) is told.
const CLOSED: &str = " artifacts=closed";

/// The replay's size cap in bytes: the smaller of `--replay-max-mib` (1..=256 MiB) and the
/// process's own file size limit, so the replay is closed whole before the kernel refuses a write
/// and never exceeds what a reader accepts.
fn replay_max_bytes(mib: u32) -> Option<u64> {
    let asked = u64::from(mib) << 20;
    let limit = rustix::process::getrlimit(rustix::process::Resource::Fsize).current;
    Some(limit.map_or(asked, |limit| asked.min(limit)))
}

fn parse_replay_max_mib(value: &str) -> Result<u32, String> {
    let max = dotaoss_replay::limits::DEFAULT_REPLAY_MAX_MIB;
    let mib = value.parse::<u32>().map_err(|_| {
        format!(
            "invalid --replay-max-mib '{value}'; expected a whole number of MiB in 1..={max}, \
             the largest replay file a reader accepts"
        )
    })?;
    if mib == 0 || mib > max {
        return Err(format!(
            "--replay-max-mib {mib} is outside 1..={max} MiB, the largest replay file a reader accepts"
        ));
    }
    Ok(mib)
}

/// Makes a write past the file size limit fail with `EFBIG` instead of ending the process with
/// SIGXFSZ, so the replay's writer stops and the match is played on.
fn survive_file_size_limit() {
    static SEEN: std::sync::OnceLock<std::sync::Arc<std::sync::atomic::AtomicBool>> =
        std::sync::OnceLock::new();
    let flag = SEEN.get_or_init(Default::default);
    if let Err(error) =
        signal_hook::flag::register(signal_hook::consts::SIGXFSZ, std::sync::Arc::clone(flag))
    {
        tracing::warn!(error = %error, "SIGXFSZ is not handled");
    }
}

/// The server's options from the command line.
fn server_opts(args: &Args) -> std::io::Result<ServerOpts> {
    let reserved = reservations(&args.seats).map_err(std::io::Error::other)?;
    let referee_key = args
        .referee_key
        .as_deref()
        .map(|hex| SeatKey::from_hex(hex).ok_or("a key is 64 hex digits"))
        .transpose()
        .map_err(std::io::Error::other)?;
    let players = player_count(args, reserved.len())?;
    launch_profiles(args, players).map_err(std::io::Error::other)?;
    let seat_chat = chat_mode(args.chat, &reserved);
    Ok(ServerOpts {
        mode: match args.mode {
            Mode::Realtime => dotaoss_proto::TickMode::Realtime,
            Mode::Lockstep => dotaoss_proto::TickMode::Lockstep,
        },
        tick_rate: args.tick_rate,
        players,
        replay: args.replay.clone(),
        replay_max_bytes: replay_max_bytes(args.replay_max_mib),
        meta: args.meta.clone(),
        seed: args.seed,
        match_id: args.match_id,
        reserved,
        referee_key,
        start_after: args.start_after_secs.map(Duration::from_secs),
        max_connections: Some(args.max_connections),
        map: args.map,
        rules: args.rules,
        ack_timeout_ticks: args.ack_timeout_ticks,
        idle_timeout: (args.idle_timeout_secs > 0)
            .then(|| Duration::from_secs(args.idle_timeout_secs)),
        cheats: args.cheats || args.lobby_cheats,
        lobby_cheats: args.lobby_cheats,
        immortal_structures: args.immortal_structures,
        immortal_heroes: args.immortal_heroes,
        neutral_items: args.neutral_items
            || (!args.no_neutral_items
                && dotaoss_server::MatchConfig::default_neutral_items(args.map, args.rules)),
        objectives: args.objectives,
        runes: args.runes,
        dummy_seat: args.dummy_seat,
        seated_start: args.seated_start,
        order_delays: order_delays(args, players).map_err(std::io::Error::other)?,
        messages_per_sec: args.messages_per_sec,
        max_spectators_per_seat: args.max_spectators_per_seat,
        spectators: args.spectators,
        heroes: args
            .heroes
            .as_ref()
            .map(|ids| ids.iter().copied().map(HeroId).collect()),
        abandon_unjoined: args.abandon_unjoined,
        empty_after: args.empty_after_secs.map(Duration::from_secs),
        pick_time: Duration::from_secs(args.pick_secs),
        pick_penalty_time: Duration::from_secs(dotaoss_core::rules::PICK_PENALTY_SECS),
        tactical_time: Duration::from_secs(args.tactical_secs),
        same_heroes: args.same_heroes_allowed.unwrap_or(
            args.rules != dotaoss_proto::RulePreset::CaptainsMode && !args.ability_draft,
        ),
        ability_draft: args.ability_draft,
        chat: ChatOpts {
            seats: seat_chat,
            spectators: args.spectator_chat,
            replay_team: args.replay_team_chat,
        },
    })
}

fn player_count(args: &Args, reservations: usize) -> std::io::Result<u8> {
    let players = match (args.players, reservations) {
        (Some(players), 0) => players,
        (None, 0) if args.rules == dotaoss_proto::RulePreset::CaptainsMode => 10,
        (None, 0) => 2,
        (Some(players), seats) if usize::from(players) != seats => {
            return Err(std::io::Error::other(format!(
                "--players {players} contradicts the {seats} reserved seats"
            )));
        }
        (_, seats) if args.dummy_seat || seats > usize::from(u8::MAX) => {
            return Err(std::io::Error::other(
                "reserved seats take no dummy seat and at most 255 seats",
            ));
        }
        (_, seats) => seats as u8,
    };
    Ok(players)
}

fn chat_mode(explicit: Option<SeatChat>, seats: &[ReservedSeat]) -> SeatChat {
    explicit.unwrap_or_else(|| {
        if seats
            .iter()
            .any(|seat| seat.kind == Some(dotaoss_proto::Role::Bot))
        {
            SeatChat::Pings
        } else {
            ChatOpts::DEFAULT.seats
        }
    })
}

/// Binds every listener the command line asks for, then announces each, the
/// TCP one first.
fn listen(args: &Args) -> std::io::Result<Listeners> {
    #[cfg(feature = "websocket")]
    let tls = args.tls_cert.is_some();
    #[cfg(not(feature = "websocket"))]
    let tls = false;
    let plain =
        plain_bind(args.bind, tls, args.insecure_plaintext).map_err(std::io::Error::other)?;
    if !plain.is_loopback() {
        tracing::warn!(
            bind = %plain,
            "plain text listener on non-loopback address: keys and orders cross the network in clear"
        );
    }
    let tcp = TcpListener::bind((plain, args.port))?;
    #[cfg(feature = "websocket")]
    if let Some(port) = args.ws_port {
        let tls = match (&args.tls_cert, &args.tls_key) {
            (Some(cert), Some(key)) => Some(dotaoss_server::net::Tls::from_pem_files(cert, key)?),
            _ => None,
        };
        let scheme = if tls.is_some() { "wss" } else { "ws" };
        let ws = TcpListener::bind((args.bind, port))?;
        println!("dotaoss_server listening on {}", tcp.local_addr()?);
        println!(
            "dotaoss_server listening on {scheme}://{}",
            ws.local_addr()?
        );
        let ws = dotaoss_server::net::WsListener::new(ws, tls);
        return Ok(Listeners::with_websocket(tcp, ws));
    }
    println!("dotaoss_server listening on {}", tcp.local_addr()?);
    Ok(tcp.into())
}

/// Where the plain-text listeners bind: `--bind` when it is loopback or plain
/// text was allowed there; loopback when the WebSocket port has a certificate,
/// so that only TLS leaves the machine; refused otherwise.
fn plain_bind(bind: IpAddr, tls: bool, insecure_plaintext: bool) -> Result<IpAddr, String> {
    if bind.is_loopback() || insecure_plaintext {
        return Ok(bind);
    }
    if tls {
        return Ok(match bind {
            IpAddr::V4(_) => Ipv4Addr::LOCALHOST.into(),
            IpAddr::V6(_) => Ipv6Addr::LOCALHOST.into(),
        });
    }
    Err(format!(
        "--bind {bind} lets other machines in, and without a certificate keys and orders would \
cross the network in clear: give the WebSocket port --tls-cert and --tls-key, or pass \
--insecure-plaintext for a network you trust"
    ))
}

/// One order delay per seat from the two lists, each holding one value for
/// every seat or one per seat.
fn order_delays(args: &Args, players: u8) -> Result<Vec<OrderDelay>, String> {
    let seats = usize::from(players);
    let per_seat = |values: &[u32], flag: &str| match values.len() {
        1 => Ok(vec![values[0]; seats]),
        n if n == seats => Ok(values.to_vec()),
        n => Err(format!(
            "--{flag} has {n} values for {seats} seats; give one or one per seat"
        )),
    };
    let bases = per_seat(&args.order_delay_ticks, "order-delay-ticks")?;
    let jitters = per_seat(&args.order_jitter_ticks, "order-jitter-ticks")?;
    let delays: Vec<OrderDelay> = bases
        .into_iter()
        .zip(jitters)
        .map(|(base, jitter)| OrderDelay { base, jitter })
        .collect();
    Ok(delays)
}

/// Seats from `key_hex:team:name[:kind]` or `key_hex:name` entries. A middle
/// field that is a team index (`0` or `1`) makes the team form, so a two-field
/// name may not start with one followed by a colon; in the team form a last
/// field `bot` or `human` states the kind of player the seat is for.
fn reservations(entries: &[String]) -> Result<Vec<ReservedSeat>, String> {
    let seats: Vec<ReservedSeat> = entries
        .iter()
        .enumerate()
        .map(|(slot, entry)| reservation(slot, entry))
        .collect::<Result<_, _>>()?;
    // A side may have no seat: a lobby started below its seats plays on with the sides it has, and
    // the side nobody sits on is never counted lost.
    Ok(seats)
}

/// The fifth reservation field is tagged and hex encoded; display names stay untouched. Without
/// the tag the seat is fixed to no version.
fn reservation_version(
    fields: &str,
) -> Result<(dotaoss_server::lobby::VersionSource, &str), String> {
    use dotaoss_server::lobby::VersionSource;
    // An entry without the tag states no version: the client's claim is never trusted by default.
    let Some((rest, encoded)) = fields.rsplit_once(":v=") else {
        return Ok((VersionSource::Fixed(None), fields));
    };
    if !matches!(rest.rsplit_once(':'), Some((_, "bot" | "human"))) {
        return Ok((VersionSource::Fixed(None), fields));
    }
    if encoded == "-" {
        return Ok((VersionSource::Fixed(None), rest));
    }
    if encoded.len() > dotaoss_proto::MAX_VERSION_LEN * 2 || !encoded.len().is_multiple_of(2) {
        return Err("invalid reserved version".to_owned());
    }
    let bytes: Result<Vec<_>, _> = encoded
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let pair = std::str::from_utf8(pair).map_err(|_| "invalid reserved version")?;
            u8::from_str_radix(pair, 16).map_err(|_| "invalid reserved version")
        })
        .collect();
    let version = String::from_utf8(bytes?).map_err(|_| "invalid reserved version")?;
    if !dotaoss_proto::valid_version(&version) {
        return Err("invalid reserved version".to_owned());
    }
    Ok((VersionSource::Fixed(Some(version)), rest))
}

fn reservation(slot: usize, entry: &str) -> Result<ReservedSeat, String> {
    let (key, rest) = entry
        .split_once(':')
        .ok_or("a seat reservation reads key_hex:team:name or key_hex:name")?;
    let (team, name) = match rest.split_once(':') {
        Some(("0", name)) => (Some(Team::Radiant), name),
        Some(("1", name)) => (Some(Team::Dire), name),
        _ => (None, rest),
    };
    let (version, identity) = if team.is_some() {
        reservation_version(name)?
    } else {
        (dotaoss_server::lobby::VersionSource::Fixed(None), name)
    };
    let name = identity;
    let (kind, name) = match name.rsplit_once(':') {
        Some((name, "bot")) if team.is_some() => (Some(Role::Bot), name),
        Some((name, "human")) if team.is_some() => (Some(Role::Player), name),
        _ => (None, name),
    };
    if matches!(
        version,
        dotaoss_server::lobby::VersionSource::Fixed(Some(_))
    ) && kind.is_none()
    {
        return Err("a version field needs an explicit reservation kind".to_owned());
    }
    let team = team.unwrap_or(if slot.is_multiple_of(2) {
        Team::Radiant
    } else {
        Team::Dire
    });
    if let Some(fault) = dotaoss_core::name_fault(name) {
        return Err(format!(
            "a seat name takes 1 to {} bytes of text without control, bidi or invisible characters ({fault:?})",
            rules::MAX_ANNOUNCED_NAME_BYTES
        ));
    }
    Ok(ReservedSeat {
        version,
        key: SeatKey::from_hex(key).ok_or("a key is 64 hex digits")?,
        name: name.to_owned(),
        team,
        kind,
    })
}

#[cfg(test)]
mod aborted_tests {
    use super::*;
    use dotaoss_proto::{MatchReport, MatchStats, SlotId};

    fn report() -> MatchReport {
        MatchReport {
            picks: Vec::new(),
            stats: MatchStats {
                duration: dotaoss_proto::Ticks::new(600),
                slots: Vec::new(),
                leaves: Vec::new(),
            },
        }
    }

    #[test]
    fn a_match_at_its_limit_gives_a_launcher_of_version_3_an_aborted_result_and_exit_0() {
        let (lines, code) = aborted_departure(AbortReason::TimeLimit, Some(&report()), false, 3);
        assert_eq!(code, 0);
        assert_eq!(lines[0], "ABORTED reason=time_limit");
        let fields: Vec<&str> = lines[1]
            .strip_prefix("RESULT ")
            .expect("a result line")
            .split(' ')
            .collect();
        assert_eq!(&fields[..2], ["winner=draw", "duration_ms=20000"]);
        assert!(fields.contains(&"aborted=time_limit") && fields.contains(&"v=3"));
        assert_eq!(lines.len(), 2);
    }

    #[test]
    fn a_launcher_that_cannot_read_aborted_gets_no_result_and_exit_code_4() {
        let (lines, code) = aborted_departure(AbortReason::TimeLimit, Some(&report()), false, 1);
        assert_eq!(
            (lines, code),
            (vec!["ABORTED reason=time_limit".to_owned()], 4)
        );
    }

    #[test]
    fn a_match_with_absent_seats_names_them_on_one_line_and_exits_3() {
        let end = MatchEnd::Abandoned {
            leaves: Vec::new(),
            absent: vec![SlotId::of::<1>(), SlotId::of::<3>()],
        };
        assert_eq!(
            departure(&end, 3),
            (vec!["ABANDONED absent=1,3".to_owned()], 3)
        );
    }

    #[test]
    fn leavers_and_absent_seats_share_one_abandoned_line() {
        let end = MatchEnd::Abandoned {
            leaves: vec![dotaoss_proto::MatchLeave {
                slot: SlotId::of::<0>(),
                tick: dotaoss_proto::Tick::ZERO,
            }],
            absent: vec![SlotId::of::<1>()],
        };
        assert_eq!(
            departure(&end, 3),
            (vec!["ABANDONED leaves=0@0 absent=1".to_owned()], 3)
        );
    }

    #[test]
    fn a_dead_listener_exits_with_code_6_however_deep_its_error_is_wrapped() {
        use dotaoss_server::net::ListenerFailure;
        use std::io::{Error, ErrorKind};

        #[derive(Debug)]
        struct Context(Error);
        impl std::fmt::Display for Context {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "serving the match: {}", self.0)
            }
        }
        impl std::error::Error for Context {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }

        let failure = || {
            Error::other(ListenerFailure {
                listener: "ws",
                detail: "its socket is gone".to_owned(),
            })
        };
        assert_eq!(failed(&failure()), EXIT_LISTENER);
        assert_eq!(
            failed(&Error::new(ErrorKind::ConnectionAborted, failure())),
            EXIT_LISTENER
        );
        assert_eq!(failed(&Error::other(Context(failure()))), EXIT_LISTENER);
        let nested = Error::other(Context(Error::other(Context(failure()))));
        assert_eq!(failed(&nested), EXIT_LISTENER);
        assert_eq!(EXIT_LISTENER, 6);

        assert_eq!(failed(&Error::from(ErrorKind::AddrInUse)), EXIT_FAILURE);
        let other = Error::other(Context(Error::other("its socket is gone")));
        assert_eq!(failed(&other), EXIT_FAILURE);
    }

    #[test]
    fn a_match_that_never_began_gives_no_result_and_exit_code_3() {
        let (lines, code) = aborted_departure(AbortReason::Stopped, None, false, 3);
        assert_eq!(
            (lines, code),
            (vec!["ABORTED reason=stopped".to_owned()], 3)
        );
    }

    #[test]
    fn internal_abort_exits_with_code_5_and_never_emits_result_line() {
        for (rep, version) in [(None, 3), (Some(report()), 3), (Some(report()), 1)] {
            let (lines, code) =
                aborted_departure(AbortReason::Internal, rep.as_ref(), false, version);
            assert_eq!(
                (lines, code),
                (vec!["ABORTED reason=internal".to_owned()], EXIT_INTERNAL),
                "AbortReason::Internal must exit with EXIT_INTERNAL (5) and emit no RESULT line"
            );
        }
    }

    #[test]
    fn default_replay_cli_caps_replay_size() {
        let args = Args::try_parse_from(["dotaoss_server", "--replay", "match.drp"])
            .expect("default replay CLI parses");
        assert_eq!(
            args.replay_max_mib,
            dotaoss_replay::limits::DEFAULT_REPLAY_MAX_MIB,
            "default --replay-max-mib must match the shared replay cap"
        );
        let cap = replay_max_bytes(args.replay_max_mib)
            .expect("default replay cap must produce a concrete byte bound");
        assert!(cap <= dotaoss_replay::limits::DEFAULT_REPLAY_MAX_BYTES);
    }

    #[test]
    fn replay_max_mib_refuses_zero_and_values_above_reader_cap() {
        let max = dotaoss_replay::limits::DEFAULT_REPLAY_MAX_MIB;
        for bad in [0, max + 1] {
            let err = Args::try_parse_from([
                "dotaoss_server",
                "--replay",
                "match.drp",
                "--replay-max-mib",
                &bad.to_string(),
            ])
            .expect_err("values outside 1..=DEFAULT_REPLAY_MAX_MIB must be refused");
            let msg = err.to_string();
            assert!(
                msg.contains(&format!(
                    "--replay-max-mib {bad} is outside 1..={max} MiB, the largest replay file a reader accepts"
                )),
                "unexpected error for --replay-max-mib {bad}: {msg}"
            );
        }
        for ok in [1, max] {
            let args = Args::try_parse_from([
                "dotaoss_server",
                "--replay",
                "match.drp",
                "--replay-max-mib",
                &ok.to_string(),
            ])
            .expect("boundary MiB values must be accepted");
            assert_eq!(args.replay_max_mib, ok);
        }
    }
}
