//! End-to-end TCP tests driving [`dotaoss_bot::StockBot`] against a live in-process
//! `dotaoss_server` through both [`dotaoss_bot_sdk::play_link`] and the `dotaoss_bot` CLI binary.

use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use dotaoss_bot::StockBot;
use dotaoss_bot_sdk::BotRng;
use dotaoss_client_sdk::{Net, Transport, join};
use dotaoss_core::DOTA_ID;
use dotaoss_proto::{
    ClientMsg, HeroId, MatchAction, Role, RulePreset, SeatKey, ServerMsg, Team, TickMode,
};
use dotaoss_replay::reader::ReplayPlayer;
use dotaoss_server::{
    chat::ChatOpts,
    game_loop::{DEFAULT_SPECTATORS_PER_SEAT, MatchEnd, ServerOpts, run_with},
    lobby::{ReservedSeat, VersionSource},
    net::DEFAULT_MESSAGES_PER_SEC,
    outside::{Outside, StopRequest},
    spectators::Spectators,
};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

fn assert_winner(ended: MatchEnd, expected: Team) {
    match ended {
        MatchEnd::Over { winner, .. } => assert_eq!(winner, expected),
        other => panic!("expected MatchEnd::Over({expected:?}), got {other:?}"),
    }
}

fn scratch_path(stem: &str, ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "dotaoss-bot-e2e-{}-{}-{}.{ext}",
        std::process::id(),
        TEST_COUNTER.fetch_add(1, Ordering::Relaxed),
        stem
    ))
}

fn solo_mid_dummy_opts() -> ServerOpts {
    ServerOpts {
        mode: TickMode::Lockstep,
        tick_rate: 30,
        players: 2,
        map: DOTA_ID,
        rules: RulePreset::SoloMid,
        replay: None,
        replay_max_bytes: None,
        meta: None,
        seed: Some(11),
        match_id: None,
        reserved: Vec::new(),
        referee_key: None,
        start_after: Some(dotaoss_dev_features::hang_guard()),
        max_connections: None,
        cheats: false,
        lobby_cheats: false,
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        objectives: None,
        runes: None,
        dummy_seat: true,
        seated_start: false,
        ack_timeout_ticks: 150,
        idle_timeout: None,
        order_delays: Vec::new(),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        max_spectators_per_seat: DEFAULT_SPECTATORS_PER_SEAT,
        spectators: Spectators::Off,
        heroes: None,
        abandon_unjoined: true,
        empty_after: Some(Duration::ZERO),
        pick_time: dotaoss_dev_features::hang_guard(),
        pick_penalty_time: Duration::from_secs(5),
        tactical_time: Duration::ZERO,
        same_heroes: true,
        ability_draft: false,
        chat: ChatOpts::DEFAULT,
    }
}

fn hex_key(byte: u8) -> String {
    format!("{byte:02x}").repeat(32)
}

fn spawn_server(
    opts: ServerOpts,
) -> (
    String,
    Arc<AtomicBool>,
    thread::JoinHandle<std::io::Result<MatchEnd>>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let address = listener.local_addr().expect("addr").to_string();
    let stop = Arc::new(AtomicBool::new(false));
    let outside = Outside::new(None, StopRequest::on(Arc::clone(&stop)));
    let handle = thread::spawn(move || run_with(listener, opts, outside));
    (address, stop, handle)
}

fn spawn_leaving_opponent(
    address: String,
    name: &'static str,
    hero: HeroId,
    key: Option<SeatKey>,
    leave_after_ticks: u32,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut link = Net::connect(&address).expect("dire connect");
        let _ = join(&mut link, name, hero, key).expect("dire join");
        let mut ticks = 0u32;
        let mut left = false;
        while let Some(msg) = link.recv().expect("dire recv") {
            match msg {
                ServerMsg::Ping if !left => link.send(&ClientMsg::Pong).expect("pong"),
                ServerMsg::Tick(record) if !left => {
                    ticks += 1;
                    link.send(&ClientMsg::Ack {
                        tick: record.view.tick,
                    })
                    .expect("ack");
                    if ticks >= leave_after_ticks {
                        left = true;
                        link.send(&ClientMsg::Match(MatchAction::Leave))
                            .expect("leave");
                    }
                }
                ServerMsg::MatchOver { .. } | ServerMsg::MatchAborted { .. } => break,
                _ => {}
            }
        }
    })
}

#[test]
fn stock_bot_plays_solo_mid_match_via_play_link_with_zero_linger() {
    let (address, stop, server) = spawn_server(solo_mid_dummy_opts());

    let mut bot: Option<StockBot> = None;
    let mut rng = BotRng::new(7);
    let outcome =
        dotaoss_bot_sdk::play_link(&address, "stock-link", HeroId::SHADOW_FIEND, |session| {
            let slot = session.slot().expect("seated");
            let stock = bot.get_or_insert_with(|| StockBot::new(vec![slot]).expect("stock bot"));
            stock
                .think_seat(session, &mut rng)
                .expect("stock think")
                .orders
        });
    if outcome.is_err() {
        stop.store(true, Ordering::Relaxed);
    }
    let outcome = outcome.expect("play_link match must succeed even with zero server linger");
    let ended = server
        .join()
        .expect("server thread")
        .expect("server completed match");
    assert_eq!(outcome.team, Team::Radiant);
    assert_eq!(outcome.winner, Team::Radiant);
    assert!(outcome.ticks > 0, "match must advance ticks");
    assert_eq!(
        outcome.rejections, 0,
        "StockBot must emit zero rejected orders over live TCP"
    );
    assert_winner(ended, Team::Radiant);
}

#[test]
fn play_link_recovers_match_over_on_opponent_leave_with_zero_linger() {
    // Server calls close_all() immediately when an opponent leaves (even when linger is set).
    // Link with Redial::DEFAULT must drain MatchOver instead of retrying for 142 s.
    let mut opts = solo_mid_dummy_opts();
    opts.dummy_seat = false;
    let (address, stop, server) = spawn_server(opts);

    let dire = spawn_leaving_opponent(
        address.clone(),
        "dire-leaver",
        HeroId::SHADOW_FIEND,
        None,
        25,
    );

    let mut bot: Option<StockBot> = None;
    let mut rng = BotRng::new(13);
    let outcome =
        dotaoss_bot_sdk::play_link(&address, "stock-leave", HeroId::SHADOW_FIEND, |session| {
            let slot = session.slot().expect("seated");
            let stock = bot.get_or_insert_with(|| StockBot::new(vec![slot]).expect("stock bot"));
            stock
                .think_seat(session, &mut rng)
                .expect("stock think")
                .orders
        });
    if outcome.is_err() {
        stop.store(true, Ordering::Relaxed);
    }
    let outcome = outcome.expect("play_link must drain MatchOver immediately on opponent Leave");
    dire.join().expect("dire thread");
    let ended = server
        .join()
        .expect("server thread")
        .expect("server completed");
    assert_eq!(outcome.winner, outcome.team);
    assert!(outcome.ticks >= 25);
    assert_winner(ended, outcome.team);
}

#[test]
fn cli_binary_plays_solo_mid_match_with_replay_and_summary() {
    let (address, stop, server) = spawn_server(solo_mid_dummy_opts());

    let replay_path = scratch_path("solo-mid", "drp");
    let summary_path = scratch_path("solo-mid", "json");
    let output = Command::new(env!("CARGO_BIN_EXE_dotaoss_bot"))
        .env_remove("DOTAOSS_SEATS")
        .env_remove("DOTAOSS_KEY")
        .args([
            "--address",
            &address,
            "--team",
            "radiant",
            "--seat",
            "0",
            "--hero",
            "npc_dota_hero_nevermore",
            "--name",
            "stock-cli",
            "--map",
            "dota",
            "--rules",
            "solo_mid",
            "--rng-seed",
            "7",
            "--replay",
        ])
        .arg(&replay_path)
        .arg("--summary")
        .arg(&summary_path)
        .output()
        .expect("spawn dotaoss_bot CLI");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        stop.store(true, Ordering::Relaxed);
        let ended = server.join().ok();
        panic!(
            "dotaoss_bot CLI failed ({:?})\nended: {ended:?}\nstdout: {stdout}\nstderr: {stderr}",
            output.status
        );
    }
    let ended = server
        .join()
        .expect("server thread")
        .expect("server completed match");
    assert!(
        stdout.contains("match_result seats=1") && stdout.contains("winner=Some(Radiant)"),
        "unexpected stdout: {stdout}"
    );
    assert_winner(ended, Team::Radiant);

    let summary_raw = fs::read_to_string(&summary_path).expect("summary file");
    let summary: serde_json::Value =
        serde_json::from_str(&summary_raw).expect("summary must be valid JSON");
    assert_eq!(summary["rng_seed"], 7);
    assert!(summary["aborted"].is_null());
    assert_eq!(summary["seats"][0]["winner"], "Radiant");
    assert_eq!(
        summary["seats"][0]["rejections"], 0,
        "CLI StockBot must incur zero rejections: {summary_raw}"
    );

    let replay_file = fs::File::open(&replay_path).expect("replay file");
    let mut player = ReplayPlayer::from_reader(replay_file);
    let mut saw_start = false;
    let mut ticks = 0u32;
    let mut saw_over = false;
    while !player.finished() {
        let batch = player.read_messages_through(u32::MAX);
        if batch.is_empty() {
            break;
        }
        for msg in batch {
            match msg {
                ServerMsg::MatchStart { .. } => saw_start = true,
                ServerMsg::Tick(_) => ticks += 1,
                ServerMsg::MatchOver { winner, .. } => {
                    assert_eq!(winner, Team::Radiant);
                    saw_over = true;
                }
                _ => {}
            }
        }
    }
    assert!(
        player.error().is_none(),
        "replay reader error: {:?}",
        player.error()
    );
    assert!(saw_start && ticks > 0 && saw_over);

    drop(fs::remove_file(&replay_path));
    drop(fs::remove_file(&summary_path));
}

#[test]
fn cli_binary_plays_multi_seat_reserved_team_via_env() {
    let k0 = hex_key(0x11);
    let k1 = hex_key(0x22);
    let k2 = hex_key(0x33);
    let reserved = vec![
        ReservedSeat {
            key: SeatKey::from_hex(&k0).expect("k0"),
            team: Team::Radiant,
            // Colon inside display name exercises server-parity reservation parsing.
            name: "rad:0".to_owned(),
            kind: Some(Role::Bot),
            version: VersionSource::default(),
        },
        ReservedSeat {
            key: SeatKey::from_hex(&k1).expect("k1"),
            team: Team::Dire,
            name: "dire-1".to_owned(),
            kind: Some(Role::Bot),
            version: VersionSource::default(),
        },
        ReservedSeat {
            key: SeatKey::from_hex(&k2).expect("k2"),
            team: Team::Radiant,
            name: "rad-2".to_owned(),
            kind: Some(Role::Bot),
            version: VersionSource::default(),
        },
    ];
    let mut opts = solo_mid_dummy_opts();
    opts.players = 3;
    opts.rules = RulePreset::Default;
    opts.dummy_seat = false;
    opts.same_heroes = false;
    opts.reserved = reserved;

    let (address, stop, server) = spawn_server(opts);

    let dire_key = SeatKey::from_hex(&k1).expect("dire key");
    let dire = spawn_leaving_opponent(address.clone(), "dire-1", HeroId::LINA, Some(dire_key), 45);

    let env_seats = format!("{k0}:0:rad:0:bot,{k1}:1:dire-1:bot,{k2}:0:rad-2:bot");
    let summary_path = scratch_path("multi-seat", "json");
    let output = Command::new(env!("CARGO_BIN_EXE_dotaoss_bot"))
        .env("DOTAOSS_SEATS", &env_seats)
        .env_remove("DOTAOSS_KEY")
        .env("RUST_LOG", "trace")
        .args([
            "--address",
            &address,
            "--seats",
            "0,2",
            "--hero",
            "npc_dota_hero_sven",
            "--map",
            "dota",
            "--rules",
            "default",
            "--rng-seed",
            "19",
            "--summary",
        ])
        .arg(&summary_path)
        .output()
        .expect("spawn multi-seat dotaoss_bot CLI");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        stop.store(true, Ordering::Relaxed);
        drop(dire.join());
        let ended = server.join().ok();
        panic!(
            "multi-seat CLI failed ({:?})\nended: {ended:?}\nstdout: {stdout}\nstderr: {stderr}",
            output.status
        );
    }
    dire.join().expect("dire thread");
    let ended = server
        .join()
        .expect("server thread")
        .expect("server completed");
    assert!(
        stdout.contains("match_result seats=2") && stdout.contains("winner=Some(Radiant)"),
        "unexpected stdout: {stdout}"
    );
    assert_winner(ended, Team::Radiant);
    for secret in [&k0, &k1, &k2] {
        assert!(
            !stdout.contains(secret) && !stderr.contains(secret),
            "seat secret leaked under RUST_LOG=trace"
        );
    }

    let summary_raw = fs::read_to_string(&summary_path).expect("multi-seat summary");
    let summary: serde_json::Value =
        serde_json::from_str(&summary_raw).expect("multi-seat summary must be valid JSON");
    assert_eq!(summary["seats"][0]["slot"], 0);
    assert_eq!(summary["seats"][1]["slot"], 2);
    assert!(
        summary["orders"].as_u64().unwrap_or(0) > 0,
        "multi-seat StockBot must emit real orders: {summary_raw}"
    );
    drop(fs::remove_file(&summary_path));
}

#[test]
fn cli_binary_supports_env_key_with_trace_logging_and_rejects_bad_invocations() {
    let help = Command::new(env!("CARGO_BIN_EXE_dotaoss_bot"))
        .arg("--help")
        .output()
        .expect("spawn --help");
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    assert!(help_text.contains("Usage: dotaoss_bot"));
    assert!(
        !help_text.contains("--key"),
        "help text must not advertise a --key argv flag"
    );

    // Real binary error path 1: removed --key flag is rejected by name without echoing its value.
    let key_arg = hex_key(0xaa);
    let key_flag = Command::new(env!("CARGO_BIN_EXE_dotaoss_bot"))
        .args(["--key", &key_arg])
        .output()
        .expect("spawn --key rejection");
    assert_eq!(key_flag.status.code(), Some(1));
    let key_out = String::from_utf8_lossy(&key_flag.stdout);
    let key_err = String::from_utf8_lossy(&key_flag.stderr);
    assert!(
        key_err.contains(r#"unknown option \"--key\""#),
        "expected unknown option diagnostic, got: {key_err}"
    );
    assert!(
        !key_out.contains(&key_arg) && !key_err.contains(&key_arg),
        "rejected --key value must never be echoed: err={key_err}"
    );

    // Real binary error path 2: malformed DOTAOSS_KEY exits 1 and never echoes the secret.
    let bad_secret = "not_valid_hex_secret_token_9876543210";
    let bad_env = Command::new(env!("CARGO_BIN_EXE_dotaoss_bot"))
        .env_remove("DOTAOSS_SEATS")
        .env("DOTAOSS_KEY", bad_secret)
        .env("RUST_LOG", "trace")
        .output()
        .expect("spawn bad DOTAOSS_KEY");
    assert_eq!(bad_env.status.code(), Some(1));
    let bad_out = String::from_utf8_lossy(&bad_env.stdout);
    let bad_err = String::from_utf8_lossy(&bad_env.stderr);
    assert!(
        !bad_out.contains(bad_secret) && !bad_err.contains(bad_secret),
        "malformed DOTAOSS_KEY must never echo secret material: err={bad_err}"
    );

    // Real binary error path 3: bad --summary path fails immediately before dialing any server.
    let bad_summary = Command::new(env!("CARGO_BIN_EXE_dotaoss_bot"))
        .env_remove("DOTAOSS_SEATS")
        .env_remove("DOTAOSS_KEY")
        .args([
            "--address",
            "127.0.0.1:1",
            "--summary",
            "/nonexistent-dotaoss-bot-dir/summary.json",
        ])
        .output()
        .expect("spawn bad --summary");
    assert_eq!(bad_summary.status.code(), Some(1));
    let bad_summary_err = String::from_utf8_lossy(&bad_summary.stderr);
    assert!(
        bad_summary_err.contains("failed to open --summary output"),
        "expected file open error before dialing, got: {bad_summary_err}"
    );

    // Reserved-seat server for live bad-key rejection + DOTAOSS_KEY happy path under RUST_LOG=trace.
    let k0 = hex_key(0x44);
    let k1 = hex_key(0x55);
    let wrong_key = hex_key(0xff);
    let mut opts = solo_mid_dummy_opts();
    opts.dummy_seat = false;
    opts.reserved = vec![
        ReservedSeat {
            key: SeatKey::from_hex(&k0).expect("k0"),
            team: Team::Radiant,
            name: "rad-key".to_owned(),
            kind: Some(Role::Bot),
            version: VersionSource::default(),
        },
        ReservedSeat {
            key: SeatKey::from_hex(&k1).expect("k1"),
            team: Team::Dire,
            name: "dire-key".to_owned(),
            kind: Some(Role::Bot),
            version: VersionSource::default(),
        },
    ];
    let (address, stop, server) = spawn_server(opts);

    let dire_key = SeatKey::from_hex(&k1).expect("dire key");
    let dire = spawn_leaving_opponent(
        address.clone(),
        "dire-key",
        HeroId::SHADOW_FIEND,
        Some(dire_key),
        30,
    );

    // Real binary error path 4: server rejects a well-formed but unauthorized DOTAOSS_KEY with
    // exit code 1 and never echoes the key even under RUST_LOG=trace.
    let bad_auth = Command::new(env!("CARGO_BIN_EXE_dotaoss_bot"))
        .env_remove("DOTAOSS_SEATS")
        .env("DOTAOSS_KEY", &wrong_key)
        .env("RUST_LOG", "trace")
        .args([
            "--address",
            &address,
            "--team",
            "radiant",
            "--seat",
            "0",
            "--name",
            "rad-key",
            "--hero",
            "npc_dota_hero_nevermore",
        ])
        .output()
        .expect("spawn unauthorized DOTAOSS_KEY CLI");
    let bad_auth_out = String::from_utf8_lossy(&bad_auth.stdout);
    let bad_auth_err = String::from_utf8_lossy(&bad_auth.stderr);
    assert_eq!(
        bad_auth.status.code(),
        Some(1),
        "unauthorized key must exit 1: out={bad_auth_out} err={bad_auth_err}"
    );
    assert!(
        !bad_auth_out.contains(&wrong_key) && !bad_auth_err.contains(&wrong_key),
        "unauthorized key leaked under RUST_LOG=trace: err={bad_auth_err}"
    );

    let output = Command::new(env!("CARGO_BIN_EXE_dotaoss_bot"))
        .env_remove("DOTAOSS_SEATS")
        .env("DOTAOSS_KEY", &k0)
        .env("RUST_LOG", "trace")
        .args([
            "--address",
            &address,
            "--team",
            "radiant",
            "--seat",
            "0",
            "--name",
            "rad-key",
            "--hero",
            "npc_dota_hero_nevermore",
        ])
        .output()
        .expect("spawn DOTAOSS_KEY CLI");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        stop.store(true, Ordering::Relaxed);
        drop(dire.join());
        let ended = server.join().ok();
        panic!("DOTAOSS_KEY CLI failed: ended={ended:?} stdout={stdout} stderr={stderr}");
    }
    dire.join().expect("dire thread");
    let ended = server.join().expect("server thread").expect("server end");
    assert_winner(ended, Team::Radiant);
    assert!(
        !stdout.contains(&k0) && !stderr.contains(&k0),
        "seat key must never appear in stdout or stderr even at RUST_LOG=trace"
    );
}
