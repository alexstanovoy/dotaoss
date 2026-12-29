#![cfg(feature = "parity")]
#![forbid(unsafe_code)]

//! End-to-end tests for the `DOTAOSS_DUMP_REPLAY_DIR` `.drp` replay dump hook in
//! `dotaoss_testkit`: env handling (unset/empty/set/unwritable), `<dir>/<binary>/<stem>[.<n>].drp`
//! collision-free layout, canonical `dotaoss_replay` decoding, cross-process and in-process
//! byte-for-byte determinism, multi-server & parallel concurrency, panic safety, path-sanitization
//! security, and explicit `dump_replay()`.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use dotaoss_proto::{
    AbilityId, EventKind, FrameReader, FullRecord, HeroId, Inflictor, MatchInfo, ReplayRecord,
    ServerMsg, UnitKind,
};
use dotaoss_replay::reader::{ReplayPlayer, UnpackedReplay};
use dotaoss_testkit::{
    ARENA_EAST, ARENA_WEST, DUMP_REPLAY_DIR_ENV, DurationExt, ScenarioBuilder, Seat, TestServer,
};

const CHILD_MODE_ENV: &str = "DOTAOSS_TESTKIT_REPLAY_DUMP_CHILD_MODE";
const EXPECTED_BINARY_DIR: &str = "replay_dump";
static NEXT_TMP_DIR: AtomicU64 = AtomicU64::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TMP_DIR.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "dotaoss-testkit-drp-{label}-{}-{id}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create test temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(&self.path)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!(
                "dotaoss_testkit: failed to clean up temp dir '{}': {err}",
                self.path.display()
            );
        }
    }
}

struct DecodedDrp {
    info: MatchInfo,
    snapshots: Vec<FullRecord>,
    records: Vec<ReplayRecord>,
}

fn decode_and_verify_drp(path: &Path) -> DecodedDrp {
    // 1. Decode via canonical `dotaoss_replay::reader::ReplayPlayer::load`.
    let mut player = ReplayPlayer::load(path).expect("open .drp with ReplayPlayer");
    let mut records = Vec::new();
    while !player.finished() {
        let batch = player.read_through(u32::MAX);
        assert!(
            player.error().is_none(),
            "ReplayPlayer reported error on '{}': {:?}",
            path.display(),
            player.error()
        );
        records.extend(batch);
    }
    assert!(
        player.header().is_some(),
        "ReplayPlayer must decode the 56-byte replay preamble"
    );

    // 2. Cross-check raw decompression via `UnpackedReplay` + `FrameReader`.
    let file = File::open(path).expect("open .drp for UnpackedReplay");
    let mut unpacked = UnpackedReplay::new(file);
    let mut frames = FrameReader::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let mut raw_records = Vec::new();
    loop {
        while let Some(rec) = frames
            .next_message::<ReplayRecord>()
            .expect("decode framed ReplayRecord")
        {
            raw_records.push(rec);
        }
        let limit = chunk.len().min(frames.remaining_room());
        let n = unpacked
            .read(&mut chunk[..limit])
            .expect("unpack .drp zstd stream");
        if n == 0 {
            break;
        }
        frames
            .push(&chunk[..n])
            .expect("push unpacked bytes into FrameReader");
    }
    assert!(
        !raw_records.is_empty(),
        "unpacked .drp must contain replay records"
    );

    let mut info = None;
    let mut snapshots = Vec::new();
    for rec in &records {
        match rec {
            ReplayRecord::Msg(ServerMsg::MatchStart { info: match_info }) => {
                info = Some((**match_info).clone());
            }
            ReplayRecord::Msg(ServerMsg::Spectate(full)) => {
                snapshots.push((**full).clone());
            }
            _ => {}
        }
    }

    let info = info.expect("decoded .drp must start with MatchStart");
    assert!(
        !snapshots.is_empty(),
        "decoded .drp must contain Spectate snapshots"
    );
    DecodedDrp {
        info,
        snapshots,
        records,
    }
}

fn dir_filenames(dir: &Path) -> Vec<String> {
    if !dir.exists() {
        return Vec::new();
    }
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fn bin_dir(root: &Path) -> PathBuf {
    root.join(EXPECTED_BINARY_DIR)
}

fn run_sven_storm_bolt_duel(
    mut s: TestServer,
    sven: dotaoss_testkit::SeatHandle,
    axe: dotaoss_testkit::SeatHandle,
) -> (TestServer, u32) {
    s.hero(sven).cast_on(AbilityId::STORM_BOLT, axe);
    s.advance(1.5.s());
    s.hero(sven).attack(axe);
    s.advance(1.s());
    let final_tick = s.full_view_or_seat_tick(sven);
    (s, final_tick)
}

trait TickExt {
    fn full_view_or_seat_tick(&self, seat: dotaoss_testkit::SeatHandle) -> u32;
}

impl TickExt for TestServer {
    fn full_view_or_seat_tick(&self, seat: dotaoss_testkit::SeatHandle) -> u32 {
        self.view_of(seat).tick.index()
    }
}

fn build_duel_seats() -> [Seat; 2] {
    [
        Seat::rad(HeroId::SVEN)
            .at(ARENA_WEST)
            .level(6)
            .learn(AbilityId::STORM_BOLT, 4)
            .passive(),
        Seat::dire(HeroId::AXE).at(ARENA_EAST).level(6).passive(),
    ]
}

fn spawn_child_scenario(
    dump_env: Option<&str>,
    child_mode: &str,
    cwd: Option<&Path>,
) -> std::process::Output {
    let exe = std::env::current_exe().expect("resolve current test binary");
    let mut cmd = Command::new(exe);
    cmd.arg("--exact")
        .arg("env_child_scenario")
        .arg("--nocapture")
        .env(CHILD_MODE_ENV, child_mode);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    match dump_env {
        Some(val) => {
            cmd.env(DUMP_REPLAY_DIR_ENV, val);
        }
        None => {
            cmd.env_remove(DUMP_REPLAY_DIR_ENV);
        }
    }
    cmd.output().expect("spawn child test process")
}

/// Child test invoked directly during normal `cargo test` AND via subprocess with explicit
/// `DOTAOSS_DUMP_REPLAY_DIR` configurations to test real process-level env handling without
/// `unsafe` `set_var`.
#[test]
fn env_child_scenario() {
    let mode = std::env::var(CHILD_MODE_ENV).unwrap_or_default();
    let (s, [sven, axe]) = TestServer::arena(build_duel_seats()).build_with(&dotaoss_world::KITS);
    if mode == "panic" {
        let mut s = s;
        s.hero(sven).cast_on(AbilityId::STORM_BOLT, axe);
        s.advance(200.ms());
        panic!("intentional scenario panic before TestServer drop");
    }
    let (s, final_tick) = run_sven_storm_bolt_duel(s, sven, axe);
    if mode == "ok" {
        println!("FINAL_TICK={final_tick}");
    }
    drop(s);
}

#[test]
fn env_unset_and_empty_write_zero_files() {
    let tmp = TempDir::new("env-unset");
    let out_unset = spawn_child_scenario(None, "ok", Some(tmp.path()));
    assert!(
        out_unset.status.success(),
        "unset child failed: {}",
        String::from_utf8_lossy(&out_unset.stderr)
    );
    assert!(
        dir_filenames(tmp.path()).is_empty(),
        "unset DOTAOSS_DUMP_REPLAY_DIR must write zero files in CWD: {:?}",
        dir_filenames(tmp.path())
    );

    let out_empty = spawn_child_scenario(Some(""), "ok", Some(tmp.path()));
    assert!(
        out_empty.status.success(),
        "empty-env child failed: {}",
        String::from_utf8_lossy(&out_empty.stderr)
    );
    assert!(
        dir_filenames(tmp.path()).is_empty(),
        "empty DOTAOSS_DUMP_REPLAY_DIR must write zero files in CWD: {:?}",
        dir_filenames(tmp.path())
    );

    // In-process without dump config: explicit dump_replay() returns Ok(None) when env is unset.
    if dotaoss_testkit::dump_replay_dir().is_none() {
        let (mut s, [_sven, _axe]) =
            TestServer::arena(build_duel_seats()).build_with(&dotaoss_world::KITS);
        assert_eq!(s.dump_replay().expect("dump_replay without config"), None);
    }
}

#[test]
fn env_set_dumps_valid_drp_with_exact_ticks_units_and_events() {
    let tmp = TempDir::new("env-set");
    let target = tmp.path().join("replays");
    let output = spawn_child_scenario(Some(target.to_str().expect("utf8 path")), "ok", None);
    assert!(
        output.status.success(),
        "child scenario failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected_last_tick: u32 = stdout
        .lines()
        .find_map(|line| line.strip_prefix("FINAL_TICK="))
        .expect("child prints FINAL_TICK")
        .trim()
        .parse()
        .expect("parse FINAL_TICK");

    assert_eq!(dir_filenames(&target), vec![EXPECTED_BINARY_DIR]);
    let bin = bin_dir(&target);
    assert_eq!(dir_filenames(&bin), vec!["env_child_scenario.drp"]);

    let drp_path = bin.join("env_child_scenario.drp");
    let decoded = decode_and_verify_drp(&drp_path);

    // Verify MatchStart metadata and roster, plus recorded order frames.
    assert_eq!(decoded.info.picks.len(), 2);
    assert_eq!(decoded.info.picks[0].hero, HeroId::SVEN);
    assert_eq!(decoded.info.picks[1].hero, HeroId::AXE);
    assert!(
        decoded.records.iter().any(|rec| matches!(
            rec,
            ReplayRecord::Msg(ServerMsg::Orders { orders, .. }) if !orders.is_empty()
        )),
        "spectator .drp must include recorded order frames"
    );

    // Verify exact contiguous tick range from tick 1 through scenario completion.
    let ticks: Vec<u32> = decoded.snapshots.iter().map(|f| f.tick.index()).collect();
    let expected_ticks: Vec<u32> = (1..=expected_last_tick).collect();
    assert_eq!(
        ticks, expected_ticks,
        "spectator .drp must capture tick 1..={expected_last_tick} with no gaps"
    );

    // Verify hero units, Storm Bolt projectile flight, ability cast, attack launch, and damage events.
    let last = decoded.snapshots.last().expect("final snapshot");
    let heroes: BTreeSet<HeroId> = last
        .view
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Hero)
        .filter_map(|u| u.hero)
        .collect();
    assert!(heroes.contains(&HeroId::SVEN));
    assert!(heroes.contains(&HeroId::AXE));

    let saw_projectile = decoded
        .snapshots
        .iter()
        .any(|f| !f.view.projectiles.is_empty());
    assert!(
        saw_projectile,
        "spectator .drp must record Storm Bolt projectile frames"
    );

    let saw_cast = decoded.snapshots.iter().any(|f| {
        f.events.iter().any(|ev| {
            matches!(
                ev,
                EventKind::AbilityCast {
                    ability: AbilityId::STORM_BOLT,
                    ..
                }
            )
        })
    });
    assert!(saw_cast, "spectator .drp must record AbilityCast event");

    let saw_storm_bolt_damage = decoded.snapshots.iter().any(|f| {
        f.events.iter().any(|ev| {
            matches!(
                ev,
                EventKind::Damaged {
                    inflictor: Some(Inflictor::Ability(AbilityId::STORM_BOLT)),
                    amount,
                    ..
                } if *amount > 0
            )
        })
    });
    assert!(
        saw_storm_bolt_damage,
        "spectator .drp must record Storm Bolt damage event"
    );

    let saw_attack = decoded.snapshots.iter().any(|f| {
        f.events
            .iter()
            .any(|ev| matches!(ev, EventKind::AttackLaunched { .. }))
    });
    assert!(
        saw_attack,
        "spectator .drp must record AttackLaunched event"
    );
}

#[test]
fn env_determinism_across_independent_processes() {
    let tmp = TempDir::new("env-det");
    let dir_a = tmp.path().join("run_a");
    let dir_b = tmp.path().join("run_b");

    let out_a = spawn_child_scenario(Some(dir_a.to_str().expect("utf8")), "ok", None);
    let out_b = spawn_child_scenario(Some(dir_b.to_str().expect("utf8")), "ok", None);
    assert!(
        out_a.status.success(),
        "run A failed: {}",
        String::from_utf8_lossy(&out_a.stderr)
    );
    assert!(
        out_b.status.success(),
        "run B failed: {}",
        String::from_utf8_lossy(&out_b.stderr)
    );

    let bin_a = bin_dir(&dir_a);
    let bin_b = bin_dir(&dir_b);
    assert_eq!(dir_filenames(&bin_a), vec!["env_child_scenario.drp"]);
    assert_eq!(dir_filenames(&bin_b), vec!["env_child_scenario.drp"]);

    let bytes_a = fs::read(bin_a.join("env_child_scenario.drp")).expect("read run A .drp");
    let bytes_b = fs::read(bin_b.join("env_child_scenario.drp")).expect("read run B .drp");
    assert!(!bytes_a.is_empty());
    assert_eq!(
        bytes_a, bytes_b,
        "two independent OS runs must emit byte-for-byte identical .drp files"
    );
}

#[test]
fn env_panicking_test_writes_no_partial_drp() {
    let tmp = TempDir::new("env-panic");
    let target = tmp.path().join("panic_out");
    let output = spawn_child_scenario(Some(target.to_str().expect("utf8")), "panic", None);
    assert!(
        !output.status.success(),
        "panicking child must exit non-zero"
    );
    assert!(
        dir_filenames(&target).is_empty(),
        "panicking test must not emit partial .drp or .tmp files: {:?}",
        dir_filenames(&target)
    );
}

#[test]
fn env_unwritable_dir_fails_loudly_without_corrupt_file() {
    let tmp = TempDir::new("env-unwritable");
    let blocker = tmp.path().join("blocker_file");
    fs::write(&blocker, b"sentinel").expect("create blocker");
    let impossible_dir = blocker.join("nested");

    let output = spawn_child_scenario(Some(impossible_dir.to_str().expect("utf8")), "ok", None);
    assert!(
        !output.status.success(),
        "unwritable DOTAOSS_DUMP_REPLAY_DIR must fail loudly instead of succeeding silently"
    );
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        combined.contains("failed to dump .drp replay"),
        "expected clear diagnostic on unwritable dir, got:\n{combined}"
    );
    assert_eq!(fs::read(&blocker).expect("read blocker"), b"sentinel");
}

#[test]
fn in_process_determinism_parity_match_and_fog_omniscience() {
    let tmp = TempDir::new("inproc-det");
    let dir_a = tmp.path().join("a");
    let dir_b = tmp.path().join("b");

    let parity_bytes = {
        let (s, [sven, axe]) = TestServer::arena(build_duel_seats())
            .with_replay_parity()
            .dump_replay_dir(&dir_a)
            .build_with(&dotaoss_world::KITS);
        let (mut s, _) = run_sven_storm_bolt_duel(s, sven, axe);
        s.replay_bytes()
    };
    {
        let (s, [sven, axe]) = TestServer::arena(build_duel_seats())
            .dump_replay_dir(&dir_b)
            .build_with(&dotaoss_world::KITS);
        let (_s, _) = run_sven_storm_bolt_duel(s, sven, axe);
    }

    let bin_a = bin_dir(&dir_a);
    let bin_b = bin_dir(&dir_b);
    let files_a = dir_filenames(&bin_a);
    let files_b = dir_filenames(&bin_b);
    assert_eq!(files_a.len(), 1);
    assert_eq!(files_a, files_b);

    let dumped_a = fs::read(bin_a.join(&files_a[0])).expect("read dumped A");
    let dumped_b = fs::read(bin_b.join(&files_b[0])).expect("read dumped B");
    assert_eq!(
        dumped_a, dumped_b,
        "in-process runs must match byte-for-byte"
    );
    assert_eq!(
        dumped_a, parity_bytes,
        "dumped .drp must match TestServer::replay_bytes() byte-for-byte"
    );

    // Fog-of-war scenario must still record full omniscient spectator snapshots containing both teams.
    let dir_fog = tmp.path().join("fog");
    {
        let (mut s, [_sven, _axe]) = ScenarioBuilder::new()
            .no_creeps()
            .with_fog()
            .dump_replay_dir(&dir_fog)
            .seats([
                Seat::rad(HeroId::SVEN).passive(),
                Seat::dire(HeroId::AXE).passive(),
            ])
            .build_with(&dotaoss_world::KITS);
        s.advance(300.ms());
    }
    let fog_bin = bin_dir(&dir_fog);
    let fog_files = dir_filenames(&fog_bin);
    assert_eq!(fog_files.len(), 1);
    let decoded = decode_and_verify_drp(&fog_bin.join(&fog_files[0]));
    let last = decoded.snapshots.last().expect("final fog snapshot");
    let heroes: BTreeSet<HeroId> = last
        .view
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Hero)
        .filter_map(|u| u.hero)
        .collect();
    assert!(
        heroes.contains(&HeroId::SVEN) && heroes.contains(&HeroId::AXE),
        "fog-of-war dump must keep omniscient spectator view of both teams: {heroes:?}"
    );
}

#[test]
fn multi_server_and_parallel_threads_produce_distinct_valid_drps() {
    let tmp = TempDir::new("multi-conc");

    // 1. Multiple TestServers in one thread (both sequential and overlapping dropped out-of-order).
    let single_dir = tmp.path().join("single_thread");
    let handle = std::thread::Builder::new()
        .name("heroes::axe::multi_server".to_string())
        .spawn({
            let dir = single_dir.clone();
            move || {
                {
                    let (mut s1, _) = TestServer::arena(build_duel_seats())
                        .dump_replay_dir(&dir)
                        .build_with(&dotaoss_world::KITS);
                    s1.advance(200.ms());
                }
                let (mut s2, _) = TestServer::arena(build_duel_seats())
                    .dump_replay_dir(&dir)
                    .build_with(&dotaoss_world::KITS);
                let (mut s3, _) = TestServer::arena(build_duel_seats())
                    .dump_replay_dir(&dir)
                    .build_with(&dotaoss_world::KITS);
                s2.advance(300.ms());
                s3.advance(600.ms());
                // Drop s3 before s2 to verify creation-order naming is deterministic.
                drop(s3);
                drop(s2);
            }
        })
        .expect("spawn single-thread multi-server worker");
    handle.join().expect("single-thread multi-server succeeded");

    let single_bin = bin_dir(&single_dir);
    let single_files = dir_filenames(&single_bin);
    assert_eq!(
        single_files,
        vec![
            "heroes__axe__multi_server.2.drp",
            "heroes__axe__multi_server.3.drp",
            "heroes__axe__multi_server.drp",
        ]
    );
    let d1 = decode_and_verify_drp(&single_bin.join("heroes__axe__multi_server.drp"));
    let d2 = decode_and_verify_drp(&single_bin.join("heroes__axe__multi_server.2.drp"));
    let d3 = decode_and_verify_drp(&single_bin.join("heroes__axe__multi_server.3.drp"));
    assert!(d1.snapshots.len() < d2.snapshots.len());
    assert!(d2.snapshots.len() < d3.snapshots.len());

    // 2. Concurrent parallel threads (4 distinct names + 4 colliding identical names).
    let conc_dir = tmp.path().join("parallel");
    let mut workers = Vec::new();
    for idx in 0..4usize {
        let dir = conc_dir.clone();
        workers.push(
            std::thread::Builder::new()
                .name(format!("heroes::sven::parallel_{idx}"))
                .spawn(move || {
                    let (mut s, [sven, axe]) = TestServer::arena(build_duel_seats())
                        .seed(10 + idx as u64)
                        .dump_replay_dir(&dir)
                        .build_with(&dotaoss_world::KITS);
                    s.hero(sven).cast_on(AbilityId::STORM_BOLT, axe);
                    s.advance(400.ms());
                })
                .expect("spawn distinct parallel thread"),
        );
    }
    for idx in 0..4usize {
        let dir = conc_dir.clone();
        workers.push(
            std::thread::Builder::new()
                .name("shared_worker_name".to_string())
                .spawn(move || {
                    let (mut s, _) = TestServer::arena(build_duel_seats())
                        .seed(100 + idx as u64)
                        .dump_replay_dir(&dir)
                        .build_with(&dotaoss_world::KITS);
                    s.advance(200.ms());
                })
                .expect("spawn shared-name parallel thread"),
        );
    }
    for w in workers {
        w.join().expect("parallel worker completed");
    }

    let conc_bin = bin_dir(&conc_dir);
    let conc_files = dir_filenames(&conc_bin);
    assert_eq!(
        conc_files,
        vec![
            "heroes__sven__parallel_0.drp",
            "heroes__sven__parallel_1.drp",
            "heroes__sven__parallel_2.drp",
            "heroes__sven__parallel_3.drp",
            "shared_worker_name.2.drp",
            "shared_worker_name.3.drp",
            "shared_worker_name.4.drp",
            "shared_worker_name.drp",
        ]
    );
    for name in &conc_files {
        let decoded = decode_and_verify_drp(&conc_bin.join(name));
        assert!(decoded.snapshots.len() >= 5);
    }
}

#[test]
fn collision_classes_never_overwrite_each_other() {
    let tmp = TempDir::new("collisions");
    let root = tmp.path().join("out");

    // 1. `m::foo` (2 servers -> `m__foo.drp` and `m__foo.2.drp`) vs `m::foo__2` vs `m::foo::2`.
    let run_named = |name: &str, advance_ms_list: &[u64]| {
        let dir = root.clone();
        let name = name.to_string();
        let durations = advance_ms_list.to_vec();
        std::thread::Builder::new()
            .name(name)
            .spawn(move || {
                for ms in durations {
                    let (mut s, _) = TestServer::arena(build_duel_seats())
                        .dump_replay_dir(&dir)
                        .build_with(&dotaoss_world::KITS);
                    s.advance(ms.ms());
                }
            })
            .expect("spawn collision-class worker")
            .join()
            .expect("collision-class worker completed");
    };

    run_named("m::foo", &[100, 200]);
    run_named("m::foo__2", &[300]);
    run_named("m::foo::2", &[400]);

    // 2. `a::b` vs `a__b` vs `a:b` vs `a_b`.
    run_named("a::b", &[100]);
    run_named("a__b", &[200]);
    run_named("a:b", &[300]);
    run_named("a_b", &[400]);

    let bin = bin_dir(&root);
    let files = dir_filenames(&bin);
    assert_eq!(
        files.len(),
        8,
        "all 8 scenarios across collision classes must produce distinct files: {files:?}"
    );
    assert!(files.iter().any(|f| f == "m__foo.drp"));
    assert!(files.iter().any(|f| f == "m__foo.2.drp"));
    assert!(files.iter().any(|f| f == "m__foo__2.drp"));
    assert!(
        files
            .iter()
            .any(|f| f.starts_with("m__foo__2_") && f.ends_with(".drp"))
    );
    assert!(files.iter().any(|f| f == "a__b.drp"));
    assert!(
        files
            .iter()
            .any(|f| f.starts_with("a__b_") && f.ends_with(".drp"))
    );
    assert!(
        files
            .iter()
            .any(|f| f.starts_with("a_b_") && f.ends_with(".drp"))
    );
    assert!(files.iter().any(|f| f == "a_b.drp"));

    for name in &files {
        let decoded = decode_and_verify_drp(&bin.join(name));
        assert!(!decoded.snapshots.is_empty());
    }
}

#[test]
fn panic_safety_in_thread_writes_no_partial_drp() {
    let tmp = TempDir::new("panic-thread");
    let dir = tmp.path().join("out");
    let handle = std::thread::Builder::new()
        .name("heroes::axe::panics_mid_test".to_string())
        .spawn({
            let dir = dir.clone();
            move || {
                let (mut s, [sven, axe]) = TestServer::arena(build_duel_seats())
                    .dump_replay_dir(&dir)
                    .build_with(&dotaoss_world::KITS);
                s.hero(sven).cast_on(AbilityId::STORM_BOLT, axe);
                s.advance(200.ms());
                panic!("boom during scenario");
            }
        })
        .expect("spawn panicking worker");
    assert!(handle.join().is_err(), "worker thread must panic");
    assert!(
        dir_filenames(&dir).is_empty(),
        "panicking thread must leave zero files behind"
    );
}

#[test]
fn hostile_thread_names_stay_strictly_inside_target_dir() {
    let tmp = TempDir::new("security-names");
    let target_dir = tmp.path().join("sandbox");
    fs::create_dir_all(&target_dir).expect("create sandbox dir");

    let long_name = format!("heroes::axe::{}", "z".repeat(450));
    let hostile_names = [
        "../escape",
        "../../etc/passwd",
        "..\\..\\escape",
        "nested/sub/path",
        "..",
        ".",
        "-rf",
        "line\nbreak\tctrl\x1b",
        long_name.as_str(),
    ];

    for raw in hostile_names {
        let dir = target_dir.clone();
        let name = raw.to_string();
        let handle = std::thread::Builder::new()
            .name(name)
            .spawn(move || {
                let (mut s, _) = TestServer::arena(build_duel_seats())
                    .dump_replay_dir(&dir)
                    .build_with(&dotaoss_world::KITS);
                s.advance(100.ms());
            })
            .expect("spawn hostile-named thread");
        handle.join().expect("hostile-named thread completed");
    }

    // Sentinel parent directory must contain ONLY `sandbox` (zero traversal), and `sandbox` must
    // contain ONLY the sanitized binary directory.
    assert_eq!(
        dir_filenames(tmp.path()),
        vec!["sandbox"],
        "hostile thread name escaped target directory"
    );
    assert_eq!(dir_filenames(&target_dir), vec![EXPECTED_BINARY_DIR]);

    let bin = bin_dir(&target_dir);
    let files = dir_filenames(&bin);
    assert_eq!(
        files.len(),
        hostile_names.len(),
        "every hostile thread name must produce a distinct safe .drp: {files:?}"
    );
    for name in &files {
        assert!(name.ends_with(".drp"), "unexpected non-.drp file: {name:?}");
        assert!(name.len() <= 240, "filename too long: {} bytes", name.len());
        assert!(
            !name.starts_with('.') && !name.starts_with('-') && !name.contains(".."),
            "unsafe filename emitted: {name:?}"
        );
        let decoded = decode_and_verify_drp(&bin.join(name));
        assert!(!decoded.snapshots.is_empty());
    }
}

#[test]
fn explicit_dump_replay_writes_once_and_matches_parity() {
    let tmp = TempDir::new("explicit-dump");
    let auto_dir = tmp.path().join("auto");

    let (expected_bytes, dumped_path) = {
        let (s, [sven, axe]) = TestServer::arena(build_duel_seats())
            .with_replay_parity()
            .dump_replay_dir(&auto_dir)
            .build_with(&dotaoss_world::KITS);
        let (mut s, _) = run_sven_storm_bolt_duel(s, sven, axe);
        let bytes = s.replay_bytes();
        let path = s
            .dump_replay()
            .expect("explicit dump_replay succeeds")
            .expect("dumper was active");
        // Second call is a clean no-op and Drop must not emit a duplicate `.2.drp`.
        assert_eq!(s.dump_replay().expect("second dump_replay"), None);
        (bytes, path)
    };

    let bin = bin_dir(&auto_dir);
    assert_eq!(dir_filenames(&bin).len(), 1);
    assert_eq!(dumped_path.parent(), Some(bin.as_path()));
    assert_eq!(fs::read(&dumped_path).expect("read dumped"), expected_bytes);
    assert!(!decode_and_verify_drp(&dumped_path).snapshots.is_empty());
}
