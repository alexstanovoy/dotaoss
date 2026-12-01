//! Integration, determinism, corruption, batch, and real-replay roundtrip validation tests
//! verifying converted `.brp` files through `bota_client_core` and `bota_replay`.

use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};

use bota_brp_from_dem::{
    BatchOptions, ConvertOptions, convert_batch, convert_file, convert_reader, discover_dem_files,
    output_brp_path,
};
use bota_client_core::{
    ClientSession, MatchStatic, ReplayPlayer, SessionOptions, UnpackedReplay, meta_of_replay,
};
use bota_proto::{FrameReader, Order, ReplayRecord, ServerMsg, Team, UnitKind};

/// Validates a converted `.brp` file end-to-end against every `bota` consumer:
/// 1. `UnpackedReplay` (pure-Rust `ruzstd` decompression) + `FrameReader` framing
/// 2. `ClientSession::spectator` strict validation of EVERY `ServerMsg` tick-by-tick
/// 3. `ReplayPlayer::load` + `require_current_wire()` playback to completion
/// 4. `bota_replay::trailer::find` + `bota_replay::meta::decode` + `meta_of_replay` agreement
/// 5. Honest per-team `seen_by` visibility (neither trivially all-true nor all-false)
/// 6. Non-empty real player orders (`ReplayRecord::Orders`)
fn validate_brp_end_to_end(brp_path: &Path, standalone_meta: Option<&Path>) {
    // 1. Unpack entire stream via pure-Rust `UnpackedReplay` and feed `ClientSession::spectator`.
    let mut unpacked = Vec::new();
    UnpackedReplay::new(File::open(brp_path).expect("open brp"))
        .read_to_end(&mut unpacked)
        .expect("UnpackedReplay must decompress cleanly to EOF");
    assert!(!unpacked.is_empty(), "unpacked stream must be non-empty");

    let mut reader = FrameReader::new();
    reader.push(&unpacked);

    let mut session: Option<ClientSession> = None;
    let mut header_seen = false;
    let mut match_start_seen = false;
    let mut match_over_seen = false;
    let mut snapshots = 0u64;
    let mut orders_total = 0u64;
    let mut has_move = false;
    let mut has_attack = false;
    let mut has_cast_or_use = false;
    let mut has_buy = false;
    let mut has_learn = false;
    let mut enemy_hero_visible = 0u64;
    let mut enemy_hero_hidden = 0u64;
    let mut own_team_always_visible = true;

    while let Some(record) = reader
        .next_message::<ReplayRecord>()
        .expect("every frame must decode as ReplayRecord")
    {
        match record {
            ReplayRecord::Header(hdr) => {
                assert!(!header_seen, "Header must appear exactly once");
                assert_eq!(hdr.magic, bota_proto::ReplayHeader::MAGIC);
                assert_eq!(hdr.wire_fingerprint, bota_core::WIRE_FINGERPRINT);
                header_seen = true;
            }
            ReplayRecord::Msg(msg) => {
                match &msg {
                    ServerMsg::MatchStart { info } => {
                        assert_eq!(info.map, bota_core::DOTA_ID);
                        assert_eq!(info.picks.len(), 10, "5v5 replay must have 10 picks");
                        assert_eq!(info.trees.len(), 2394);
                        assert_eq!(info.terrain_cells, 288);
                        let statics =
                            MatchStatic::new(info).expect("MatchStatic::new must accept MatchInfo");
                        session =
                            Some(ClientSession::spectator(statics, SessionOptions::default()));
                        match_start_seen = true;
                        continue;
                    }
                    ServerMsg::Snapshot { view } => {
                        snapshots += 1;
                        assert!(view.viewer.is_none(), "replay snapshots must be fogless");
                        for u in &view.units {
                            let seen = u.seen_by.expect("every replay unit must carry seen_by");
                            if matches!(u.team, Team::Radiant | Team::Dire) && !seen.by(u.team) {
                                own_team_always_visible = false;
                            }
                            if u.kind == UnitKind::Hero
                                && matches!(u.team, Team::Radiant | Team::Dire)
                            {
                                if seen.by(u.team.enemy()) {
                                    enemy_hero_visible += 1;
                                } else {
                                    enemy_hero_hidden += 1;
                                }
                            }
                        }
                    }
                    ServerMsg::MatchOver { winner, stats } => {
                        assert!(matches!(winner, Team::Radiant | Team::Dire));
                        assert_eq!(stats.slots.len(), 10);
                        match_over_seen = true;
                    }
                    ServerMsg::MatchAborted { .. } => {
                        match_over_seen = true;
                    }
                    _ => {}
                }
                session
                    .as_mut()
                    .expect("MatchStart must precede all other server messages")
                    .ingest(msg, &mut ())
                    .expect("ClientSession::spectator must accept every emitted message");
            }
            ReplayRecord::Orders { orders, .. } => {
                for slot_ord in orders {
                    orders_total += 1;
                    match slot_ord.order {
                        Order::Move { .. } | Order::MoveDirection { .. } => has_move = true,
                        Order::Attack { .. } => has_attack = true,
                        Order::Cast { .. } | Order::Use { .. } => has_cast_or_use = true,
                        Order::Buy { .. } => has_buy = true,
                        Order::Learn { .. }
                        | Order::LearnTalent { .. }
                        | Order::LearnAttributeBonus => has_learn = true,
                        _ => {}
                    }
                }
            }
            ReplayRecord::SeatName { name, .. } => {
                assert!(
                    name.starts_with("Radiant ") || name.starts_with("Dire "),
                    "default seat names must be anonymized, got {name:?}"
                );
            }
            ReplayRecord::Leave { .. } | ReplayRecord::Heard(_) => {}
        }
    }

    assert!(header_seen, "missing ReplayHeader");
    assert!(match_start_seen, "missing MatchStart");
    assert!(match_over_seen, "missing MatchOver/MatchAborted");
    assert!(
        snapshots > 100,
        "expected real match snapshots, got {snapshots}"
    );
    assert!(
        orders_total > 100,
        "expected real orders, got {orders_total}"
    );
    assert!(has_move, "expected Move orders");
    assert!(has_attack, "expected Attack orders");
    assert!(has_cast_or_use, "expected Cast/Use orders");
    assert!(has_buy, "expected Buy orders");
    assert!(has_learn, "expected Learn orders");
    assert!(
        own_team_always_visible,
        "own-team units must always be seen by own team"
    );
    assert!(
        enemy_hero_visible > 0 && enemy_hero_hidden > 0,
        "seen_by must have both visible ({enemy_hero_visible}) and fogged ({enemy_hero_hidden}) enemy hero observations"
    );

    // 2. Verify `ReplayPlayer::load` + `require_current_wire()` plays cleanly to EOF.
    let mut player = ReplayPlayer::load(brp_path).expect("ReplayPlayer::load must succeed");
    player
        .require_current_wire()
        .expect("require_current_wire must succeed");
    for _ in 0..1_000_000 {
        if player.finished() || player.error().is_some() {
            break;
        }
        let _ = player.poll(10_000.0);
    }
    assert!(
        player.error().is_none(),
        "ReplayPlayer reported error: {:?}",
        player.error()
    );
    assert!(player.finished(), "ReplayPlayer did not reach EOF");

    // 3. Verify embedded `bota_replay::meta` trailer matches `meta_of_replay` AND standalone meta.
    let trailer_bytes = bota_replay::trailer::find(&mut BufReader::new(
        File::open(brp_path).expect("open brp for trailer"),
    ))
    .expect("trailer scan must succeed")
    .expect("embedded metadata trailer must be present");
    let decoded_trailer =
        bota_replay::meta::decode(&trailer_bytes).expect("trailer must decode cleanly");
    assert!(
        !decoded_trailer.records.is_empty(),
        "trailer meta must have records"
    );

    let recomputed = meta_of_replay(BufReader::new(File::open(brp_path).expect("open brp")))
        .expect("meta_of_replay must succeed");
    assert!(
        recomputed.is_whole(),
        "replay must be whole (not truncated)"
    );
    assert_eq!(
        trailer_bytes,
        recomputed.bytes(),
        "embedded trailer must match meta_of_replay byte-for-byte"
    );
    if let Some(meta_path) = standalone_meta {
        let standalone = std::fs::read(meta_path).expect("read standalone meta");
        assert_eq!(
            standalone, trailer_bytes,
            "standalone --meta must match embedded trailer byte-for-byte"
        );
    }
}

#[test]
fn truncated_streams_and_size_caps_fail_cleanly() {
    let dir = std::env::temp_dir();
    let out = dir.join(format!("bota-roundtrip-bad-{}.brp", std::process::id()));
    let opts = ConvertOptions {
        max_input_bytes: 16,
        ..ConvertOptions::default()
    };
    // Oversized input file rejected before reading.
    let big_in = dir.join(format!(
        "bota-roundtrip-oversize-{}.dem",
        std::process::id()
    ));
    std::fs::write(&big_in, vec![0u8; 64]).expect("write temp");
    let err = convert_file(&big_in, &out, &opts).expect_err("oversized file must fail");
    assert!(err.to_string().contains("exceeds limit"));
    let _ = std::fs::remove_file(&big_in);

    // Random fuzz bytes never panic.
    let mut state = 0x517c_c1b7_2722_0a95u64;
    for len in [0usize, 1, 4, 16, 64, 512] {
        let mut buf = Vec::with_capacity(len);
        for _ in 0..len {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            buf.push((state >> 56) as u8);
        }
        assert!(convert_reader(Cursor::new(buf), &out, &ConvertOptions::default()).is_err());
    }
    let _ = std::fs::remove_file(&out);
}

#[test]
fn output_path_helper_strips_dem_and_dem_zst_suffixes() {
    let out_dir = Path::new("/tmp/out");
    assert_eq!(
        output_brp_path(Path::new("/a/b/12345.dem.zst"), out_dir),
        PathBuf::from("/tmp/out/12345.brp")
    );
    assert_eq!(
        output_brp_path(Path::new("/a/b/12345.dem"), out_dir),
        PathBuf::from("/tmp/out/12345.brp")
    );
}

/// Real Dota 2 `.dem` / `.dem.zst` end-to-end roundtrip + determinism + parallel batch test.
/// Runs automatically when `BOTA_TEST_DEM_DIR` is set to a directory containing `.dem`/`.dem.zst`
/// replays (converting up to 3 replays and verifying every single tick through `ClientSession`,
/// `ReplayPlayer`, `UnpackedReplay`, and `bota_replay::meta`).
#[test]
fn real_dem_end_to_end_roundtrip_and_determinism() {
    let Ok(dir_str) = std::env::var("BOTA_TEST_DEM_DIR") else {
        return;
    };
    let dem_dir = PathBuf::from(dir_str);
    let mut files = discover_dem_files(&dem_dir).expect("discover dem files");
    files.truncate(3);
    assert!(
        !files.is_empty(),
        "BOTA_TEST_DEM_DIR had no .dem/.dem.zst files"
    );

    let work_dir = std::env::temp_dir().join(format!("bota-dem-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&work_dir).expect("create temp dir");

    // 1. Determinism check on the first replay: two conversions must be byte-for-byte identical.
    let first = &files[0];
    let brp_a = work_dir.join("det_a.brp");
    let meta_a = work_dir.join("det_a.meta");
    let brp_b = work_dir.join("det_b.brp");
    let meta_b = work_dir.join("det_b.meta");

    let opts_a = ConvertOptions {
        meta_path: Some(meta_a.clone()),
        ..ConvertOptions::default()
    };
    let opts_b = ConvertOptions {
        meta_path: Some(meta_b.clone()),
        ..ConvertOptions::default()
    };
    let stats_a = convert_file(first, &brp_a, &opts_a).expect("convert A");
    let stats_b = convert_file(first, &brp_b, &opts_b).expect("convert B");
    assert_eq!(stats_a.snapshots_emitted, stats_b.snapshots_emitted);
    assert_eq!(stats_a.orders_emitted, stats_b.orders_emitted);
    assert_eq!(stats_a.events_emitted, stats_b.events_emitted);
    assert_eq!(
        std::fs::read(&brp_a).expect("read A"),
        std::fs::read(&brp_b).expect("read B"),
        "repeated conversions of the same .dem must produce byte-for-byte identical .brp"
    );
    assert_eq!(
        std::fs::read(&meta_a).expect("read meta A"),
        std::fs::read(&meta_b).expect("read meta B"),
        "repeated conversions must produce byte-for-byte identical .meta"
    );

    // 2. Parallel batch conversion of all selected replays + full roundtrip validation of each.
    let pairs: Vec<(PathBuf, PathBuf)> = files
        .iter()
        .map(|inp| (inp.clone(), output_brp_path(inp, &work_dir)))
        .collect();
    let batch_opts = BatchOptions {
        workers: 2,
        write_meta: true,
        ..BatchOptions::default()
    };
    let report = convert_batch(&pairs, &batch_opts).expect("batch conversion");
    assert_eq!(
        report.succeeded,
        files.len(),
        "all replays must convert cleanly: {report:?}"
    );
    assert_eq!(report.failed, 0);

    for (_, out_brp) in &pairs {
        let out_meta = out_brp.with_extension("meta");
        validate_brp_end_to_end(out_brp, Some(&out_meta));
    }

    let _ = std::fs::remove_dir_all(&work_dir);
}
