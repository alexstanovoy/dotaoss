//! Integration, determinism, corruption, batch, and real-replay roundtrip validation tests
//! verifying converted `.brp` files through `bota_client_core` and `bota_replay`.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bota_brp_from_dem::{
    BatchOptions, ConvertOptions, convert_batch, convert_file, convert_reader, discover_dem_files,
    output_brp_path,
};
use bota_client_core::{
    ClientSession, MatchStatic, ReplayPlayer, SessionOptions, TeamProjector, UnpackedReplay,
    meta_of_replay, project_view_for_team,
};
use bota_proto::{
    EffectId, EntityId, EventKind, Fixed, FrameReader, Order, ReplayRecord, SeenBy, ServerMsg,
    SlotId, SlotOrder, Team, UnitKind, WorldView,
};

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
    let mut rad_proj: Option<TeamProjector> = None;
    let mut dire_proj: Option<TeamProjector> = None;
    let mut prev_team_enemy_level: [BTreeMap<SlotId, u8>; 2] = [BTreeMap::new(), BTreeMap::new()];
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
                        rad_proj = Some(TeamProjector::with_statics(
                            Team::Radiant,
                            Arc::clone(&statics),
                        ));
                        dire_proj = Some(TeamProjector::with_statics(
                            Team::Dire,
                            Arc::clone(&statics),
                        ));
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
                // Validate strict team-perspective FoW views across all 10 seats via stateful
                // `TeamProjector` (zero leaks: cooldowns, mutes, neutral active/mana_cost,
                // Smoke/Blur/Shadow Dance, enemy level frozen in fog, own-only private events).
                let rad_msg = rad_proj
                    .as_mut()
                    .expect("MatchStart must precede all other server messages")
                    .project_msg(&msg);
                let dire_msg = dire_proj
                    .as_mut()
                    .expect("MatchStart must precede all other server messages")
                    .project_msg(&msg);
                for (team_idx, (team, team_msg)) in
                    [(Team::Radiant, &rad_msg), (Team::Dire, &dire_msg)]
                        .into_iter()
                        .enumerate()
                {
                    match team_msg {
                        ServerMsg::Snapshot { view: tv } => {
                            for p in &tv.players {
                                if p.team != team {
                                    let prev_lvl =
                                        prev_team_enemy_level[team_idx].get(&p.slot).copied();
                                    if p.seen_at.is_none()
                                        && let Some(pl) = prev_lvl
                                    {
                                        assert_eq!(
                                            p.level, pl,
                                            "fogged enemy {:?} level leaked {} -> {} at tick {} for {:?}",
                                            p.slot, pl, p.level, tv.tick, team
                                        );
                                    }
                                    prev_team_enemy_level[team_idx].insert(p.slot, p.level);
                                }
                            }
                            for u in &tv.units {
                                if u.team != team {
                                    assert!(
                                        u.abilities.iter().all(|ab| ab.cooldown_left == 0),
                                        "enemy ability cooldown leaked at tick {} for {:?}",
                                        tv.tick,
                                        team
                                    );
                                    assert!(
                                        u.items
                                            .iter()
                                            .flatten()
                                            .chain(&u.town_portal)
                                            .all(|it| it.cooldown_left == 0 && it.mute_left == 0),
                                        "enemy item cooldown or mute_left leaked at tick {} for {:?}",
                                        tv.tick,
                                        team
                                    );
                                    assert_eq!(
                                        u.cast_rates, None,
                                        "enemy cast_rates leaked at tick {}",
                                        tv.tick
                                    );
                                    assert!(
                                        !u.effects.iter().any(|e| matches!(
                                            e.id,
                                            EffectId::SHADOW_DANCE
                                                | EffectId::BLUR_ACTIVE
                                                | EffectId::RUNE_DISGUISE
                                        )),
                                        "TRUESIGHT_IMMUNE/hidden enemy unit leaked at tick {} for {:?}",
                                        tv.tick,
                                        team
                                    );
                                }
                            }
                        }
                        ServerMsg::Events { tick, events } => {
                            if let Some(pv) = prev_view.as_ref() {
                                for ev in events {
                                    if let EventKind::NeutralSlotState {
                                        slot,
                                        ready_at,
                                        active,
                                        mana_cost,
                                    } = ev
                                        && pv.player(*slot).is_some_and(|p| p.team != team)
                                    {
                                        assert!(
                                            *ready_at == 0 && !*active && *mana_cost == 0,
                                            "enemy neutral state leaked (ready_at={ready_at}, active={active}, mana_cost={mana_cost}) at tick {tick} for {team:?}"
                                        );
                                    }
                                    if let EventKind::ItemBought { slot, .. } = ev {
                                        assert!(
                                            pv.player(*slot).is_some_and(|p| p.team == team),
                                            "enemy ItemBought leaked at tick {tick} for {team:?}"
                                        );
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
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

#[test]
fn project_view_for_team_redacts_enemy_cooldowns_mutes_and_private_state() {
    use bota_proto::{
        AbilityId, AbilityView, AggroView, Aim, Angle, Attributes, HeroId, Inflictor, ItemId,
        ItemView, OrderDelayView, PlayerView, StatusFlags, SwingView, TalentView, Talents,
        TetherView, UnitView, Vec2,
    };

    let own_id = EntityId {
        idx: 1,
        generation: 1,
    };
    let enemy_vis_id = EntityId {
        idx: 2,
        generation: 1,
    };
    let enemy_fog_id = EntityId {
        idx: 3,
        generation: 1,
    };
    let make_hero = |id, team, slot, hero, seen_by| UnitView {
        id,
        kind: UnitKind::Hero,
        team,
        pos: Vec2::from_ints(500, 500),
        facing: Angle::default(),
        hp: 600,
        max_hp: 600,
        mana: 300,
        max_mana: 300,
        move_speed: Fixed::from_int(300),
        attack_damage: 50,
        attack_damage_min: 50,
        attack_damage_max: 50,
        hp_regen: Fixed::ZERO,
        mana_regen: Fixed::ZERO,
        attack_range: Fixed::from_int(150),
        attack_time: 1700,
        attack_point: 300,
        attack_speed: 100,
        attack_speed_fraction: 0,
        armor: Fixed::ZERO,
        magic_resist: Fixed::ZERO,
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        collision: Fixed::from_int(24),
        bound: Fixed::from_int(24),
        vision_radius: Fixed::from_int(1800),
        true_sight_radius: Fixed::ZERO,
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: Some(hero),
        owner: Some(slot),
        level: 10,
        abilities: vec![AbilityView {
            id: AbilityId::MEAT_HOOK,
            level: 4,
            max_level: 4,
            cooldown_left: 120,
            mana_cost: 110,
            range: 1300,
            aim: Aim::Point,
            passive: false,
            on: false,
            can_level: false,
            learnable: Some(true),
            charges: 2,
            charge_restore_left: 45,
        }],
        items: vec![Some(ItemView {
            id: ItemId::BLINK_DAGGER,
            charges: None,
            cooldown_left: 90,
            mute_left: 60,
            mode: None,
            mana_cost: 0,
            range: 1200,
            aim: Some(Aim::Point),
            for_sale: false,
            owner: slot,
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
        })],
        effects: Vec::new(),
        town_portal: Some(ItemView {
            id: ItemId::TOWN_PORTAL_SCROLL,
            charges: Some(1),
            cooldown_left: 300,
            mute_left: 30,
            mode: None,
            mana_cost: 75,
            range: 0,
            aim: Some(Aim::Building),
            for_sale: false,
            owner: slot,
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
        }),
        neutral: None,
        cast: None,
        queue: Vec::new(),
        seen_by: Some(seen_by),
        hit_health: None,
        vision_grant: None,
        cast_rates: Some((8000, 10000)),
        gathering: None,
        lit_for: None,
        forced: None,
        channel: None,
        creep_tier: None,
        action_phase: None,
        ability_layout_epoch: 3,
        active_item: None,
    };

    let make_player = |slot, team, hero, unit| PlayerView {
        slot,
        team,
        hero,
        unit: Some(unit),
        level: 10,
        xp: 5000,
        gold: Some(1500),
        stash: Some(vec![None; 6]),
        kit: None,
        kills: 1,
        deaths: 0,
        assists: 0,
        last_hits: 0,
        denies: 0,
        respawn_left: 0,
        creep_score: None,
        seen_at: Some(100),
        backpack: None,
        bought_back_at: None,
        buyback: None,
        upgrades: None,
        scepter_active: Some(true),
        current_net_worth: Some(4000),
        courier_bag: None,
        courier_respawn_left: None,
    };

    let view = WorldView {
        tick: 100,
        viewer: None,
        units: vec![
            make_hero(
                own_id,
                Team::Radiant,
                SlotId(0),
                HeroId::PUDGE,
                SeenBy {
                    radiant: true,
                    dire: true,
                },
            ),
            make_hero(
                enemy_vis_id,
                Team::Dire,
                SlotId(5),
                HeroId::LINA,
                SeenBy {
                    radiant: true,
                    dire: true,
                },
            ),
            make_hero(
                enemy_fog_id,
                Team::Dire,
                SlotId(6),
                HeroId::SLARK,
                SeenBy {
                    radiant: false,
                    dire: true,
                },
            ),
        ],
        players: vec![
            make_player(SlotId(0), Team::Radiant, HeroId::PUDGE, own_id),
            make_player(SlotId(5), Team::Dire, HeroId::LINA, enemy_vis_id),
            make_player(SlotId(6), Team::Dire, HeroId::SLARK, enemy_fog_id),
        ],
        order_delays: vec![
            OrderDelayView {
                slot: SlotId(0),
                ticks: 2,
                settled: None,
            },
            OrderDelayView {
                slot: SlotId(5),
                ticks: 3,
                settled: None,
            },
        ],
        aggro: vec![AggroView {
            unit: enemy_vis_id,
            target: Some(own_id),
            swing: Some(SwingView {
                target: own_id,
                strike_in: 5,
            }),
            hold_left: 0,
            chase_left: 0,
            draw_cooldown: 0,
            returning: false,
            held_for: Some(10),
            chased_for: None,
            draw_wait: Some(20),
        }],
        talents: vec![
            TalentView {
                slot: SlotId(0),
                learned: Talents::default(),
                learnable: Talents::default(),
                attribute_bonus: 0,
                attribute_bonus_learnable: false,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
            TalentView {
                slot: SlotId(5),
                learned: Talents::default(),
                learnable: Talents::default(),
                attribute_bonus: 0,
                attribute_bonus_learnable: false,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
            TalentView {
                slot: SlotId(6),
                learned: Talents::default(),
                learnable: Talents::default(),
                attribute_bonus: 0,
                attribute_bonus_learnable: false,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
        ],
        tethers: vec![TetherView {
            id: EntityId {
                idx: 90,
                generation: 1,
            },
            inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
            viewer: Team::Dire,
            source: Some(enemy_vis_id),
            head: None,
            spans: Vec::new(),
        }],
        ..Default::default()
    };

    let rad = project_view_for_team(&view, Team::Radiant);
    assert_eq!(rad.viewer, Some(Team::Radiant));
    assert!(rad.unit(own_id).is_some());
    assert!(rad.unit(enemy_vis_id).is_some());
    assert!(
        rad.unit(enemy_fog_id).is_none(),
        "fogged enemy must be hidden"
    );

    // Own cooldowns preserved.
    let own = rad.unit(own_id).unwrap();
    assert_eq!(own.abilities[0].cooldown_left, 120);
    assert_eq!(own.items[0].as_ref().unwrap().cooldown_left, 90);
    assert_eq!(own.items[0].as_ref().unwrap().mute_left, 60);

    // Visible enemy cooldowns, mutes, and cast_rates MUST be zeroed/cleared.
    let enemy = rad.unit(enemy_vis_id).unwrap();
    assert_eq!(
        enemy.abilities[0].cooldown_left, 0,
        "enemy ability cooldown must never leak"
    );
    assert_eq!(
        enemy.items[0].as_ref().unwrap().cooldown_left,
        0,
        "enemy item cooldown must never leak"
    );
    assert_eq!(
        enemy.items[0].as_ref().unwrap().mute_left,
        0,
        "enemy item mute_left must never leak"
    );
    assert_eq!(
        enemy.town_portal.as_ref().unwrap().cooldown_left,
        0,
        "enemy TP cooldown must never leak"
    );
    assert_eq!(
        enemy.town_portal.as_ref().unwrap().mute_left,
        0,
        "enemy TP mute_left must never leak"
    );
    assert_eq!(enemy.cast_rates, None, "enemy cast_rates must never leak");
    assert_eq!(
        rad.order_delays.len(),
        1,
        "enemy order_delays must be stripped"
    );
    assert!(rad.tethers.is_empty(), "enemy tethers must be stripped");
    assert!(
        rad.aggro.is_empty(),
        "enemy hero target/swing/draw_wait aggro must be stripped"
    );
    assert_eq!(
        rad.player(SlotId(6)).unwrap().unit,
        None,
        "fogged enemy PlayerView::unit must be None"
    );
    assert!(
        !rad.talents.iter().any(|t| t.slot == SlotId(6)),
        "fogged enemy talents must be hidden"
    );
}

#[test]
fn convert_reader_error_leaves_no_partial_brp_or_meta_file() {
    let dir = std::env::temp_dir().join(format!("bota-atomic-err-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let out = dir.join("should_not_exist.brp");
    let meta = dir.join("should_not_exist.meta");
    let opts = ConvertOptions {
        meta_path: Some(meta.clone()),
        ..ConvertOptions::default()
    };
    // Valid Source 2 header ("PBDEMS2\0" + 8-byte offsets) followed by a corrupted frame varint
    // reaches past `ReplayWriter::open`, exercising atomic cleanup on mid-stream decode failure.
    let mut bad_dem = b"PBDEMS2\0".to_vec();
    bad_dem.extend_from_slice(&[0u8; 8]);
    bad_dem.extend_from_slice(&[0xffu8; 16]);
    let err = convert_reader(Cursor::new(bad_dem), &out, &opts);
    assert!(err.is_err(), "invalid bytes must fail");
    assert!(
        !out.exists(),
        "failed conversion must not leave partial .brp file at {}",
        out.display()
    );
    assert!(
        !meta.exists(),
        "failed conversion must not leave partial .meta file at {}",
        meta.display()
    );
    let _ = std::fs::remove_dir_all(&dir);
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
