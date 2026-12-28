//! Integration, determinism, corruption, batch, and real-replay roundtrip validation tests
//! verifying converted `.drp` files through `dotaoss_client_sdk` and `dotaoss_replay`.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_dem_convert::{
    BatchOptions, ConvertOptions, ConvertStats, convert_batch, convert_file, convert_reader,
    discover_dem_files, output_drp_path,
};
use dotaoss_proto::{
    EffectId, EntityId, EventKind, Fixed, FrameReader, FullRecord, GameSpan, Order, ReplayRecord,
    SeenBy, ServerMsg, SlotId, SlotOrder, StatusFlags, Team, Tick, Ticks, UnitKind, WorldView,
};

use dotaoss_core::match_info::MatchGeometry;
use dotaoss_core::projection::{SideProjector, project_view_for_team};
use dotaoss_replay::reader::{ReplayPlayer, UnpackedReplay, meta_of_replay};

/// Projects a fogless snapshot through an existing projector.
fn projected_snapshot(projector: &mut SideProjector, view: &WorldView) -> WorldView {
    let record = ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord::new(
        view.tick,
        view.clone(),
        Vec::new(),
    ))));
    match projector.project_record(&record) {
        Some(ServerMsg::Tick(record)) => record.view,
        other => panic!("a spectate record projects to a tick record, got {other:?}"),
    }
}

/// Whether a record holds what the replay stream itself does not, so that only the demo's own
/// trailer has it.
fn only_a_demo_tells(record: &dotaoss_replay::meta::MetaRecord) -> bool {
    use dotaoss_replay::meta::MetaRecord as M;
    matches!(
        record,
        M::Origin(_)
            | M::DotaHighlight { .. }
            | M::DotaShowcase(_)
            | M::DotaShowcaseWearable { .. }
            | M::DotaTeamName { .. }
    )
}

/// Validates a converted `.drp` file end-to-end against every `DotaOSS` consumer:
/// 1. `UnpackedReplay` (pure-Rust `ruzstd` decompression) + `FrameReader` framing
/// 2. Snapshot and event validation in the full and team spectator sessions and every seat
/// 3. `ReplayPlayer::load` playback to completion
/// 4. `dotaoss_replay::trailer::find` + `dotaoss_replay::meta::decode` + `meta_of_replay` agreement
/// 5. Honest per-team `seen_by` visibility (neither trivially all-true nor all-false)
/// 6. Non-empty real player orders (`ReplayRecord::Orders`)
/// 7. As many trees as stood on the map of the replay's build
fn validate_drp_end_to_end(drp_path: &Path, standalone_meta: Option<&Path>, trees: usize) {
    let mut decoded = UnpackedReplay::new(File::open(drp_path).expect("open drp"));
    let mut reader = FrameReader::new();
    let mut chunk = vec![0; 64 * 1024];

    let mut session: Option<ClientSession> = None;
    let mut team_spectators: Option<[ClientSession; 2]> = None;
    let mut seat_sessions: Vec<(Team, ClientSession)> = Vec::new();
    let mut rad_proj: Option<SideProjector> = None;
    let mut dire_proj: Option<SideProjector> = None;
    let mut prev_team_enemy_level: [BTreeMap<SlotId, u8>; 2] = [BTreeMap::new(), BTreeMap::new()];
    let mut match_start_seen = false;
    let mut match_over_seen = false;
    let mut snapshots = 0u64;
    let mut prev_view: Option<WorldView> = None;
    let mut pending_orders: Option<(Tick, Vec<SlotOrder>)> = None;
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
    let mut pools_seen = 0u64;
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
            let limit = chunk.len().min(reader.remaining_room());
            let count = decoded
                .read(&mut chunk[..limit])
                .expect("decompress replay");
            if count == 0 {
                assert!(reader.is_empty(), "truncated replay frame");
                break;
            }
            reader.push(&chunk[..count]).expect("push");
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
                    ReplayRecord::Msg(ServerMsg::Spectate(full)) if full.tick == tick
                ),
                "side facts for {tick:?} must immediately precede their snapshot"
            );
        }
        match record {
            ReplayRecord::Msg(ref msg) => {
                match msg {
                    ServerMsg::MatchStart { info } => {
                        assert_eq!(info.map, dotaoss_core::DOTA_ID);
                        assert_eq!(info.picks.len(), 10, "5v5 replay must have 10 picks");
                        let statics =
                            MatchStatic::new(info).expect("MatchStatic::new must accept MatchInfo");
                        assert_eq!(statics.geometry().trees().len(), trees);
                        assert_eq!(statics.geometry().terrain_cells(), 288);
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
                        rad_proj = Some(SideProjector::with_statics(
                            Team::Radiant,
                            Arc::clone(statics.geometry()),
                        ));
                        dire_proj = Some(SideProjector::with_statics(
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
                    ServerMsg::Spectate(full) => {
                        let view = &full.view;
                        for ev in &full.events {
                            if matches!(ev, EventKind::Teleported { .. }) {
                                teleported_events += 1;
                            }
                        }
                        if view.pause.is_some()
                            && prev_view
                                .as_ref()
                                .is_some_and(|prev| prev.tick == view.tick)
                        {
                            // Same-tick pause update while frozen.
                        } else {
                            snapshots += 1;
                            assert!(view.viewer.is_none(), "replay snapshots must be fogless");

                            // Smooth clock continuity: no pregame or midgame tick jump > 100 ticks.
                            if let Some(prev) = prev_view.as_ref() {
                                assert!(
                                    view.tick.index().saturating_sub(prev.tick.index()) <= 100,
                                    "unexpected tick jump {:?} -> {:?}",
                                    prev.tick,
                                    view.tick
                                );
                            }

                            // Order-to-frame causality check: `Orders { tick: T }` sits right before
                            // `Spectate[T]` and takes effect between `Spectate[T-1]` and `Spectate[T]`.
                            if let Some((ord_tick, ords)) = pending_orders.take() {
                                assert_eq!(
                                    ord_tick, view.tick,
                                    "Orders tick must match Spectate tick"
                                );
                                if let Some(prev) = prev_view.as_ref() {
                                    for rec in &ords {
                                        let dotaoss_proto::RecordedOrder::Unit {
                                            unit,
                                            ref order,
                                            ..
                                        } = rec.order
                                        else {
                                            continue;
                                        };
                                        let actor_id = unit
                                            .or_else(|| prev.player(rec.slot).and_then(|p| p.unit));
                                        match *order {
                                            Order::Learn { slot } => {
                                                learn_total += 1;
                                                let observed = |world: &WorldView| {
                                                    let player = world.player(rec.slot)?;
                                                    let abilities = actor_id
                                                        .and_then(|id| {
                                                            world.unit(id).map(|unit| {
                                                                unit.abilities.as_slice()
                                                            })
                                                        })
                                                        .or_else(|| {
                                                            (actor_id == player.unit)
                                                                .then(|| {
                                                                    player.kit().map(|kit| {
                                                                        kit.abilities.as_slice()
                                                                    })
                                                                })
                                                                .flatten()
                                                        })?;
                                                    abilities
                                                        .get(usize::from(slot.index()))
                                                        .copied()
                                                };
                                                if let Some(before) = observed(prev) {
                                                    if before.learnable() == Some(true) {
                                                        learn_learnable_true += 1;
                                                    }
                                                    if observed(view).is_some_and(|after| {
                                                        after.level > before.level
                                                    }) {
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
                                                    prev.player(rec.slot).and_then(|p| p.gold());
                                                let curr_gold =
                                                    view.player(rec.slot).and_then(|p| p.gold());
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
                            pools_seen += view.pools.len() as u64;
                            count(
                                "day_override",
                                view.clock.light == Some(dotaoss_proto::TimeOfDayOverride::Day),
                            );
                            count(
                                "night_override",
                                view.clock.light == Some(dotaoss_proto::TimeOfDayOverride::Night),
                            );
                            for player in &view.players {
                                count("reliable_gold", player.reliable_gold().is_some());
                                count("abandoned", player.abandoned);
                                count(
                                    "fallen_neutral",
                                    player.kit().is_some_and(|kit| kit.neutral.is_some()),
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
                                    u.vision_radius().is_some_and(|radius| radius > Fixed::ZERO),
                                );
                                count(
                                    "true_sight_radius",
                                    u.true_sight_radius()
                                        .is_some_and(|radius| radius > Fixed::ZERO),
                                );
                                count(
                                    "shared_control",
                                    u.controllable_by()
                                        .is_some_and(|mask| mask.count_ones() > 1),
                                );
                                count("controllable_by", u.controllable_by().is_some());
                                count("neutral_equipment", u.neutral.is_some());
                                count(
                                    "neutral_unenchanted",
                                    u.neutral.is_some_and(|slot| slot.enchantment.is_none()),
                                );
                                count(
                                    "neutral_cooldown",
                                    u.neutral
                                        .is_some_and(|slot| slot.cooldown_left().count() > 0),
                                );
                                count(
                                    "neutral_active",
                                    u.neutral.is_some_and(|slot| slot.active()),
                                );
                                count(
                                    "illusion",
                                    u.effects
                                        .iter()
                                        .any(|effect| effect.id == EffectId::ILLUSION),
                                );
                                count(
                                    "bottle_timer",
                                    u.items.iter().flatten().any(|item| {
                                        item.rune.is_some() && item.rune_left().is_some()
                                    }),
                                );
                                count(
                                    "ability_rank_cost_and_range",
                                    u.abilities.iter().any(|ability| {
                                        ability.level.is_some()
                                            && ability.mana_cost().is_some()
                                            && ability.range().is_some()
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
                                if matches!(u.team, Team::Radiant | Team::Dire) && !seen.by(u.team)
                                {
                                    own_team_always_visible = false;
                                }
                                if u.kind == UnitKind::Hero
                                    && matches!(u.team, Team::Radiant | Team::Dire)
                                {
                                    if u.attack_speed != Fixed::from_int(100) {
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
                    }
                    ServerMsg::MatchOver { winner, stats } => {
                        assert!(matches!(winner, Team::Radiant | Team::Dire));
                        assert_eq!(stats.slots.len(), 10);
                        match_over_seen = true;
                    }
                    ServerMsg::MatchAborted { .. } => {
                        match_over_seen = true;
                    }
                    ServerMsg::SeatIdentity(identity) => {
                        assert!(
                            identity.name.starts_with("Radiant ")
                                || identity.name.starts_with("Dire "),
                            "default seat names must be anonymized, got {:?}",
                            identity.name
                        );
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
                    if let ServerMsg::Tick(rec) = team_msg {
                        let tv = &rec.view;
                        assert!(tv.talents.iter().all(|talent| {
                            tv.player(talent.slot)
                                .is_some_and(|player| player.team == team)
                        }));
                        assert!(tv.scans.iter().all(|scan| scan.team == team));
                        count("projected_team_snapshots", true);
                        for p in &tv.players {
                            if p.team != team {
                                assert_eq!(p.reliable_gold(), None);
                                assert_eq!(p.neutral_offer(), None);
                                let prev_lvl =
                                    prev_team_enemy_level[team_idx].get(&p.slot).copied();
                                if p.seen_at != Some(tv.tick)
                                    && let Some(pl) = prev_lvl
                                {
                                    assert_eq!(
                                        p.level, pl,
                                        "fogged enemy {:?} level leaked {} -> {} at tick {:?} for {:?}",
                                        p.slot, pl, p.level, tv.tick, team
                                    );
                                }
                                prev_team_enemy_level[team_idx].insert(p.slot, p.level);
                            }
                        }
                        for u in &tv.units {
                            if u.team != team {
                                assert_eq!(
                                    (
                                        u.vision_radius(),
                                        u.true_sight_radius(),
                                        u.controllable_by()
                                    ),
                                    (None, None, None)
                                );
                                assert_eq!(u.statuses.bits & StatusFlags::PRIVATE, 0);
                                assert!(u.neutral.is_none_or(
                                    |slot| slot.cooldown_left().is_zero()
                                        && slot.mana_cost().is_none()
                                        && !slot.active()
                                ));
                                assert!(u.abilities.iter().all(|ability| ability.level.is_none()
                                    && ability.mana_cost().is_none()
                                    && ability.range().is_none()
                                    && (!ability.on
                                        || dotaoss_core::is_public_ability_toggle(ability.id))));
                                assert!(
                                    u.items
                                        .iter()
                                        .flatten()
                                        .chain(&u.town_portal)
                                        .all(|item| { item.rune_left().is_none() })
                                );
                                count("checked_enemy_neutral", u.neutral.is_some());
                                count(
                                    "checked_enemy_bottle",
                                    u.items.iter().flatten().any(|item| item.rune.is_some()),
                                );
                                count("checked_enemy_ability", !u.abilities.is_empty());
                                assert!(
                                    u.abilities.iter().all(|ab| ab.cooldown_left().is_zero()),
                                    "enemy ability cooldown leaked at tick {:?} for {:?}",
                                    tv.tick,
                                    team
                                );
                                assert!(
                                    u.items
                                        .iter()
                                        .flatten()
                                        .chain(&u.town_portal)
                                        .all(|it| it.cooldown_left().is_zero()
                                            && it.mute_left().is_zero()),
                                    "enemy item cooldown or mute_left leaked at tick {:?} for {:?}",
                                    tv.tick,
                                    team
                                );
                                assert_eq!(
                                    u.cast_rates(),
                                    None,
                                    "enemy cast_rates leaked at tick {:?}",
                                    tv.tick
                                );
                                assert!(
                                    !u.effects.iter().any(|e| matches!(
                                        e.id,
                                        EffectId::SHADOW_DANCE
                                            | EffectId::BLUR_ACTIVE
                                            | EffectId::RUNE_DISGUISE
                                    )),
                                    "TRUESIGHT_IMMUNE/hidden enemy unit leaked at tick {:?} for {:?}",
                                    tv.tick,
                                    team
                                );
                            }
                        }
                        for ev in &rec.events {
                            if let EventKind::ItemBought { slot, .. } = *ev {
                                assert!(
                                    tv.player(slot).is_some_and(|p| p.team == team),
                                    "enemy ItemBought leaked at tick {:?} for {team:?}",
                                    rec.tick
                                );
                            }
                        }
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
                    if let dotaoss_proto::RecordedOrder::Unit { ref order, .. } = slot_ord.order {
                        match *order {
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
                }
                pending_orders = Some((tick, orders));
            }
            ReplayRecord::Leave { .. }
            | ReplayRecord::Heard(_)
            | ReplayRecord::Camera { .. }
            | ReplayRecord::Quickbuy { .. }
            | ReplayRecord::Keyframe { .. }
            | ReplayRecord::LobbyClock { .. }
            | ReplayRecord::DraftFacts(_) => {}
            ReplayRecord::InferredOrders {
                tick,
                orders: ref places,
            } => {
                let (told_at, told) = pending_orders.as_ref().expect("orders come first");
                assert_eq!(tick, *told_at);
                assert!(places.is_sorted_by(|a, b| a < b), "ascending: {places:?}");
                let last = usize::from(*places.last().expect("never empty"));
                assert!(last < told.len(), "{last} of {} orders", told.len());
            }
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
    assert!(pools_seen > 0, "Lotus pools must be projected");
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

    // 2. Verify `ReplayPlayer::load` plays cleanly to EOF.
    let mut player = ReplayPlayer::load(drp_path).expect("ReplayPlayer::load must succeed");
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
    assert_eq!(
        decoded_trailer.header, decoded_recomputed.header,
        "embedded trailer header must match meta_of_replay"
    );
    let (demo_facts, match_facts): (Vec<_>, Vec<_>) = decoded_trailer
        .records
        .into_iter()
        .partition(only_a_demo_tells);
    let (_, streamed_facts): (Vec<_>, Vec<_>) = decoded_recomputed
        .records
        .into_iter()
        .partition(only_a_demo_tells);
    assert_eq!(
        match_facts, streamed_facts,
        "embedded trailer must match meta_of_replay on every match-fact record"
    );
    let _ = demo_facts;
    let modes = match_facts
        .iter()
        .filter(|record| matches!(record, dotaoss_replay::meta::MetaRecord::DraftOpened { .. }));
    assert!(
        modes.count() <= 1,
        "a demo records at most one DraftOpened header"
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

    let own_id = EntityId::new(1, 1);
    let enemy_vis_id = EntityId::new(2, 1);
    let enemy_fog_id = EntityId::new(3, 1);
    let make_hero = |id, team, slot, hero, seen_by| UnitView {
        activity: Default::default(),
        objective_ready: None,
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
        attack_time: GameSpan::from_millis(1700),
        attack_point: GameSpan::from_millis(300),
        attack_speed: Fixed::from_int(100),
        armor: Fixed::ZERO,
        magic_resist: Fixed::ZERO,
        status_resist: Fixed::ZERO,
        evasion: Fixed::ZERO,
        collision: Fixed::from_int(24),
        bound: Fixed::from_int(24),
        statuses: StatusFlags::default(),
        attributes: Attributes::ZERO,
        primary: None,
        hero: Some(hero),
        owner: Some(slot),
        level: 10,
        abilities: vec![AbilityView {
            id: AbilityId::MEAT_HOOK,
            level: Some(4),
            max_level: 4,
            aim: Aim::Point,
            passive: false,
            on: false,
            own: Some(dotaoss_proto::OwnAbilityView {
                cooldown: Some(dotaoss_proto::CooldownView {
                    left: Ticks::new(120),
                    total: Ticks::new(120),
                }),
                mana_cost: 110,
                range: Some(1300),
                learnable: true,
                enabled: true,
                charges: 2,
                charge_restore: Some(dotaoss_proto::CooldownView {
                    left: Ticks::new(45),
                    total: Ticks::new(45),
                }),
            }),
        }],
        items: vec![Some(ItemView {
            id: ItemId::BLINK_DAGGER,
            charges: None,
            mode: None,
            on: None,
            aim: Some(Aim::Point),
            owner: slot,
            dispenser: None,
            rune: None,
            expires_in: None,
            level: 1,
            own: Some(dotaoss_proto::OwnItemView {
                cooldown: Some(dotaoss_proto::CooldownView {
                    left: Ticks::new(90),
                    total: Ticks::new(90),
                }),
                recharge_left: Ticks::ZERO,
                mute_left: Ticks::new(60),
                mana_cost: 0,
                range: Some(1200),
                selling: false,
                locked: false,
                disassembly: None,
                sell_price: None,
                rune_left: None,
            }),
        })],
        effects: Vec::new(),
        town_portal: Some(ItemView {
            id: ItemId::TOWN_PORTAL_SCROLL,
            charges: Some(1),
            mode: None,
            on: None,
            aim: Some(Aim::Building),
            owner: slot,
            dispenser: None,
            rune: None,
            expires_in: None,
            level: 1,
            own: Some(dotaoss_proto::OwnItemView {
                cooldown: Some(dotaoss_proto::CooldownView {
                    left: Ticks::new(300),
                    total: Ticks::new(300),
                }),
                recharge_left: Ticks::ZERO,
                mute_left: Ticks::new(30),
                mana_cost: 75,
                range: Some(0),
                selling: false,
                locked: false,
                disassembly: None,
                sell_price: None,
                rune_left: None,
            }),
        }),
        neutral_creep: None,
        seen_by: Some(seen_by),
        hit_health: None,
        vision_grant: None,
        gathering: None,
        lit_for: None,
        forced: None,
        creep_tier: None,
        is_illusion: false,
        neutral: None,
        template: None,
        summoned_by: None,
        action: None,
        host: None,
        look: 0,
        upgrades: dotaoss_proto::UnitUpgrades::default(),
        own: Some(dotaoss_proto::OwnUnitView {
            vision_radius: Fixed::from_int(1800),
            true_sight_radius: Fixed::ZERO,
            queue: Vec::new(),
            hidden_abilities: Vec::new(),
            ability_layout_epoch: 3,
            active_item: None,
            controllable_by: None,
            deny: None,
            rates: dotaoss_proto::CastRates {
                cooldown_bp: 8000,
                item_cooldown_bp: 8000,
                mana_cost_bp: 10000,
            },
            panel: None,
            courier: None,
        }),
    };

    let make_player = |slot, team, hero, unit| PlayerView {
        slot,
        team,
        hero,
        unit: Some(unit),
        level: 10,
        kills: 1,
        deaths: 0,
        assists: 0,
        respawn_left: Ticks::ZERO,
        seen_at: Some(Tick::new(100)),
        bought_back_at: None,
        abandoned: false,
        connected: true,
        own: Some(dotaoss_proto::OwnPlayerView {
            xp: 5000,
            gold: 1500,
            reliable_gold: 0,
            net_worth: 4000,
            creep_score: Default::default(),
            buyback: Default::default(),
            backpack: Default::default(),
            upgrades: dotaoss_proto::HeroUpgrades {
                scepter_blessing: true,
                ..Default::default()
            },
            stash: Some(vec![None; 6]),
            kit: None,
            kit_mana: None,
            courier_bag: None,
            courier_respawn_left: None,
            neutral_offers: Vec::new(),
        }),
    };

    let view = WorldView {
        tick: Tick::new(100),
        viewer: None,
        units: vec![
            make_hero(
                own_id,
                Team::Radiant,
                SlotId::of::<0>(),
                HeroId::PUDGE,
                SeenBy {
                    radiant: true,
                    dire: true,
                },
            ),
            make_hero(
                enemy_vis_id,
                Team::Dire,
                SlotId::of::<5>(),
                HeroId::LINA,
                SeenBy {
                    radiant: true,
                    dire: true,
                },
            ),
            make_hero(
                enemy_fog_id,
                Team::Dire,
                SlotId::of::<6>(),
                HeroId::SLARK,
                SeenBy {
                    radiant: false,
                    dire: true,
                },
            ),
        ],
        players: vec![
            make_player(SlotId::of::<0>(), Team::Radiant, HeroId::PUDGE, own_id),
            make_player(SlotId::of::<5>(), Team::Dire, HeroId::LINA, enemy_vis_id),
            make_player(SlotId::of::<6>(), Team::Dire, HeroId::SLARK, enemy_fog_id),
        ],
        order_delays: vec![
            OrderDelayView {
                slot: SlotId::of::<0>(),
                ticks: Ticks::new(2),
                settled: None,
            },
            OrderDelayView {
                slot: SlotId::of::<5>(),
                ticks: Ticks::new(3),
                settled: None,
            },
        ],
        aggro: vec![AggroView {
            unit: enemy_vis_id,
            target: Some(own_id),
            swing: Some(SwingView {
                target: own_id,
                strike_in: Ticks::new(5),
            }),
            returning: false,
            held_for: Some(Ticks::new(10)),
            draw_wait: Some(Ticks::new(20)),
            engaged: true,
            aggressive: false,
            chasing: false,
        }],
        talents: vec![
            TalentView {
                slot: SlotId::of::<0>(),
                learned: Talents::default(),
                attribute_bonus: 0,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
            TalentView {
                slot: SlotId::of::<5>(),
                learned: Talents::default(),
                attribute_bonus: 0,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
            TalentView {
                slot: SlotId::of::<6>(),
                learned: Talents::default(),
                attribute_bonus: 0,
                may_learn: Some(Talents::default()),
                may_learn_attribute_bonus: Some(false),
            },
        ],
        tethers: vec![TetherView {
            id: EntityId::new(90, 1),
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
    assert_eq!(own.abilities[0].cooldown_left(), Ticks::new(120));
    assert_eq!(
        own.items[0].as_ref().unwrap().cooldown_left(),
        Ticks::new(90)
    );
    assert_eq!(own.items[0].as_ref().unwrap().mute_left(), Ticks::new(60));

    // Visible enemy cooldowns, mutes, and cast_rates MUST be zeroed/cleared.
    let enemy = rad.unit(enemy_vis_id).unwrap();
    assert_eq!(
        enemy.abilities[0].cooldown_left(),
        Ticks::ZERO,
        "enemy ability cooldown must never leak"
    );
    assert_eq!(
        enemy.items[0].as_ref().unwrap().cooldown_left(),
        Ticks::ZERO,
        "enemy item cooldown must never leak"
    );
    assert_eq!(
        enemy.items[0].as_ref().unwrap().mute_left(),
        Ticks::ZERO,
        "enemy item mute_left must never leak"
    );
    assert_eq!(
        enemy.town_portal.as_ref().unwrap().cooldown_left(),
        Ticks::ZERO,
        "enemy TP cooldown must never leak"
    );
    assert_eq!(
        enemy.town_portal.as_ref().unwrap().mute_left(),
        Ticks::ZERO,
        "enemy TP mute_left must never leak"
    );
    assert_eq!(enemy.cast_rates(), None, "enemy cast_rates must never leak");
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
        rad.player(SlotId::of::<6>()).unwrap().unit,
        None,
        "fogged enemy PlayerView::unit must be None"
    );
    assert!(
        !rad.talents.iter().any(|t| t.slot == SlotId::of::<6>()),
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

/// The trees on the map of the single supported build (`SUPPORTED_BUILD_NUM`).
fn trees_of_build(header_build: i32) -> usize {
    assert_eq!(
        header_build,
        dotaoss_dem_convert::SUPPORTED_BUILD_NUM,
        "only demo header build {} is supported (got {header_build})",
        dotaoss_dem_convert::SUPPORTED_BUILD_NUM
    );
    2_405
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
            let ServerMsg::Spectate(full) = msg else {
                continue;
            };
            for mars in full
                .view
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
            let ServerMsg::Spectate(full) = msg else {
                continue;
            };
            if let Some(ability) =
                full.view.units.iter().find_map(|unit| {
                    (unit.hero == Some(HeroId::SHADOW_DEMON)
                        && unit.items.iter().take(6).flatten().any(|item| {
                            item.id == ItemId::AETHER_LENS && item.mute_left().is_zero()
                        }))
                    .then(|| {
                        unit.abilities.iter().find(|ability| {
                            ability.id == AbilityId::DISRUPTION && ability.level == Some(4)
                        })
                    })
                    .flatten()
                })
            {
                assert_eq!(
                    ability.range(),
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
            let ServerMsg::Spectate(full) = msg else {
                continue;
            };
            if let Some(bear) = full.view.units.iter().find(|unit| {
                unit.kind == UnitKind::CreepHero
                    && unit
                        .items
                        .iter()
                        .take(6)
                        .flatten()
                        .filter(|item| item.id == ItemId::IRON_BRANCH && item.mute_left().is_zero())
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
            if let ServerMsg::Spectate(full) = msg
                && full
                    .view
                    .planted_trees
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
                } if unit.index() == 901 && tick == 2860 => found[2] = true,
                EventKind::AttackLaunched {
                    attacker,
                    target: Some(target),
                } if attacker.index() == 677 && target.index() == 673 && tick == 3410 => {
                    found[3] = true
                }
                EventKind::Missed { target, .. } if target.index() == 1530 && tick == 4720 => {
                    found[4] = true
                }
                EventKind::RuneDenied {
                    unit,
                    team: Team::Dire,
                    kind: dotaoss_proto::RuneKind::Regeneration,
                    at,
                } if unit.index() == 366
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
                } if unit.index() == 957 && hero.index() == 409 && tick == 15392 => found[6] = true,
                EventKind::GateWarped {
                    from,
                    to,
                    unit: Some(hero),
                } if from.index() == 1040
                    && to.index() == 1041
                    && hero.index() == 409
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
            if let ServerMsg::Spectate(full) = msg {
                let view = &full.view;
                if view.tick == Tick::new(2700) {
                    snapshots[0] = view
                        .stock
                        .iter()
                        .any(|s| s.item == dotaoss_proto::ItemId::OBSERVER_WARD)
                        && view.stock.iter().all(|s| {
                            dotaoss_core::item_def(s.item).is_some_and(|i| i.stock.is_some())
                        });
                }
                if view.tick == Tick::new(3000) {
                    snapshots[1] = view.units.iter().any(|u| {
                        u.id.index() == 901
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
                for step in &view.skipped_ticks {
                    check_events(&step.events, step.tick.index());
                }
                check_events(&full.events, full.tick.index());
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
                let ServerMsg::Spectate(full) = msg else {
                    continue;
                };
                if name == "banner-witness"
                    && let Some(banner) = full.view.units.iter().find(|u| {
                        u.id.index() == 1907 && u.kind == UnitKind::Banner && u.team == Team::Dire
                    })
                {
                    banner_site = Some(banner.pos);
                }
                let tick = full.tick.index();
                for event in full.events {
                    if let EventKind::ItemTaken { item, .. } = event {
                        private |= !dotaoss_core::item_def(item).is_some_and(|def| def.public_loot);
                    }
                    if name == "banner-witness" && tick == 56764 {
                        denied_while_dead |= matches!(event, EventKind::RuneDenied {
                            unit, team: Team::Radiant, kind: dotaoss_proto::RuneKind::Illusion, at,
                        } if unit.index() == 1356 && at == dotaoss_proto::Vec2::from_ints(7576, 10328));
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
                                by,
                                team: Team::Dire
                            } if by == SlotId::of::<5>()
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
                                slot,
                                landed: false
                            } if slot == SlotId::of::<7>()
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
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            let ServerMsg::Spectate(full) = msg else {
                continue;
            };
            let tick = full.tick.index();
            let Some(rad_scan) = full.view.scans.iter().find(|s| s.team == Team::Radiant) else {
                continue;
            };
            if let Some((start, at)) = scan {
                if let Some(radar) = rad_scan.radars.iter().find(|radar| radar.at == at) {
                    assert_eq!(radar.ticks_left.count(), 240 - (tick - start));
                } else {
                    assert!(
                        (240..=243).contains(&(tick - start)),
                        "Radiant Scan starting at {start} expired at {tick}"
                    );
                    return;
                }
            } else if (20_270..=20_282).contains(&tick)
                && let Some(radar) = rad_scan
                    .radars
                    .iter()
                    .find(|radar| radar.ticks_left == Ticks::new(240))
            {
                scan = Some((tick, radar.at));
            }
        }
        assert!(playback.error().is_none(), "scan witness playback failed");
    }
    panic!("Radiant Scan around tick 20276 did not complete");
}

#[test]
fn real_rune_pickup_names_the_seat_hero_and_per_hero_bounty_once() {
    use dotaoss_proto::{GoldWhy, HeroId, Payment, RuneKind};

    let Some((_work, mut playback)) = round_four_witness("9106106650", "rune") else {
        return;
    };
    let mut pick = Vec::new();
    let mut paid = Vec::new();
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            if let ServerMsg::Spectate(full) = msg {
                let tick = full.tick.index();
                if tick > 2710 {
                    assert_eq!(pick, [(2706, false, Some(40))]);
                    assert_eq!(
                        paid.len(),
                        5,
                        "Brewmaster's bounty rune pickup must pay all 5 allied seats via Paid(GoldWhy::Rune), got {paid:?}"
                    );
                    assert!(
                        paid.iter().all(|&(_, amount)| amount == 40),
                        "expected 40 gold Paid(GoldWhy::Rune) per allied seat, got {paid:?}"
                    );
                    return;
                }
                let brew = full
                    .view
                    .players
                    .iter()
                    .find(|player| player.hero == HeroId::BREWMASTER);
                let hero = brew.and_then(|player| player.unit);
                let brew_team = brew.map(|player| player.team);
                if (2700..=2710).contains(&tick) {
                    for event in full.events {
                        if let EventKind::RuneActivated {
                            unit,
                            kind: RuneKind::Bounty,
                            bottled,
                            gold,
                        } = event
                            && Some(unit) == hero
                        {
                            pick.push((tick, bottled, gold));
                        } else if let EventKind::Paid {
                            to,
                            team,
                            payment:
                                Payment::Gold {
                                    amount,
                                    why: GoldWhy::Rune,
                                    ..
                                },
                            ..
                        } = event
                            && Some(team) == brew_team
                        {
                            paid.push((to, amount));
                        }
                    }
                }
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
        tick: Some(Tick::new(1340)),
        from: Speaker::Seat(SlotId::of::<2>()),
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
                ServerMsg::Spectate(full) if full.tick > Tick::new(1350) => {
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
    let manta = EntityId::new(2577, 1);
    let mut projector = SideProjector::for_replay(Team::Radiant);
    let mut saw_manta_birth = false;
    while !playback.finished() {
        for msg in playback.read_messages_through(u32::MAX) {
            match msg {
                ServerMsg::MatchStart { info } => {
                    projector.set_statics(MatchGeometry::new(&info).unwrap())
                }
                ServerMsg::Spectate(full) if (37_028..37_896).contains(&full.tick.index()) => {
                    let view = &full.view;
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
                    let projected = projected_snapshot(&mut projector, view);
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
                ServerMsg::Spectate(full) if full.tick == Tick::new(37_896) => {
                    let view = &full.view;
                    assert!(saw_manta_birth);
                    assert!(view.unit(manta).is_none());
                    let conjure = view
                        .units
                        .iter()
                        .find(|unit| unit.id.index() == manta.index())
                        .expect("reused Source 2 slot");
                    assert!(conjure.id.generation() > manta.generation());
                    let projected = projected_snapshot(&mut projector, view);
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
                    if (27_304..=27_308).contains(&tick.index()) || tick == Tick::new(29_290) =>
                {
                    for order in orders {
                        if Some(order.slot) == morphling
                            && matches!(
                                order.order,
                                dotaoss_proto::RecordedOrder::Unit {
                                    order: Order::Sell { slot },
                                    ..
                                } if slot == dotaoss_proto::ItemSlot::of::<7>()
                            )
                        {
                            observed.push(tick.index());
                        }
                    }
                }
                ServerMsg::Spectate(full) if full.tick == Tick::new(29_290) => {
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
    let mut trees = Vec::new();
    for run in [&first, &second] {
        let report = convert_batch(run, &options).expect("batch conversion");
        trees.clear();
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
            trees.push(trees_of_build(stats.build_num));
        }
    }

    for (((_, first), (_, second)), trees) in first.iter().zip(&second).zip(trees) {
        for ext in ["drp", "meta"] {
            let a = sha256(&first.with_extension(ext));
            let b = sha256(&second.with_extension(ext));
            eprintln!(
                "{:?} {ext} SHA-256 first={a} second={b}",
                first.file_stem().unwrap()
            );
            assert_eq!(a, b, "nondeterministic {ext} for {first:?}");
        }
        validate_drp_end_to_end(first, Some(&first.with_extension("meta")), trees);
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
            if let ServerMsg::Spectate(full) = message {
                let tick = full.tick.index();
                if tick == FROZEN_TICK
                    && let Some(pause) = full.view.pause
                {
                    if pause.resume_countdown.is_zero() {
                        paused = true;
                    } else {
                        assert!(paused, "the terminal pause must precede resume");
                        resumed = true;
                    }
                    continue;
                }
                if paused && !resumed {
                    panic!(
                        "snapshot {:?} advanced during the terminal freeze",
                        full.tick
                    );
                }
                for event in full.events {
                    if let EventKind::StructureDestroyed {
                        unit,
                        team,
                        kind: UnitKind::Ancient,
                        ..
                    } = event
                    {
                        assert!(resumed, "Ancient death must follow the terminal resume");
                        assert!(ancient.replace((tick, team, unit.index())).is_none());
                    }
                }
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
            let ServerMsg::Spectate(full) = message else {
                continue;
            };
            let tick = full.tick.index();
            for event in full.events {
                if let EventKind::Died { unit, killer, .. } = event
                    && unit.index() == victim
                {
                    deaths.push((tick, killer.map(|unit| unit.index())));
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
            // A siege creep's shot.
            (12364, Some(2079)),
            (16638, Some(308)),
            // A treant the hero 308 called.
            (22748, Some(2437)),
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
            let ServerMsg::Spectate(full) = message else {
                continue;
            };
            let tick = full.tick.index();
            for event in full.events {
                if let EventKind::StructureDestroyed {
                    unit,
                    team: Team::Radiant,
                    kind: UnitKind::Barracks,
                    ..
                } = event
                {
                    barracks.push((tick, unit.index()));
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
    let mut boundary_gold: BTreeMap<u8, i32> = BTreeMap::new();
    while !playback.finished() {
        for message in playback.read_messages_through(u32::MAX) {
            let ServerMsg::Spectate(full) = message else {
                continue;
            };
            let tick = full.tick.index();
            for event in full.events {
                match event {
                    EventKind::Died { unit, killer, .. } if unit.index() == victim => {
                        deaths += 1;
                        if tick == death_tick {
                            assert!(at_boundary.replace(killer).is_none());
                        }
                    }
                    EventKind::Paid {
                        to,
                        payment: dotaoss_proto::Payment::Gold { amount, .. },
                        ..
                    } if tick == death_tick => {
                        *boundary_gold.entry(to.index()).or_default() += amount;
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(
        playback.error().is_none(),
        "paused hero death witness playback failed"
    );
    let killer = at_boundary.expect("the hero's death at the freeze boundary");
    assert_eq!(deaths, expected_deaths, "each real death must appear once");
    assert_eq!(killer.map(|unit| unit.index()), Some(expected_killer));
    assert_eq!(boundary_gold, BTreeMap::from(expected_gold));
}
