//! Integration, determinism, corruption, batch, and real-replay roundtrip validation tests
//! verifying converted `.brp` files through `bota_client_core` and `bota_replay`.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bota_brp_from_dem::{
    BatchOptions, ConvertOptions, convert_batch, convert_file, convert_reader, discover_dem_files,
    output_brp_path,
};
use bota_client_core::{
    ClientSession, MatchStatic, ReplayPlayer, SessionOptions, UnpackedReplay, meta_of_replay,
};
use bota_proto::{
    EntityId, EventKind, Fixed, FrameReader, Order, ReplayRecord, SeenBy, ServerMsg, SlotId,
    SlotOrder, Team, UnitKind, WorldView,
};

/// Projects a spectator `WorldView` into a strict single-team FoW perspective matching
/// `bota_client_core` withholding and `seen_by` rules, stripping fogged enemies/wards/loot/runes/
/// projectiles and all enemy-private economy, ability, and item metadata.
fn project_view_for_team(src: &WorldView, team: Team) -> WorldView {
    let mut v = src.clone();
    v.viewer = Some(team);
    v.units.retain(|u| u.seen_by.is_none_or(|s| s.by(team)));
    let visible_units: BTreeSet<EntityId> = v.units.iter().map(|u| u.id).collect();
    for u in &mut v.units {
        u.seen_by = None;
        u.vision_grant = u.vision_grant.filter(|(side, _)| *side == team);
        u.effects
            .retain(|e| e.caster.is_none_or(|c| visible_units.contains(&c)));
        if u.team != team {
            u.queue.clear();
            u.ability_layout_epoch = 0;
            u.active_item = None;
            u.cast = None;
            for ab in &mut u.abilities {
                ab.learnable = None;
                ab.charges = 0;
                ab.charge_restore_left = 0;
            }
            for it in u.items.iter_mut().flatten().chain(&mut u.town_portal) {
                it.selling = None;
                it.locked = None;
                it.disassembly = None;
                it.rune = None;
            }
            u.effects
                .retain(|e| bota_core::effect_def(e.id).is_none_or(|d| !d.own_side_only));
        }
    }
    v.loot.retain(|l| l.seen_by.is_none_or(|s| s.by(team)));
    let visible_loot: BTreeSet<EntityId> = v.loot.iter().map(|l| l.id).collect();
    for l in &mut v.loot {
        l.seen_by = None;
    }
    v.runes.retain(|r| r.seen_by.is_none_or(|s| s.by(team)));
    for r in &mut v.runes {
        r.seen_by = None;
    }
    v.projectiles
        .retain(|p| p.seen_by.is_none_or(|s| s.by(team)));
    for p in &mut v.projectiles {
        p.seen_by = None;
        if let Some(s) = p.source
            && !visible_units.contains(&s)
        {
            p.source = None;
        }
        if let Some(t) = p.target
            && !visible_units.contains(&t)
            && !(p.inflictor.is_none() && visible_loot.contains(&t))
        {
            p.target = None;
        }
    }
    for pl in &mut v.players {
        if pl.team != team {
            pl.xp = 0;
            pl.creep_score = None;
            pl.gold = None;
            pl.backpack = None;
            pl.buyback = None;
            pl.stash = None;
            pl.kit = None;
            pl.upgrades = None;
            pl.scepter_active = None;
            pl.current_net_worth = None;
            pl.courier_bag = None;
            pl.courier_respawn_left = None;
        }
    }
    v.stock.retain(|s| s.team == team);
    for g in &mut v.glyphs {
        if g.team != team {
            g.ready_after = None;
            g.charges = None;
        }
    }
    let team_slots: BTreeSet<SlotId> = v
        .players
        .iter()
        .filter(|p| p.team == team)
        .map(|p| p.slot)
        .collect();
    for t in &mut v.talents {
        if !team_slots.contains(&t.slot) {
            t.may_learn = None;
            t.may_learn_attribute_bonus = None;
        }
    }
    for l in &mut v.lairs {
        match team {
            Team::Radiant => l.alive_known_by.dire = false,
            Team::Dire => l.alive_known_by.radiant = false,
            Team::Neutral => l.alive_known_by = SeenBy::default(),
        }
    }
    v
}

fn project_msg_for_team(msg: &ServerMsg, team: Team) -> ServerMsg {
    match msg {
        ServerMsg::Snapshot { view } => ServerMsg::Snapshot {
            view: project_view_for_team(view, team),
        },
        ServerMsg::Events { tick, events } => ServerMsg::Events {
            tick: *tick,
            events: events
                .iter()
                .filter(|ev| match ev {
                    EventKind::Scan { team: t, .. } => *t == team,
                    _ => true,
                })
                .cloned()
                .collect(),
        },
        other => other.clone(),
    }
}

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
    let mut seat_sessions: Vec<(Team, ClientSession)> = Vec::new();
    let mut header_seen = false;
    let mut match_start_seen = false;
    let mut match_over_seen = false;
    let mut snapshots = 0u64;
    let mut prev_view: Option<WorldView> = None;
    let mut pending_orders: Option<(u32, Vec<SlotOrder>)> = None;
    let mut orders_total = 0u64;
    let mut has_move = false;
    let mut has_attack = false;
    let mut has_cast_or_use = false;
    let mut has_buy = false;
    let mut has_learn = false;
    let mut learn_total = 0u64;
    let mut learn_learnable_true = 0u64;
    let mut learn_immediate_levelup = 0u64;
    let mut learn_talent_total = 0u64;
    let mut learn_talent_eligible = 0u64;
    let mut buy_gold_dropped = 0u64;
    let mut hero_as_non_default = 0u64;
    let mut hero_mr_non_default = 0u64;
    let mut courier_with_abilities = 0u64;
    let mut pool_with_next_in = 0u64;
    let mut teleports_seen = 0u64;
    let mut teleported_events = 0u64;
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
                        for pick in &info.picks {
                            let seat_sess = ClientSession::seat(
                                Arc::clone(&statics),
                                pick.slot,
                                Some(pick.hero),
                                SessionOptions::default(),
                            )
                            .expect("ClientSession::seat must accept every roster seat");
                            seat_sessions.push((pick.team, seat_sess));
                        }
                        session =
                            Some(ClientSession::spectator(statics, SessionOptions::default()));
                        match_start_seen = true;
                        continue;
                    }
                    ServerMsg::Events { events, .. } => {
                        for ev in events {
                            if matches!(ev, EventKind::Teleported { .. }) {
                                teleported_events += 1;
                            }
                        }
                    }
                    ServerMsg::Snapshot { view } => {
                        snapshots += 1;
                        assert!(view.viewer.is_none(), "replay snapshots must be fogless");

                        // Smooth clock continuity: no pregame or midgame tick jump > 100 ticks.
                        if let Some(prev) = prev_view.as_ref() {
                            assert!(
                                view.tick.saturating_sub(prev.tick) <= 100,
                                "unexpected tick jump {} -> {}",
                                prev.tick,
                                view.tick
                            );
                        }

                        // Order-to-frame causality check: `Orders { tick: T }` sits right before
                        // `Snapshot[T]` and takes effect between `Snapshot[T-1]` and `Snapshot[T]`.
                        if let Some((ord_tick, ords)) = pending_orders.take() {
                            assert_eq!(ord_tick, view.tick, "Orders tick must match Snapshot tick");
                            if let Some(prev) = prev_view.as_ref() {
                                for rec in &ords {
                                    let actor_id = rec
                                        .unit
                                        .or_else(|| prev.player(rec.slot).and_then(|p| p.unit));
                                    match rec.order {
                                        Order::Learn { slot } => {
                                            learn_total += 1;
                                            if let Some(uid) = actor_id
                                                && let Some(prev_u) = prev.unit(uid)
                                                && let Some(prev_ab) =
                                                    prev_u.abilities.get(usize::from(slot.0))
                                            {
                                                if prev_ab.learnable == Some(true) {
                                                    learn_learnable_true += 1;
                                                }
                                                if view
                                                    .unit(uid)
                                                    .and_then(|u| {
                                                        u.abilities.get(usize::from(slot.0))
                                                    })
                                                    .is_some_and(|a| a.level > prev_ab.level)
                                                {
                                                    learn_immediate_levelup += 1;
                                                }
                                            }
                                        }
                                        Order::LearnTalent { talent } => {
                                            learn_talent_total += 1;
                                            if prev
                                                .talents
                                                .iter()
                                                .find(|t| t.slot == rec.slot)
                                                .and_then(|t| t.may_learn)
                                                .is_some_and(|m| m.has(talent))
                                            {
                                                learn_talent_eligible += 1;
                                            }
                                        }
                                        Order::Buy { .. } => {
                                            let prev_gold =
                                                prev.player(rec.slot).and_then(|p| p.gold);
                                            let curr_gold =
                                                view.player(rec.slot).and_then(|p| p.gold);
                                            if let (Some(pg), Some(cg)) = (prev_gold, curr_gold)
                                                && cg < pg
                                            {
                                                buy_gold_dropped += 1;
                                            }
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }

                        teleports_seen += view.teleports.len() as u64;
                        for pool in &view.pools {
                            if pool.next_in.is_some() {
                                pool_with_next_in += 1;
                            }
                        }
                        for u in &view.units {
                            let seen = u.seen_by.expect("every replay unit must carry seen_by");
                            if matches!(u.team, Team::Radiant | Team::Dire) && !seen.by(u.team) {
                                own_team_always_visible = false;
                            }
                            if u.kind == UnitKind::Hero
                                && matches!(u.team, Team::Radiant | Team::Dire)
                            {
                                if u.attack_speed != 100 {
                                    hero_as_non_default += 1;
                                }
                                if u.magic_resist != Fixed::from_ratio(1, 4) {
                                    hero_mr_non_default += 1;
                                }
                                if seen.by(u.team.enemy()) {
                                    enemy_hero_visible += 1;
                                } else {
                                    enemy_hero_hidden += 1;
                                }
                            }
                            if u.kind == UnitKind::Courier && !u.abilities.is_empty() {
                                courier_with_abilities += 1;
                            }
                        }
                        prev_view = Some(view.clone());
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
                // Validate strict team-perspective FoW views across all 10 seats (zero leaks).
                let rad_msg = project_msg_for_team(&msg, Team::Radiant);
                let dire_msg = project_msg_for_team(&msg, Team::Dire);
                for (team, seat_sess) in &mut seat_sessions {
                    let team_msg = if *team == Team::Radiant {
                        rad_msg.clone()
                    } else {
                        dire_msg.clone()
                    };
                    seat_sess
                        .ingest(team_msg, &mut ())
                        .expect("ClientSession::seat must accept FoW-filtered perspective view");
                }
                session
                    .as_mut()
                    .expect("MatchStart must precede all other server messages")
                    .ingest(msg, &mut ())
                    .expect("ClientSession::spectator must accept every emitted message");
            }
            ReplayRecord::Orders { tick, orders } => {
                for slot_ord in &orders {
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
                pending_orders = Some((tick, orders));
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
        learn_total > 0 && learn_immediate_levelup > 0,
        "Order::Learn must cause level increases on Snapshot[T]"
    );
    assert!(
        learn_learnable_true * 100 >= learn_total * 95,
        "expected >=95% of human Order::Learn to have learnable=true ({learn_learnable_true}/{learn_total})"
    );
    assert!(
        learn_talent_total > 0 && learn_talent_eligible * 100 >= learn_talent_total * 95,
        "expected synthesized Order::LearnTalent with may_learn=true ({learn_talent_eligible}/{learn_talent_total})"
    );
    assert!(
        buy_gold_dropped > 0,
        "Order::Buy must cause gold deduction on Snapshot[T]"
    );
    assert!(
        hero_as_non_default > 0 && hero_mr_non_default > 0,
        "derived hero combat stats must vary beyond static base values"
    );
    assert!(
        courier_with_abilities > 0,
        "couriers must populate aligned COURIER_ABILITIES"
    );
    assert!(
        pool_with_next_in > 0,
        "Lotus pools must populate next_in growth timers"
    );
    assert!(
        teleports_seen > 0 && teleported_events > 0,
        "active teleports and Teleported events must be projected"
    );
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
    for file_rep in &report.files {
        if let Some(st) = file_rep.stats.as_ref() {
            assert_eq!(
                st.items_unmapped, 0,
                "every carried item must map cleanly: {:?}",
                file_rep.input
            );
            assert!(
                st.unmapped_unit_classes.is_empty(),
                "no unexpected unit classes: {:?}",
                st.unmapped_unit_classes
            );
        }
    }

    for (_, out_brp) in &pairs {
        let out_meta = out_brp.with_extension("meta");
        validate_brp_end_to_end(out_brp, Some(&out_meta));
    }

    let _ = std::fs::remove_dir_all(&work_dir);
}
