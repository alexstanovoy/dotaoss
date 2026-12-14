//! Integration, determinism, corruption, batch, and real-replay roundtrip validation tests
//! verifying converted `.drp` files through `dotaoss_client` and `dotaoss_replay`.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dotaoss_client::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_dem_convert::{
    BatchOptions, ConvertOptions, ConvertStats, convert_batch, convert_file, convert_reader,
    discover_dem_files, output_drp_path,
};
use dotaoss_proto::{
    EffectId, EntityId, EventKind, Fixed, FrameReader, Order, ReplayRecord, SeenBy, ServerMsg,
    SlotId, SlotOrder, StatusFlags, Team, UnitKind, WorldView,
};

use dotaoss_replay::match_info::MatchGeometry;
use dotaoss_replay::project::{TeamProjector, project_view_for_team};
use dotaoss_replay::reader::{ReplayPlayer, UnpackedReplay, meta_of_replay};

/// Projects a fogless snapshot through an existing projector.
fn projected_snapshot(projector: &mut TeamProjector, view: &WorldView) -> WorldView {
    let record = ReplayRecord::Msg(ServerMsg::Snapshot { view: view.clone() });
    match projector.project_record(&record) {
        Some(ServerMsg::Snapshot { view }) => view,
        other => panic!("a snapshot projects to a snapshot, got {other:?}"),
    }
}

/// Validates a converted `.drp` file end-to-end against every `DotaOSS` consumer:
/// 1. `UnpackedReplay` (pure-Rust `ruzstd` decompression) + `FrameReader` framing
/// 2. Snapshot and event validation in the full and team spectator sessions and every seat
/// 3. `ReplayPlayer::load` + `require_current_wire()` playback to completion
/// 4. `dotaoss_replay::trailer::find` + `dotaoss_replay::meta::decode` + `meta_of_replay` agreement
/// 5. Honest per-team `seen_by` visibility (neither trivially all-true nor all-false)
/// 6. Non-empty real player orders (`ReplayRecord::Orders`)
fn validate_drp_end_to_end(drp_path: &Path, standalone_meta: Option<&Path>) {
    let mut decoded = UnpackedReplay::new(File::open(drp_path).expect("open drp"));
    let mut reader = FrameReader::new();
    let mut chunk = vec![0; 64 * 1024];

    let mut session: Option<ClientSession> = None;
    let mut team_spectators: Option<[ClientSession; 2]> = None;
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
    let mut pending_facts = None;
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
    let mut coverage = BTreeMap::<String, u64>::new();
    let mut count = |key: &str, present: bool| {
        if present {
            *coverage.entry(key.to_owned()).or_default() += 1;
        }
    };

    let mut join = dotaoss_replay::keyframes::JoinSkip::default();
    let mut keyframes = 0usize;
    loop {
        let Some(record) = reader
            .next_message::<ReplayRecord>()
            .expect("decode ReplayRecord")
        else {
            let count = decoded.read(&mut chunk).expect("decompress replay");
            if count == 0 {
                assert!(reader.is_empty(), "truncated replay frame");
                break;
            }
            reader.push(&chunk[..count]);
            continue;
        };
        keyframes += usize::from(matches!(record, ReplayRecord::Keyframe { .. }));
        if !join.admits(&record) {
            continue;
        }
        let record = match record {
            ReplayRecord::Heard(heard) => ReplayRecord::Msg(ServerMsg::Heard(heard)),
            other => other,
        };
        if let Some(tick) = pending_facts.take() {
            assert!(
                matches!(
                    &record,
                    ReplayRecord::Msg(ServerMsg::Snapshot { view }) if view.tick == tick
                ),
                "side facts for {tick} must immediately precede their snapshot"
            );
        }
        match record {
            ReplayRecord::Header(hdr) => {
                assert!(!header_seen, "Header must appear exactly once");
                assert_eq!(hdr.magic, dotaoss_proto::ReplayHeader::MAGIC);
                assert_eq!(hdr.wire_fingerprint, dotaoss_core::WIRE_FINGERPRINT);
                header_seen = true;
            }
            ReplayRecord::Msg(ref msg) => {
                match msg {
                    ServerMsg::MatchStart { info } => {
                        assert_eq!(info.map, dotaoss_core::DOTA_ID);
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
                            Arc::clone(statics.geometry()),
                        ));
                        dire_proj = Some(TeamProjector::with_statics(
                            Team::Dire,
                            Arc::clone(statics.geometry()),
                        ));
                        team_spectators = Some(std::array::from_fn(|_| {
                            ClientSession::spectator(
                                Arc::clone(&statics),
                                SessionOptions::default(),
                            )
                        }));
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
                                            let observed = |world: &WorldView| {
                                                let player = world.player(rec.slot)?;
                                                let abilities = actor_id
                                                    .and_then(|id| {
                                                        world
                                                            .unit(id)
                                                            .map(|unit| unit.abilities.as_slice())
                                                    })
                                                    .or_else(|| {
                                                        (actor_id == player.unit)
                                                            .then(|| {
                                                                player.kit.as_ref().map(|kit| {
                                                                    kit.abilities.as_slice()
                                                                })
                                                            })
                                                            .flatten()
                                                    })?;
                                                abilities.get(usize::from(slot.0)).copied()
                                            };
                                            if let Some(before) = observed(prev) {
                                                if before.learnable == Some(true) {
                                                    learn_learnable_true += 1;
                                                }
                                                if observed(view)
                                                    .is_some_and(|after| after.level > before.level)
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
                        count(
                            "day_override",
                            view.time_of_day_override
                                == Some(dotaoss_proto::TimeOfDayOverride::Day),
                        );
                        count(
                            "night_override",
                            view.time_of_day_override
                                == Some(dotaoss_proto::TimeOfDayOverride::Night),
                        );
                        for player in &view.players {
                            count("reliable_gold", player.reliable_gold.is_some());
                            count("abandoned", player.abandoned);
                            count(
                                "fallen_neutral",
                                player.kit.as_ref().is_some_and(|kit| kit.neutral.is_some()),
                            );
                        }
                        for u in &view.units {
                            match u.kind {
                                UnitKind::WardSentry => count("ward_sentry", true),
                                UnitKind::WardCombat => count("ward_combat", true),
                                UnitKind::CreepHero => count("creep_hero", true),
                                UnitKind::Summon => count("summon", true),
                                _ => {}
                            }
                            count(
                                "vision_radius",
                                u.vision_radius.is_some_and(|radius| radius > Fixed::ZERO),
                            );
                            count(
                                "true_sight_radius",
                                u.true_sight_radius
                                    .is_some_and(|radius| radius > Fixed::ZERO),
                            );
                            count(
                                "shared_control",
                                u.controllable_by.is_some_and(|mask| mask.count_ones() > 1),
                            );
                            count("controllable_by", u.controllable_by.is_some());
                            count("neutral_equipment", u.neutral.is_some());
                            count(
                                "neutral_unenchanted",
                                u.neutral.is_some_and(|slot| slot.enchantment.is_none()),
                            );
                            count(
                                "neutral_cooldown",
                                u.neutral.is_some_and(|slot| slot.cooldown_left > 0),
                            );
                            count("neutral_active", u.neutral.is_some_and(|slot| slot.active));
                            count(
                                "illusion",
                                u.effects
                                    .iter()
                                    .any(|effect| effect.id == EffectId::ILLUSION),
                            );
                            count(
                                "bottle_timer",
                                u.items.iter().flatten().any(|item| {
                                    item.rune.is_some_and(|rune| rune.ticks_left.is_some())
                                }),
                            );
                            count(
                                "ability_rank_cost_and_range",
                                u.abilities.iter().any(|ability| {
                                    ability.level.is_some()
                                        && ability.mana_cost.is_some()
                                        && ability.range.is_some()
                                }),
                            );
                            let extra = u.statuses.bits >> 16;
                            if extra != 0 {
                                for (offset, flag) in [
                                    "muted",
                                    "hexed",
                                    "broken",
                                    "taunted",
                                    "leashed",
                                    "ethereal",
                                    "debuff_immune",
                                    "phased",
                                    "flying_movement",
                                    "flying_vision",
                                    "untargetable",
                                    "out_of_game",
                                    "truesight_immune",
                                ]
                                .iter()
                                .enumerate()
                                {
                                    count(flag, extra & (1 << offset) != 0);
                                }
                            }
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
                    .project_record(&record);
                let dire_msg = dire_proj
                    .as_mut()
                    .expect("MatchStart must precede all other server messages")
                    .project_record(&record);
                for (team_idx, (team, team_msg)) in
                    [(Team::Radiant, &rad_msg), (Team::Dire, &dire_msg)]
                        .into_iter()
                        .enumerate()
                {
                    let Some(team_msg) = team_msg else { continue };
                    match team_msg {
                        ServerMsg::Snapshot { view: tv } => {
                            assert!(tv.talents.iter().all(|talent| {
                                tv.player(talent.slot)
                                    .is_some_and(|player| player.team == team)
                            }));
                            count("projected_team_snapshots", true);
                            for p in &tv.players {
                                if p.team != team {
                                    assert_eq!(p.reliable_gold, None);
                                    let prev_lvl =
                                        prev_team_enemy_level[team_idx].get(&p.slot).copied();
                                    if p.seen_at != Some(tv.tick)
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
                                    assert_eq!(
                                        (u.vision_radius, u.true_sight_radius, u.controllable_by),
                                        (None, None, None)
                                    );
                                    assert_eq!(u.statuses.bits & StatusFlags::PRIVATE, 0);
                                    assert!(u.neutral.is_none_or(|slot| slot.cooldown_left == 0
                                        && slot.mana_cost.is_none()
                                        && !slot.active));
                                    assert!(u.abilities.iter().all(
                                        |ability| ability.level.is_none()
                                            && ability.mana_cost.is_none()
                                            && ability.range.is_none()
                                            && (!ability.on
                                                || dotaoss_core::is_public_ability_toggle(
                                                    ability.id
                                                ))
                                    ));
                                    assert!(u.items.iter().flatten().chain(&u.town_portal).all(
                                        |item| {
                                            item.rune.is_none_or(|rune| rune.ticks_left.is_none())
                                        }
                                    ));
                                    count("checked_enemy_neutral", u.neutral.is_some());
                                    count(
                                        "checked_enemy_bottle",
                                        u.items.iter().flatten().any(|item| item.rune.is_some()),
                                    );
                                    count("checked_enemy_ability", !u.abilities.is_empty());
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
                            for skipped in &tv.skipped_ticks {
                                assert_own_crafting_events(tv, team, &skipped.events);
                            }
                        }
                        ServerMsg::Events { tick, events } => {
                            if let Some(pv) = prev_view.as_ref() {
                                assert_own_crafting_events(pv, team, events);
                                for ev in events {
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
                    team_spectators
                        .as_mut()
                        .expect("spectator sessions started")[team_idx]
                        .ingest(team_msg.clone(), &mut ())
                        .expect("a team spectator must accept the projected stream");
                }
                for (team, seat_sess) in &mut seat_sessions {
                    let team_msg = if *team == Team::Radiant {
                        rad_msg.clone()
                    } else {
                        dire_msg.clone()
                    };
                    if let Some(team_msg) = team_msg {
                        seat_sess.ingest(team_msg, &mut ()).expect(
                            "ClientSession::seat must accept FoW-filtered perspective view",
                        );
                    }
                }
                session
                    .as_mut()
                    .expect("MatchStart must precede all other server messages")
                    .ingest(msg.clone(), &mut ())
                    .expect("ClientSession::spectator must accept every emitted message");
            }
            ReplayRecord::Orders { tick, orders } => {
                for slot_ord in &orders {
                    orders_total += 1;
                    match slot_ord.order {
                        Order::Move { .. } | Order::MoveDirection { .. } => has_move = true,
                        Order::Attack { .. } => has_attack = true,
                        Order::Patrol { .. } => count("patrol", true),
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
            ReplayRecord::Leave { .. }
            | ReplayRecord::Heard(_)
            | ReplayRecord::Camera { .. }
            | ReplayRecord::Keyframe { .. } => {}
            ReplayRecord::SideFacts(ref facts) => {
                assert!(!facts.is_empty());
                pending_facts = Some(facts.tick);
                for projector in [&mut rad_proj, &mut dire_proj] {
                    assert!(
                        projector
                            .as_mut()
                            .expect("side facts follow MatchStart")
                            .project_record(&record)
                            .is_none()
                    );
                }
            }
        }
    }

    assert!(header_seen, "missing ReplayHeader");
    // An 18-minute match is cut into a frame of records every 30 game seconds.
    assert!(
        keyframes > 30,
        "a full match carries its keyframes, got {keyframes}"
    );
    assert!(match_start_seen, "missing MatchStart");
    assert!(match_over_seen, "missing MatchOver/MatchAborted");
    assert!(
        pending_facts.is_none(),
        "side facts must precede their snapshot"
    );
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
        learn_talent_eligible * 100 >= learn_talent_total * 95,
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
    let mut player = ReplayPlayer::load(drp_path).expect("ReplayPlayer::load must succeed");
    player
        .require_current_wire()
        .expect("require_current_wire must succeed");
    for _ in 0..1_000_000 {
        if player.finished() || player.error().is_some() {
            break;
        }
        player.read_messages_through(u32::MAX);
    }
    assert!(
        player.error().is_none(),
        "ReplayPlayer reported error: {:?}",
        player.error()
    );
    assert!(player.finished(), "ReplayPlayer did not reach EOF");
    eprintln!(
        "wire audit {:?} snapshots={snapshots} seat_sessions={} spectator_sessions={} coverage={coverage:?}",
        drp_path.file_name().unwrap(),
        seat_sessions.len(),
        1 + team_spectators.expect("two team spectators").len()
    );

    // 3. Verify embedded `dotaoss_replay::meta` trailer matches `meta_of_replay` AND standalone meta.
    let trailer_bytes = dotaoss_replay::trailer::find(&mut BufReader::new(
        File::open(drp_path).expect("open drp for trailer"),
    ))
    .expect("trailer scan must succeed")
    .expect("embedded metadata trailer must be present");
    let decoded_trailer =
        dotaoss_replay::meta::decode(&trailer_bytes).expect("trailer must decode cleanly");
    assert!(
        !decoded_trailer.records.is_empty(),
        "trailer meta must have records"
    );
    assert_eq!(
        decoded_trailer.origin,
        dotaoss_replay::meta::Origin::DotaDem,
        "converted .drp embedded trailer must report Origin::DotaDem"
    );
    assert_eq!(
        dotaoss_replay::reader::replay_origin(&mut BufReader::new(
            File::open(drp_path).expect("open drp for provenance"),
        ))
        .expect("O(1) provenance read must succeed"),
        dotaoss_replay::meta::Origin::DotaDem,
        "dotaoss_replay::reader::replay_origin must report Origin::DotaDem for converted .drp"
    );

    let recomputed = meta_of_replay(BufReader::new(File::open(drp_path).expect("open drp")))
        .expect("meta_of_replay must succeed");
    assert!(
        recomputed.is_whole(),
        "replay must be whole (not truncated)"
    );
    let decoded_recomputed =
        dotaoss_replay::meta::decode(recomputed.bytes()).expect("recomputed meta must decode");
    assert_eq!(
        decoded_recomputed.origin,
        dotaoss_replay::meta::Origin::LiveServer,
        "stream-only meta_of_replay defaults to Origin::LiveServer"
    );
    let strip_origin = |records: &[dotaoss_replay::meta::MetaRecord]| -> Vec<_> {
        records
            .iter()
            .filter(|r| !matches!(r, dotaoss_replay::meta::MetaRecord::Origin(_)))
            .cloned()
            .collect()
    };
    assert_eq!(
        decoded_trailer.header, decoded_recomputed.header,
        "embedded trailer header must match meta_of_replay"
    );
    assert_eq!(
        strip_origin(&decoded_trailer.records),
        strip_origin(&decoded_recomputed.records),
        "embedded trailer must match meta_of_replay on every match-fact record"
    );
    if let Some(meta_path) = standalone_meta {
        let standalone = std::fs::read(meta_path).expect("read standalone meta");
        assert_eq!(
            standalone, trailer_bytes,
            "standalone --meta must match embedded trailer byte-for-byte"
        );
    }
}

fn assert_own_crafting_events(view: &WorldView, team: Team, events: &[EventKind]) {
    for event in events {
        if let EventKind::NeutralCrafting(crafting) = event {
            assert!(
                view.player(crafting.slot)
                    .is_some_and(|player| player.team == team)
            );
        }
    }
}

#[test]
fn truncated_streams_and_size_caps_fail_cleanly() {
    let dir = std::env::temp_dir();
    let out = dir.join(format!("dotaoss-roundtrip-bad-{}.drp", std::process::id()));
    let opts = ConvertOptions {
        max_input_bytes: 16,
        ..ConvertOptions::default()
    };
    // Oversized input file rejected before reading.
    let big_in = dir.join(format!(
        "dotaoss-roundtrip-oversize-{}.dem",
        std::process::id()
    ));
    std::fs::write(&big_in, vec![0u8; 64]).expect("write temp");
    let err = convert_file(&big_in, &out, &opts).expect_err("oversized file must fail");
    assert!(err.to_string().contains("exceeds limit"));
    std::fs::remove_file(&big_in).expect("remove temp input");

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
    if let Err(err) = std::fs::remove_file(&out) {
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound, "{err}");
    }
}

#[test]
fn output_path_helper_strips_dem_and_dem_zst_suffixes() {
    let out_dir = Path::new("/tmp/out");
    assert_eq!(
        output_drp_path(Path::new("/a/b/12345.dem.zst"), out_dir),
        PathBuf::from("/tmp/out/12345.drp")
    );
    assert_eq!(
        output_drp_path(Path::new("/a/b/12345.dem"), out_dir),
        PathBuf::from("/tmp/out/12345.drp")
    );
}

#[test]
fn project_view_for_team_redacts_enemy_cooldowns_mutes_and_private_state() {
    use dotaoss_proto::{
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
        activity: Default::default(),
        objective_ready: None,
        deny: None,
        model_team_override: None,
        barriers: Vec::new(),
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
        vision_radius: Some(Fixed::from_int(1800)),
        true_sight_radius: Some(Fixed::ZERO),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: Some(hero),
        owner: Some(slot),
        level: 10,
        abilities: vec![AbilityView {
            alternate_action: None,
            enabled: None,
            visible: true,
            id: AbilityId::MEAT_HOOK,
            level: Some(4),
            max_level: 4,
            cooldown_left: 120,
            mana_cost: Some(110),
            range: Some(1300),
            aim: Aim::Point,
            passive: false,
            on: false,
            learnable: Some(true),
            charges: 2,
            charge_restore_left: 45,
            courier_role: None,
        }],
        items: vec![Some(ItemView {
            alternate_action: None,
            id: ItemId::BLINK_DAGGER,
            charges: None,
            cooldown_left: 90,
            mute_left: 60,
            mode: None,
            mana_cost: 0,
            range: 1200,
            aim: Some(Aim::Point),
            owner: slot,
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        })],
        effects: Vec::new(),
        town_portal: Some(ItemView {
            alternate_action: None,
            id: ItemId::TOWN_PORTAL_SCROLL,
            charges: Some(1),
            cooldown_left: 300,
            mute_left: 30,
            mode: None,
            mana_cost: 75,
            range: 0,
            aim: Some(Aim::Building),
            owner: slot,
            selling: Some(false),
            dispenser: None,
            locked: Some(false),
            disassembly: None,
            rune: None,
            expires_in: None,
            level: 1,
            sell_price: None,
        }),
        neutral_creep: None,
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
        controllable_by: None,
        is_illusion: false,
        neutral: None,
        control_host: None,
        template: None,
        summoned_by: None,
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
        reliable_gold: None,
        abandoned: false,
        death_cost: None,
        death_time: None,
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
            returning: false,
            held_for: Some(10),
            draw_wait: Some(20),
            engaged: true,
            aggressive: false,
            chasing: false,
        }],
        talents: vec![
            TalentView {
                slot: SlotId(0),
                learned: Talents::default(),
                attribute_bonus: 0,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
            TalentView {
                slot: SlotId(5),
                learned: Talents::default(),
                attribute_bonus: 0,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
            TalentView {
                slot: SlotId(6),
                learned: Talents::default(),
                attribute_bonus: 0,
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

    let rad = project_view_for_team(&view, Team::Radiant, None);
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
    // The enemy hero swings at a unit of Radiant: it is told whom, not the windup nor the wait.
    let [foe] = rad.aggro.as_slice() else {
        panic!("one aggro entry, the enemy hero's: {:?}", rad.aggro);
    };
    assert_eq!(foe.unit, enemy_vis_id);
    assert_eq!(foe.target, Some(own_id), "enemy hero swung target is told");
    assert_eq!(foe.swing, None, "enemy hero swing must be stripped");
    assert_eq!(foe.draw_wait, None, "enemy hero draw_wait must be stripped");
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
fn convert_reader_error_leaves_no_partial_drp_or_meta_file() {
    let dir = std::env::temp_dir().join(format!("dotaoss-atomic-err-{}", std::process::id()));
    if let Err(err) = std::fs::remove_dir_all(&dir) {
        assert_eq!(err.kind(), std::io::ErrorKind::NotFound, "{err}");
    }
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let out = dir.join("should_not_exist.drp");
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
        "failed conversion must not leave partial .drp file at {}",
        out.display()
    );
    assert!(
        !meta.exists(),
        "failed conversion must not leave partial .meta file at {}",
        meta.display()
    );
    std::fs::remove_dir_all(&dir).expect("remove temp dir");
}

struct AuditDirectory(PathBuf);

impl Drop for AuditDirectory {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir_all(&self.0)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("failed to remove temp dir {}: {err}", self.0.display());
        }
    }
}

fn sha256(path: &Path) -> String {
    use sha2::{Digest, Sha256};
    let mut file = File::open(path).expect("open for SHA-256");
    let mut digest = Sha256::new();
    let mut buffer = [0; 16 * 1024];
    loop {
        let read = file.read(&mut buffer).expect("hash file");
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn round_four_witness(match_id: &str, test: &str) -> Option<(AuditDirectory, ReplayPlayer)> {
    let (work, output, _) = convert_round_four_witness(match_id, test)?;
    let playback = ReplayPlayer::load(&output).expect("load replay witness");
    Some((work, playback))
}

fn convert_round_four_witness(
    match_id: &str,
    test: &str,
) -> Option<(AuditDirectory, PathBuf, ConvertStats)> {
    let input_dir = std::env::var_os("DOTAOSS_TEST_DEM_DIR")?;
    let input = discover_dem_files(Path::new(&input_dir))
        .expect("discover replay witnesses")
        .into_iter()
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(match_id)
        })?;
    let work =
        AuditDirectory(std::env::temp_dir().join(format!("dotaoss-{test}-{}", std::process::id())));
    std::fs::create_dir_all(&work.0).expect("create replay test directory");
    let output = work.0.join("witness.drp");
    let stats =
        convert_file(&input, &output, &ConvertOptions::default()).expect("convert replay witness");
    Some((work, output, stats))
}

/// The witness's source holds 1948 `MOVE_TO_TARGET` orders: 33 right-clicks on a shop and 3 on the
/// neutral item stash among them, which name entities that are no units.
#[test]
fn real_move_orders_aimed_at_shops_and_the_stash_are_all_converted() {
    let Some((_work, _, stats)) = convert_round_four_witness("9106665986", "move-to-shop") else {
        return;
    };
    assert_eq!(
        stats.orders.unmapped_by_reason.get("MOVE_TO_TARGET"),
        None,
        "{:?}",
        stats.orders.unmapped_by_reason
    );
    assert_eq!(stats.orders.mapped_by_opcode["MOVE_TO_TARGET"], 1948);
}

/// Source ejected one stash item to the Dire base on the order's tick while
/// the hero was on the other side of the map.
#[test]
fn real_stash_eject_is_mapped_in_the_replay() {
    let Some((_work, _, stats)) = convert_round_four_witness("9106545984", "stash-eject") else {
        return;
    };
    assert_eq!(
        stats.orders.mapped_by_opcode.get("EJECT_ITEM_FROM_STASH"),
        Some(&1)
    );
    assert_eq!(
        stats.orders.unmapped_by_reason.get("EJECT_ITEM_FROM_STASH"),
        None
    );
}

/// Mars owns Dauntless from the first minute as a permanent passive; the server wears
/// `MARS_DAUNTLESS` only while enemy heroes outnumber him, which the replay records as a separate
/// timed modifier.
#[test]
fn real_dauntless_shows_only_while_enemy_heroes_outnumber_mars() {
    use dotaoss_proto::HeroId;

    let Some((_work, mut playback)) = round_four_witness("9106974425", "dauntless") else {
        return;
    };
    let (mut alive, mut shown) = (0u32, 0u32);
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            let ServerMsg::Snapshot { view } = msg else {
                continue;
            };
            for mars in view
                .units
                .iter()
                .filter(|unit| unit.hero == Some(HeroId::MARS) && unit.hp > 0)
            {
                alive += 1;
                shown += u32::from(
                    mars.effects
                        .iter()
                        .any(|effect| effect.id == EffectId::MARS_DAUNTLESS),
                );
            }
        }
    }
    assert!(alive > 0, "the recorded match has a living Mars");
    assert!(shown > 0, "Dauntless is shown while Mars is outnumbered");
    assert!(
        shown < alive,
        "Dauntless was shown in {shown} of {alive} snapshots: the passive alone must not show it"
    );
}

#[test]
fn real_round_two_lens_extends_shadow_demons_disruption_range() {
    use dotaoss_proto::{AbilityId, HeroId, ItemId};

    let Some((_work, mut playback)) = round_four_witness("9106031971", "lens-cast-range") else {
        return;
    };
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            let ServerMsg::Snapshot { view } = msg else {
                continue;
            };
            if let Some(ability) = view.units.iter().find_map(|unit| {
                (unit.hero == Some(HeroId::SHADOW_DEMON)
                    && unit
                        .items
                        .iter()
                        .take(6)
                        .flatten()
                        .any(|item| item.id == ItemId::AETHER_LENS && item.mute_left == 0))
                .then(|| {
                    unit.abilities.iter().find(|ability| {
                        ability.id == AbilityId::DISRUPTION && ability.level == Some(4)
                    })
                })
                .flatten()
            }) {
                assert_eq!(
                    ability.range,
                    Some(875),
                    "Aether Lens adds 200u to Disruption"
                );
                return;
            }
        }
    }
    panic!("the recorded Shadow Demon never equipped Aether Lens");
}

#[test]
fn real_round_two_spirit_bear_uses_stats_from_its_own_inventory() {
    use dotaoss_proto::ItemId;

    let Some((_work, mut playback)) = round_four_witness("9106063256", "spirit-bear-stats") else {
        return;
    };
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            let ServerMsg::Snapshot { view } = msg else {
                continue;
            };
            if let Some(bear) = view.units.iter().find(|unit| {
                unit.kind == UnitKind::CreepHero
                    && unit
                        .items
                        .iter()
                        .take(6)
                        .flatten()
                        .filter(|item| item.id == ItemId::IRON_BRANCH && item.mute_left == 0)
                        .count()
                        >= 3
            }) {
                assert!(
                    bear.armor > Fixed::from_int(-1),
                    "branches add agility armor"
                );
                return;
            }
        }
    }
    panic!("the recorded Bear never equipped its three Iron Branches");
}

#[test]
fn real_round_two_hoodwink_acorn_tree_is_distinct_from_an_ordinary_tree() {
    let Some((_work, mut playback)) = round_four_witness("9105837589", "acorn-tree") else {
        return;
    };
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            if let ServerMsg::Snapshot { view } = msg
                && view
                    .planted_tree_states
                    .iter()
                    .any(|tree| tree.kind == dotaoss_proto::TreeKind::Acorn)
            {
                return;
            }
        }
    }
    panic!("Source 2 recorded Acorn Shot tree thinkers, but the replay never showed an Acorn tree");
}

#[test]
fn source_stock_watchers_attack_points_misses_runes_shrines_and_gates_are_exported() {
    let Some((_work, mut playback)) = round_four_witness("9106106650", "source-event-witness")
    else {
        return;
    };
    let mut found = [false; 8];
    let mut check_events = |events: &[EventKind], tick| {
        for event in events {
            match *event {
                EventKind::Captured {
                    unit,
                    team: Team::Dire,
                    ..
                } if unit.idx == 901 && tick == 2860 => found[2] = true,
                EventKind::AttackLaunched {
                    attacker,
                    target: Some(target),
                } if attacker.idx == 677 && target.idx == 673 && tick == 3410 => found[3] = true,
                EventKind::Missed { target, .. } if target.idx == 1530 && tick == 4720 => {
                    found[4] = true
                }
                EventKind::RuneDenied {
                    unit,
                    team: Team::Dire,
                    kind: dotaoss_proto::RuneKind::Regeneration,
                    at,
                } if unit.idx == 366
                    && at == dotaoss_proto::Vec2::from_ints(10396, 8000)
                    && (53453..=53455).contains(&tick) =>
                {
                    found[5] = true
                }
                EventKind::ShrineActivated {
                    unit,
                    team: Team::Dire,
                    xp: 200,
                    by: Some(hero),
                } if unit.idx == 957 && hero.idx == 409 && tick == 15392 => found[6] = true,
                EventKind::GateWarped {
                    from,
                    to,
                    unit: Some(hero),
                } if from.idx == 1040
                    && to.idx == 1041
                    && hero.idx == 409
                    && (17833..=17834).contains(&tick) =>
                {
                    found[7] = true
                }
                _ => {}
            }
        }
    };
    let mut snapshots = [false; 2];
    while !playback.finished() {
        assert!(playback.error().is_none(), "{:?}", playback.error());
        for msg in playback.read_messages_through(u32::MAX) {
            match msg {
                ServerMsg::Snapshot { view } => {
                    if view.tick == 2700 {
                        snapshots[0] = view
                            .stock
                            .iter()
                            .any(|s| s.item == dotaoss_proto::ItemId::OBSERVER_WARD)
                            && view.stock.iter().all(|s| {
                                dotaoss_core::item_def(s.item).is_some_and(|i| i.stock.is_some())
                            });
                    }
                    if view.tick == 3000 {
                        snapshots[1] = view.units.iter().any(|u| {
                            u.id.idx == 901
                                && u.kind == UnitKind::Watcher
                                && u.team == Team::Neutral
                                && u.lit_for == Some(Team::Dire)
                                && u.vision_grant
                                    == Some((
                                        Team::Dire,
                                        Fixed::from_int(dotaoss_core::WATCHER_DAY_VISION),
                                    ))
                        });
                    }
                    for step in view.skipped_ticks {
                        check_events(&step.events, step.tick);
                    }
                }
                ServerMsg::Events { tick, events } => check_events(&events, tick),
                _ => {}
            }
        }
    }
    found[..2].copy_from_slice(&snapshots);
    let missing: Vec<_> = [
        "stock item ID",
        "Watcher FoW team and radius",
        "Watcher capture",
        "ranged attack point",
        "overhead miss",
        "rune denial with known site",
        "Wisdom Shrine XP",
        "Twin Gate transit",
    ]
    .into_iter()
    .zip(found)
    .filter_map(|(property, seen)| (!seen).then_some(property))
    .collect();
    assert!(missing.is_empty(), "missing source evidence: {missing:?}");
}

#[test]
fn source_public_loot_banner_roar_and_cancelled_teleport_are_exported() {
    use dotaoss_proto::{ItemId, ObjectiveKind};

    let cases = [
        ("9111731995", "banner-witness", 77568),
        ("9111895157", "gem-witness", 66914),
        ("9111810179", "roar-witness", 51141),
        ("9106581599", "cancelled-teleport-witness", 27001),
    ];
    let mut missing = Vec::new();
    for (match_id, name, witness) in cases {
        let Some((_work, mut playback)) = round_four_witness(match_id, name) else {
            continue;
        };
        let mut matches = Vec::new();
        let mut private = false;
        let mut banner_site = None;
        let mut denied_while_dead = false;
        while !playback.finished() {
            assert!(playback.error().is_none(), "{:?}", playback.error());
            for msg in playback.read_messages_through(u32::MAX) {
                let (tick, events) = match msg {
                    ServerMsg::Snapshot { view } if name == "banner-witness" => {
                        if let Some(banner) = view.units.iter().find(|u| {
                            u.id.idx == 1907 && u.kind == UnitKind::Banner && u.team == Team::Dire
                        }) {
                            banner_site = Some(banner.pos);
                        }
                        continue;
                    }
                    ServerMsg::Events { tick, events } => (tick, events),
                    _ => continue,
                };
                for event in events {
                    if let EventKind::ItemTaken { item, .. } = event {
                        private |= !dotaoss_core::item_def(item).is_some_and(|def| def.public_loot);
                    }
                    if name == "banner-witness" && tick == 56764 {
                        denied_while_dead |= matches!(event, EventKind::RuneDenied {
                            unit, team: Team::Radiant, kind: dotaoss_proto::RuneKind::Illusion, at,
                        } if unit.idx == 1356 && at == dotaoss_proto::Vec2::from_ints(7576, 10328));
                    }
                    if tick.abs_diff(witness) > 2 {
                        continue;
                    }
                    let qualifies = match name {
                        "banner-witness" => matches!(
                            event,
                            EventKind::ItemPlaced {
                                item: ItemId::ROSHANS_BANNER,
                                team: Team::Dire,
                                at,
                            } if banner_site == Some(at)
                        ),
                        "gem-witness" => matches!(
                            event,
                            EventKind::ItemTaken {
                                item: ItemId::GEM_OF_TRUE_SIGHT,
                                by: SlotId(5),
                                team: Team::Dire
                            }
                        ),
                        "roar-witness" => matches!(
                            event,
                            EventKind::BossRoared {
                                objective: ObjectiveKind::Roshan,
                                team: Team::Dire
                            }
                        ),
                        _ => matches!(
                            event,
                            EventKind::Teleported {
                                slot: SlotId(7),
                                landed: false
                            }
                        ),
                    };
                    if qualifies {
                        matches.push(tick);
                    }
                }
            }
        }
        if name == "banner-witness" {
            assert!(
                denied_while_dead,
                "the dead seat hero can still be credited with a rune denial"
            );
        }
        if matches.len() != 1 || private {
            missing.push((name, matches, private));
        }
    }
    assert!(
        missing.is_empty(),
        "expected one source event and no private loot: {missing:?}"
    );
}

#[test]
fn real_scan_looks_each_second_and_expires_after_240_game_ticks() {
    let Some((_work, mut playback)) = round_four_witness("9106106650", "scan") else {
        return;
    };
    let mut scan = None;
    let mut looks = Vec::new();
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            let batches = match msg {
                ServerMsg::Events { tick, events } => {
                    vec![dotaoss_proto::SkippedTick { tick, events }]
                }
                ServerMsg::Snapshot { view } => view.skipped_ticks,
                _ => continue,
            };
            for dotaoss_proto::SkippedTick { tick, events } in batches {
                for event in events {
                    let EventKind::Scan {
                        team: Team::Radiant,
                        radars,
                        ..
                    } = event
                    else {
                        continue;
                    };
                    if let Some((start, at)) = scan {
                        if let Some(radar) = radars.iter().find(|radar| radar.at == at) {
                            looks.push((tick - start, radar.ticks_left));
                        } else {
                            assert_eq!(tick - start, 240, "Radiant Scan starting at {start}");
                            for elapsed in (30..240).step_by(30) {
                                assert_eq!(
                                    looks
                                        .iter()
                                        .filter(|&&look| look == (elapsed, 240 - elapsed))
                                        .count(),
                                    1
                                );
                            }
                            return;
                        }
                    } else if (20_270..=20_282).contains(&tick)
                        && let Some(radar) = radars.iter().find(|radar| radar.ticks_left == 240)
                    {
                        scan = Some((tick, radar.at));
                    }
                }
            }
        }
        assert!(playback.error().is_none(), "scan witness playback failed");
    }
    panic!("Radiant Scan around tick 20276 did not complete");
}

#[test]
fn real_rune_pickup_names_the_seat_hero_and_per_hero_bounty_once() {
    use dotaoss_proto::{HeroId, RuneKind};

    let Some((_work, mut playback)) = round_four_witness("9106106650", "rune") else {
        return;
    };
    let mut hero = None;
    let mut pick = Vec::new();
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            match msg {
                ServerMsg::Snapshot { view } => {
                    if view.tick > 2710 {
                        assert_eq!(pick, [(2706, false, Some(40))]);
                        return;
                    }
                    hero = view
                        .players
                        .iter()
                        .find(|player| player.hero == HeroId::BREWMASTER)
                        .and_then(|player| player.unit);
                }
                ServerMsg::Events { tick, events } if (2700..=2710).contains(&tick) => {
                    for event in events {
                        if let EventKind::RuneActivated {
                            unit,
                            kind: RuneKind::Bounty,
                            bottled,
                            gold,
                        } = event
                            && Some(unit) == hero
                        {
                            pick.push((tick, bottled, gold));
                        }
                    }
                }
                _ => {}
            }
        }
        assert!(playback.error().is_none(), "rune witness playback failed");
    }
    panic!("rune witness ended before the horn");
}

#[test]
fn real_location_ping_keeps_the_player_team_and_map_point() {
    use dotaoss_proto::{Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker, Vec2};

    let Some((_work, mut playback)) = round_four_witness("9106106650", "ping") else {
        return;
    };
    let expected = Heard {
        tick: Some(1340),
        from: Speaker::Seat(SlotId(2)),
        line: Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Regular,
                at: PingAt::Spot(Vec2::from_ints(13_531, 5_827)),
            }),
        },
    };
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            match msg {
                ServerMsg::Heard(heard) if heard.line == expected.line => {
                    assert_eq!(heard, expected);
                    return;
                }
                ServerMsg::Snapshot { view } if view.tick > 1350 => {
                    panic!("missing opening LocationPing: {expected:?}")
                }
                _ => {}
            }
        }
        assert!(playback.error().is_none(), "ping witness playback failed");
    }
    panic!("ping witness ended before the ping");
}

#[test]
fn real_terrorblade_manta_and_conjure_image_lifetimes_stay_distinct() {
    use dotaoss_proto::{AbilityId, Inflictor, ItemId};

    let Some((_work, mut playback)) = round_four_witness("9107213874", "manta") else {
        return;
    };
    let manta = EntityId {
        idx: 2577,
        generation: 1,
    };
    let mut projector = TeamProjector::new(Team::Radiant);
    let mut saw_manta_birth = false;
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            match msg {
                ServerMsg::MatchStart { info } => {
                    projector.set_statics(MatchGeometry::new(&info).unwrap())
                }
                ServerMsg::Snapshot { view } if (37_028..37_896).contains(&view.tick) => {
                    let Some(copy) = view.unit(manta) else {
                        continue;
                    };
                    assert!(
                        copy.effects
                            .iter()
                            .any(|effect| effect.id == EffectId::ILLUSION
                                && effect.inflictor == Some(Inflictor::Item(ItemId::MANTA)))
                    );
                    saw_manta_birth = true;
                    let projected = projected_snapshot(&mut projector, &view);
                    if let Some(shown) = projector
                        .remapped_id(manta)
                        .and_then(|id| projected.unit(id))
                    {
                        assert!(
                            shown
                                .effects
                                .iter()
                                .all(|effect| effect.id != EffectId::ILLUSION)
                        );
                    }
                }
                ServerMsg::Snapshot { view } if view.tick == 37_896 => {
                    assert!(saw_manta_birth);
                    assert!(view.unit(manta).is_none());
                    let conjure = view
                        .units
                        .iter()
                        .find(|unit| unit.id.idx == manta.idx)
                        .expect("reused Source 2 slot");
                    assert!(conjure.id.generation > manta.generation);
                    let projected = projected_snapshot(&mut projector, &view);
                    let local = projector
                        .remapped_id(conjure.id)
                        .expect("visible Conjure Image copy");
                    let shown = projected.unit(local).unwrap();
                    assert!(
                        shown
                            .effects
                            .iter()
                            .any(|effect| effect.id == EffectId::ILLUSION
                                && effect.inflictor
                                    == Some(Inflictor::Ability(AbilityId::CONJURE_IMAGE)))
                    );
                    return;
                }
                _ => (),
            }
        }
        assert!(
            playback.error().is_none(),
            "illusion witness playback failed"
        );
    }
    panic!("illusion witness ended before the reused copy became visible");
}

#[test]
fn real_sale_marks_only_emit_sell_for_the_living_carrier() {
    let Some((_work, mut playback)) = round_four_witness("9113677806", "respawn-sale") else {
        return;
    };
    let mut morphling = None;
    let mut observed = Vec::new();
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            match msg {
                ServerMsg::MatchStart { info } => {
                    morphling = info
                        .picks
                        .iter()
                        .find(|pick| pick.hero == dotaoss_proto::HeroId::MORPHLING)
                        .map(|pick| pick.slot);
                    assert!(morphling.is_some());
                }
                ServerMsg::Orders { tick, orders }
                    if (27_304..=27_308).contains(&tick) || tick == 29_290 =>
                {
                    for order in orders {
                        if Some(order.slot) == morphling
                            && order.order
                                == (Order::Sell {
                                    slot: dotaoss_proto::ItemSlot(7),
                                })
                        {
                            observed.push(tick);
                        }
                    }
                }
                ServerMsg::Snapshot { view } if view.tick == 29_290 => {
                    assert_eq!(observed, [29_290], "the earlier mark was issued while dead");
                    return;
                }
                _ => {}
            }
        }
        assert!(
            playback.error().is_none(),
            "sale-mark witness playback failed"
        );
    }
    panic!("sale-mark witness ended before the respawn order");
}

/// Converts every selected replay twice and validates the resulting archive and team streams.
/// Set `DOTAOSS_TEST_DEM_DIR` to a directory containing the selected `.dem` or `.dem.zst` files.
#[test]
fn real_dem_end_to_end_roundtrip_and_determinism() {
    let Ok(dir_str) = std::env::var("DOTAOSS_TEST_DEM_DIR") else {
        return;
    };
    let files = discover_dem_files(Path::new(&dir_str)).expect("discover dem files");
    assert!(
        !files.is_empty(),
        "DOTAOSS_TEST_DEM_DIR had no .dem/.dem.zst files"
    );

    let work_dir = AuditDirectory(
        std::env::temp_dir().join(format!("dotaoss-dem-e2e-{}", std::process::id())),
    );
    let pairs = |run: &str| {
        let dir = work_dir.0.join(run);
        std::fs::create_dir_all(&dir).expect("create audit directory");
        files
            .iter()
            .map(|input| (input.clone(), output_drp_path(input, &dir)))
            .collect::<Vec<_>>()
    };
    let first = pairs("first");
    let second = pairs("second");
    let options = BatchOptions {
        workers: 4,
        write_meta: true,
        ..BatchOptions::default()
    };
    for run in [&first, &second] {
        let report = convert_batch(run, &options).expect("batch conversion");
        assert_eq!(
            report.failed,
            0,
            "{:?}",
            report
                .files
                .iter()
                .filter(|file| !file.ok)
                .collect::<Vec<_>>()
        );
        assert_eq!(report.succeeded, files.len());
        for file in report.files {
            let stats = file.stats.expect("successful conversion stats");
            assert_eq!(
                stats.items_unmapped, 0,
                "unmapped items in {:?}",
                file.input
            );
            assert!(!stats.truncated, "truncated replay {:?}", file.input);
            eprintln!(
                "conversion match={} demo_build={} snapshots={} leaves={}",
                stats.match_id, stats.build_num, stats.snapshots_emitted, stats.leaves_emitted
            );
        }
    }

    for ((_, first), (_, second)) in first.iter().zip(&second) {
        for ext in ["drp", "meta"] {
            let a = sha256(&first.with_extension(ext));
            let b = sha256(&second.with_extension(ext));
            eprintln!(
                "{:?} {ext} SHA-256 first={a} second={b}",
                first.file_stem().unwrap()
            );
            assert_eq!(a, b, "nondeterministic {ext} for {first:?}");
        }
        validate_drp_end_to_end(first, Some(&first.with_extension("meta")));
    }
}

#[test]
fn real_terminal_pause_keeps_the_ancient_destroyed_at_the_freeze_boundary() {
    let Some((_work, mut playback)) = round_four_witness("9106670085", "terminal-pause-ancient")
    else {
        return;
    };
    const FROZEN_TICK: u32 = 80_483;
    const DEATH_TICK: u32 = 80_484;
    let (mut paused, mut resumed, mut ancient) = (false, false, None);
    while !playback.finished() {
        for message in playback.read_messages_through(u32::MAX) {
            match message {
                ServerMsg::PauseChanged {
                    tick: FROZEN_TICK,
                    pause,
                } => {
                    if pause.resume_countdown_ticks == 0 {
                        paused = true;
                    } else {
                        assert!(paused, "the terminal pause must precede resume");
                        resumed = true;
                    }
                }
                ServerMsg::Snapshot { view } if paused && !resumed => {
                    panic!("snapshot {} advanced during the terminal freeze", view.tick);
                }
                ServerMsg::Events { tick, events } => {
                    for event in events {
                        if let EventKind::StructureDestroyed {
                            unit,
                            team,
                            kind: UnitKind::Ancient,
                            ..
                        } = event
                        {
                            assert!(resumed, "Ancient death must follow the terminal resume");
                            assert!(ancient.replace((tick, team, unit.idx)).is_none());
                        }
                    }
                }
                _ => {}
            }
        }
    }
    assert!(
        playback.error().is_none(),
        "terminal witness playback failed"
    );
    assert!(paused && resumed);
    assert_eq!(
        ancient,
        Some((DEATH_TICK, Team::Radiant, 1002)),
        "the source-confirmed Ancient death must survive the terminal pause"
    );
}

#[test]
fn real_pause_boundary_preserves_the_hero_death_and_its_kill_gold() {
    assert_pause_boundary_death(
        "9112717659",
        118_219,
        1382,
        10,
        290,
        [(6, 162), (7, 522), (9, 162)],
    );
}

#[test]
fn real_pause_boundary_preserves_a_hero_death_after_earlier_pauses() {
    assert_pause_boundary_death(
        "9113661943",
        46_936,
        319,
        11,
        1417,
        [(0, 100), (1, 100), (2, 350)],
    );
}

/// Collects every `Died` of the entity and returns the tick and killer entity of each.
fn hero_deaths_of(playback: &mut ReplayPlayer, victim: u32) -> Vec<(u32, Option<u32>)> {
    let mut deaths = Vec::new();
    while !playback.finished() {
        for message in playback.read_messages_through(u32::MAX) {
            let ServerMsg::Events { tick, events } = message else {
                continue;
            };
            for event in events {
                if let EventKind::Died { unit, killer, .. } = event
                    && unit.idx == victim
                {
                    deaths.push((tick, killer.map(|unit| unit.idx)));
                }
            }
        }
    }
    assert!(
        playback.error().is_none(),
        "hero death witness playback failed"
    );
    deaths
}

#[test]
fn real_hero_death_in_the_last_tick_before_a_second_pause_is_kept_once() {
    let Some((_work, mut playback)) = round_four_witness("9107578749", "pause-death-second-freeze")
    else {
        return;
    };
    let deaths = hero_deaths_of(&mut playback, 1400);
    assert_eq!(
        deaths,
        [
            (8576, Some(412)),
            (11112, Some(308)),
            (12364, None),
            (16638, Some(308)),
            (22748, Some(308)),
            (27848, Some(343)),
            (46828, Some(308)),
            (52018, Some(308)),
            (55526, Some(1517)),
            (58744, Some(1517)),
            (62282, Some(1517)),
            (72890, Some(1517)),
        ],
        "the source records twelve deaths of this hero, the eighth in the last tick before a pause"
    );
}

#[test]
fn real_barracks_destroyed_at_the_freeze_boundary_is_kept_once() {
    let Some((_work, mut playback)) = round_four_witness("9111620821", "pause-barracks-destroyed")
    else {
        return;
    };
    let mut barracks = Vec::new();
    while !playback.finished() {
        for message in playback.read_messages_through(u32::MAX) {
            let ServerMsg::Events { tick, events } = message else {
                continue;
            };
            for event in events {
                if let EventKind::StructureDestroyed {
                    unit,
                    team: Team::Radiant,
                    kind: UnitKind::Barracks,
                    ..
                } = event
                {
                    barracks.push((tick, unit.idx));
                }
            }
        }
    }
    assert!(
        playback.error().is_none(),
        "barracks witness playback failed"
    );
    let mut distinct: Vec<_> = barracks.iter().map(|&(_, idx)| idx).collect();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(
        barracks,
        [
            (87166, 968),
            (102982, 967),
            (103068, 972),
            (103126, 971),
            (103884, 969),
            (103986, 970),
        ],
        "six Radiant barracks fell"
    );
    assert_eq!(distinct.len(), 6, "each barracks falls once: {barracks:?}");
}

fn assert_pause_boundary_death(
    match_id: &str,
    death_tick: u32,
    victim: u32,
    expected_deaths: u32,
    expected_killer: u32,
    expected_gold: [(u8, i32); 3],
) {
    let Some((_work, mut playback)) =
        round_four_witness(match_id, &format!("pause-death-{match_id}"))
    else {
        return;
    };
    let mut deaths = 0;
    let mut at_boundary = None;
    while !playback.finished() {
        for message in playback.read_messages_through(u32::MAX) {
            let ServerMsg::Events { tick, events } = message else {
                continue;
            };
            for event in events {
                let EventKind::Died {
                    unit,
                    killer,
                    bounty,
                    awards,
                    ..
                } = event
                else {
                    continue;
                };
                if unit.idx != victim {
                    continue;
                }
                deaths += 1;
                if tick == death_tick {
                    assert!(at_boundary.replace((killer, bounty, awards)).is_none());
                }
            }
        }
    }
    assert!(
        playback.error().is_none(),
        "paused hero death witness playback failed"
    );
    let (killer, bounty, awards) = at_boundary.expect("the hero's death at the freeze boundary");
    assert_eq!(deaths, expected_deaths, "each real death must appear once");
    assert_eq!(killer.map(|unit| unit.idx), Some(expected_killer));
    assert_eq!(
        bounty,
        Some(
            expected_gold
                .iter()
                .map(|&(_, amount)| amount)
                .max()
                .unwrap()
        )
    );
    let amounts: BTreeMap<_, _> = awards
        .expect("same-time source kill gold survives the pause")
        .iter()
        .map(|award| (award.recipient.0, award.amount))
        .collect();
    assert_eq!(amounts, BTreeMap::from(expected_gold));
}
