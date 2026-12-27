//! Deterministic host tests migrating `reserved`, `lobby_close`, `permanent_leave`,
//! `match_lifecycle/{pause, captains_mode, pick_leave}` onto `MemoryHost` + `MonoTime`.

use std::collections::BTreeSet;
use std::time::Duration;

use dotaoss_core::{CM_DRAFT_ORDER, CaptainsModeConfig, DOTA_ID, DraftAction as CmRuleAction};
use dotaoss_proto::{
    Audience, Body, CaptainsModePhase, ClientMsg, DraftAction, HeroId, MatchAction, MatchLeave,
    Order, PickPhase, PlayerId, RejectReason, Role, RulePreset, SeatKey, ServerMsg, SlotId, Team,
    Tick, Vec2,
};
use dotaoss_testkit::host::{
    MatchEnd, MemoryHost, OrderDelay, check_opts, drain_replies, extract_welcome, send_msg,
};

use crate::{
    KEYS, REFEREE, TICK, assert_refused, connect_and_hello, join_bot, last_snapshot, make_lockstep,
    move_order, opts, reserved_opts, reserved_seat, say, start_lockstep_match, step_lockstep,
};

#[test]
fn reserved_admission_keys_roles_and_spectator_caps() {
    let mut o = reserved_opts(201);
    o.max_spectators_per_seat = 2;
    let mut host = MemoryHost::new(o).expect("host");

    for (role, key) in [
        (Role::Bot, None),
        (Role::Player, Some(SeatKey([3; 32]))),
        (Role::Spectator, None),
        (Role::Spectator, Some(REFEREE)),
        (Role::Referee, Some(KEYS[0])),
        (Role::Referee, None),
    ] {
        let p = connect_and_hello(&mut host, role, "bad", key);
        assert_refused(&mut host, p, RejectReason::NotAdmitted);
        host.disconnect(p);
    }

    // Per-seat spectator cap: 2 allowed on KEYS[0], 3rd refused, KEYS[1] has its own quota, seat itself exempt.
    let w1 = connect_and_hello(&mut host, Role::Spectator, "w1", Some(KEYS[0]));
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, w1)).map(|(s, _)| s),
        Some(None)
    );
    let w2 = connect_and_hello(&mut host, Role::Spectator, "w2", Some(KEYS[0]));
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, w2)).map(|(s, _)| s),
        Some(None)
    );
    let w3 = connect_and_hello(&mut host, Role::Spectator, "w3", Some(KEYS[0]));
    assert_refused(&mut host, w3, RejectReason::NotAdmitted);
    host.disconnect(w3);

    let other_w = connect_and_hello(&mut host, Role::Spectator, "w4", Some(KEYS[1]));
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, other_w)).map(|(s, _)| s),
        Some(None)
    );
    let p0 = connect_and_hello(&mut host, Role::Bot, "p0", Some(KEYS[0]));
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, p0)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );

    // Dropping w1 frees a spectator slot without telling p0 about it.
    host.rst(w1);
    let w5 = connect_and_hello(&mut host, Role::Spectator, "w5", Some(KEYS[0]));
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, w5)).map(|(s, _)| s),
        Some(None)
    );
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    let p0_msgs = drain_replies(&mut host, p0);
    assert!(
        !p0_msgs
            .iter()
            .any(|m| matches!(m, ServerMsg::ParticipantLeft { .. }))
    );

    // Reserved kind enforces Bot vs Player.
    let mut ko = reserved_opts(202);
    ko.reserved[0].kind = Some(Role::Bot);
    let mut kh = MemoryHost::new(ko).expect("kh");
    let human = connect_and_hello(&mut kh, Role::Player, "h", Some(KEYS[0]));
    assert_refused(&mut kh, human, RejectReason::NotAdmitted);
    kh.disconnect(human);
    let bot = connect_and_hello(&mut kh, Role::Bot, "b", Some(KEYS[0]));
    assert_eq!(
        extract_welcome(&drain_replies(&mut kh, bot)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );
}

#[test]
fn reserved_spectator_sees_own_seat_orders_only_and_lone_seat_plays_on() {
    let mut host = MemoryHost::new(make_lockstep(reserved_opts(203))).expect("host");
    let (p0, _, _) = join_bot(&mut host, "a", Some(KEYS[0]), HeroId::PUDGE, true);
    let (p1, _, _) = join_bot(&mut host, "b", Some(KEYS[1]), HeroId::SHADOW_FIEND, true);
    let _ = start_lockstep_match(&mut host, &[p0, p1]);

    let w = connect_and_hello(&mut host, Role::Spectator, "w", Some(KEYS[0]));
    let _ = drain_replies(&mut host, w);
    send_msg(
        &mut host,
        w,
        &ClientMsg::ViewAs {
            seat: Some(dotaoss_proto::SeatSlot::of::<1>()),
        },
    );
    send_msg(&mut host, p0, &move_order(1, 1000, 1001));
    send_msg(&mut host, p1, &move_order(1, 2000, 2001));
    step_lockstep(&mut host, &[p0, p1], 1);
    let w_msgs = drain_replies(&mut host, w);
    let orders: Vec<_> = w_msgs
        .iter()
        .filter_map(|m| match m {
            ServerMsg::Orders { orders, .. } => Some(orders.as_slice()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(!orders.is_empty());
    assert!(orders.iter().all(|o| o.slot == SlotId::of::<0>()));
    assert_eq!(
        last_snapshot(&w_msgs).expect("snap").viewer,
        Some(Team::Radiant)
    );

    // Lone reserved seat on SoloMid plays on with empty opponent.
    let mut lo = reserved_opts(204);
    lo.reserved.truncate(1);
    lo.referee_key = None;
    lo.map = DOTA_ID;
    lo.rules = RulePreset::SoloMid;
    let mut lh = MemoryHost::new(lo).expect("lh");
    let (solo, _, _) = join_bot(&mut lh, "solo", Some(KEYS[0]), HeroId::SHADOW_FIEND, true);
    assert!(lh.advance(Duration::ZERO).expect("start").is_none());
    for _ in 0..40 {
        assert!(lh.advance(TICK).expect("tick").is_none());
        let msgs = drain_replies(&mut lh, solo);
        assert!(
            !msgs
                .iter()
                .any(|m| matches!(m, ServerMsg::MatchOver { .. }))
        );
    }
}

#[test]
fn permanent_leave_revokes_keys_blocks_open_socket_and_forfeits_cleanly() {
    for reserved in [true, false] {
        let mut o = make_lockstep(opts(205));
        o.players = 3;
        o.empty_after = Some(Duration::ZERO);
        if reserved {
            o.reserved = vec![
                reserved_seat(KEYS[0], "r0", Team::Radiant),
                reserved_seat(KEYS[1], "d1", Team::Dire),
                reserved_seat(KEYS[2], "r2", Team::Radiant),
            ];
        }
        let mut host = MemoryHost::new(o).expect("host");
        let k0 = reserved.then_some(KEYS[0]);
        let k1 = reserved.then_some(KEYS[1]);
        let k2 = reserved.then_some(KEYS[2]);
        let (p0, _, r0) = join_bot(&mut host, "r0", k0, HeroId::SHADOW_FIEND, true);
        let (p1, _, r1) = join_bot(&mut host, "d1", k1, HeroId::SHADOW_FIEND, true);
        let (p2, _, _) = join_bot(&mut host, "r2", k2, HeroId::SHADOW_FIEND, true);
        let _ = start_lockstep_match(&mut host, &[p0, p1, p2]);

        // Seat 0 sends Leave followed by a buy order and chat on its still-open connection.
        send_msg(&mut host, p0, &ClientMsg::Match(MatchAction::Leave));
        send_msg(
            &mut host,
            p0,
            &ClientMsg::Order {
                seq: 77,
                unit: None,
                order: Order::Buy {
                    item: dotaoss_proto::ItemId::BOOTS,
                },
                seen: Some(Tick::new(1)),
                queue: dotaoss_proto::QueueMode::Now,
                layout: None,
            },
        );
        send_msg(&mut host, p0, &say(Audience::All, "after leaving"));

        // Survivors advance ticks without needing Ack from departed seat 0.
        let t2 = step_lockstep(&mut host, &[p1, p2], 1);
        assert_eq!(last_snapshot(&t2[1]).expect("t2").tick, Tick::new(2));
        let hero0 = last_snapshot(&t2[1])
            .expect("t2")
            .player(SlotId::of::<0>())
            .expect("p0")
            .unit
            .expect("hero0");
        assert!(
            last_snapshot(&t2[1])
                .expect("t2")
                .unit(hero0)
                .expect("u0")
                .items
                .iter()
                .all(Option::is_none),
            "abandoned seat cannot buy on open connection"
        );
        assert!(!t2[1].iter().any(|m| matches!(
            m,
            ServerMsg::Heard(h) if h.line.body == Body::Text("after leaving".into())
        )));

        // Departed key cannot watch or reclaim (unreserved); healthy seat key can still watch!
        let w_bad = connect_and_hello(&mut host, Role::Spectator, "w_bad", Some(r0));
        assert_refused(&mut host, w_bad, RejectReason::NotAdmitted);
        host.disconnect(w_bad);
        let reclaim_bad = connect_and_hello(&mut host, Role::Bot, "reclaim_bad", Some(r0));
        assert_refused(&mut host, reclaim_bad, RejectReason::NotAdmitted);
        host.disconnect(reclaim_bad);
        let w_ok = connect_and_hello(&mut host, Role::Spectator, "w_ok", Some(r1));
        assert_eq!(
            extract_welcome(&drain_replies(&mut host, w_ok)).map(|(s, _)| s),
            Some(None)
        );
        host.rst(w_ok);

        // Disconnecting survivors leaves only the abandoned open socket: match must abandon immediately!
        host.rst(p1);
        host.rst(p2);
        let end = host
            .advance(Duration::ZERO)
            .expect("abandon")
            .expect("abandoned");
        assert_eq!(
            end,
            MatchEnd::Abandoned {
                leaves: vec![MatchLeave {
                    slot: SlotId::of::<0>(),
                    tick: Tick::new(1),
                }],
                absent: Vec::new(),
            }
        );
        host.rst(p0);
    }

    // Keyless seat leaving forfeits against a dummy seat.
    let mut d_opts = make_lockstep(opts(206));
    d_opts.dummy_seat = true;
    let mut dh = MemoryHost::new(d_opts).expect("dh");
    let (solo, slot, _) = join_bot(&mut dh, "leaver", None, HeroId::SHADOW_FIEND, true);
    let _ = start_lockstep_match(&mut dh, &[solo]);
    send_msg(&mut dh, solo, &ClientMsg::Match(MatchAction::Leave));
    let end = dh.advance(Duration::ZERO).expect("forfeit").expect("over");
    assert!(matches!(
        end,
        MatchEnd::Over {
            winner: Team::Dire,
            left: Some(left),
            ..
        } if SlotId::new(left) == Some(slot)
    ));
}

#[test]
fn leave_during_picks_or_queued_behind_last_ready_cancels_match() {
    // 1. MatchAction::Leave queued behind SetReady(true) before lobby closes -> Cancelled, NOT forfeited!
    let mut host = MemoryHost::new(opts(207)).expect("host");
    let (p0, _, _) = join_bot(&mut host, "ready", None, HeroId::SHADOW_FIEND, true);
    let (p1, _, _) = join_bot(&mut host, "leaves", None, HeroId::SHADOW_FIEND, false);
    {
        let pipe = host.pipe_mut(p1).expect("p1");
        pipe.queue_msg(&ClientMsg::Draft(DraftAction::SetReady(true)))
            .expect("ready");
        pipe.queue_msg(&ClientMsg::Match(MatchAction::Leave))
            .expect("leave");
    }
    host.pump_all(p1);
    let end = host
        .advance(Duration::ZERO)
        .expect("cancel")
        .expect("abandoned");
    assert_eq!(
        end,
        MatchEnd::Abandoned {
            leaves: vec![MatchLeave {
                slot: SlotId::of::<1>(),
                tick: Tick::ZERO,
            }],
            absent: Vec::new(),
        }
    );
    assert!(
        !drain_replies(&mut host, p0)
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. }))
    );

    // 2. Disconnect + rejoin + MatchAction::Leave during picks cancels match cleanly (even with queued Hello).
    let mut h2 = MemoryHost::new(reserved_opts(208)).expect("h2");
    let (stayer, _, _) = join_bot(&mut h2, "stays", Some(KEYS[1]), HeroId::SHADOW_FIEND, false);
    let (leaver, _, _) = join_bot(
        &mut h2,
        "leaves",
        Some(KEYS[0]),
        HeroId::SHADOW_FIEND,
        false,
    );
    h2.rst(leaver);
    let back = connect_and_hello(&mut h2, Role::Player, "leaves", Some(KEYS[0]));
    let _ = drain_replies(&mut h2, back);
    {
        let pipe = h2.pipe_mut(back).expect("back");
        pipe.queue_msg(&ClientMsg::Match(MatchAction::Leave))
            .expect("leave");
        pipe.queue_msg(&ClientMsg::hello(Role::Player, "again", Some(KEYS[0])))
            .expect("hello");
    }
    h2.pump_all(back);
    let end2 = h2
        .advance(Duration::ZERO)
        .expect("cancel")
        .expect("abandoned");
    assert_eq!(
        end2,
        MatchEnd::Abandoned {
            leaves: vec![MatchLeave {
                slot: SlotId::of::<0>(),
                tick: Tick::ZERO,
            }],
            absent: Vec::new(),
        }
    );
    assert!(
        !drain_replies(&mut h2, stayer)
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. }))
    );
}

#[test]
fn wire_pause_early_ban_dummy_exclusion_reconnect_lock_and_episode_reuse() {
    // 1. Early 3:00 pause ban + dummy_seat never bypasses it.
    let mut d_opts = opts(209);
    d_opts.dummy_seat = true;
    let mut dh = MemoryHost::new(d_opts).expect("dh");
    let (p0, _, _) = join_bot(&mut dh, "r", None, HeroId::AXE, true);
    assert!(dh.advance(Duration::ZERO).expect("start").is_none());
    assert!(dh.advance(TICK).expect("t1").is_none());
    let _ = drain_replies(&mut dh, p0);
    send_msg(&mut dh, p0, &ClientMsg::Match(MatchAction::Pause));
    for _ in 0..5 {
        assert!(dh.advance(TICK).expect("tick").is_none());
        let msgs = drain_replies(&mut dh, p0);
        assert!(
            !msgs
                .iter()
                .any(|m| matches!(m, ServerMsg::Tick(rec) if rec.view.pause.is_some())),
            "dummy seat must not bypass early pause ban"
        );
    }

    // 2. 4-seat lockstep: disconnect lock (30s) -> order rejected NotReady -> reconnect shrinks to <=150
    //    -> unpause countdown (3s) -> second teammate disconnect reuses original episode deadline!
    let mut o4 = make_lockstep(opts(210));
    o4.players = 4;
    o4.reserved = vec![
        reserved_seat(SeatKey([11; 32]), "r0", Team::Radiant),
        reserved_seat(SeatKey([12; 32]), "d1", Team::Dire),
        reserved_seat(SeatKey([13; 32]), "r2", Team::Radiant),
        reserved_seat(SeatKey([14; 32]), "r3", Team::Radiant),
    ];
    let mut h4 = MemoryHost::new(o4).expect("h4");
    let (r0, _, _) = join_bot(
        &mut h4,
        "r0",
        Some(SeatKey([11; 32])),
        HeroId::SHADOW_FIEND,
        true,
    );
    let (d1, _, _) = join_bot(
        &mut h4,
        "d1",
        Some(SeatKey([12; 32])),
        HeroId::SHADOW_FIEND,
        true,
    );
    let (r2, _, _) = join_bot(
        &mut h4,
        "r2",
        Some(SeatKey([13; 32])),
        HeroId::SHADOW_FIEND,
        true,
    );
    let (r3, _, _) = join_bot(
        &mut h4,
        "r3",
        Some(SeatKey([14; 32])),
        HeroId::SHADOW_FIEND,
        true,
    );
    let _ = start_lockstep_match(&mut h4, &[r0, d1, r2, r3]);

    // r0 disconnects; r2 pauses -> enemy d1 sees 900-tick lock, orders rejected NotReady.
    h4.rst(r0);
    send_msg(&mut h4, r2, &ClientMsg::Match(MatchAction::Pause));
    assert!(
        h4.advance(Duration::ZERO)
            .expect("pause broadcast")
            .is_none()
    );
    let lock1 = drain_replies(&mut h4, d1)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::Tick(rec) => rec.view.pause.map(|p| p.unpause_lock.count()),
            _ => None,
        })
        .expect("pause changed");
    assert_eq!(lock1, 900);

    send_msg(
        &mut h4,
        d1,
        &ClientMsg::Order {
            seq: 77,
            unit: None,
            order: Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(500, 500)),
            },
            seen: Some(Tick::new(1)),
            queue: dotaoss_proto::QueueMode::Now,
            layout: None,
        },
    );
    assert!(
        drain_replies(&mut h4, d1).contains(&ServerMsg::OrderRejected {
            seq: 77,
            reason: RejectReason::NotReady,
        })
    );

    // r0 reconnects during pause -> enemy lock drops to <= 150 ticks.
    let r0_back = connect_and_hello(&mut h4, Role::Bot, "r0", Some(SeatKey([11; 32])));
    assert!(
        h4.advance(Duration::ZERO)
            .expect("unlock broadcast")
            .is_none()
    );
    let r0_msgs = drain_replies(&mut h4, r0_back);
    assert!(r0_msgs.iter().any(|m| matches!(
        m,
        ServerMsg::Tick(rec) if rec.view.pause.is_some_and(|pause| pause.unpause_lock.count() <= 150)
    )));
    assert!(drain_replies(&mut h4, d1).iter().any(|m| matches!(
        m,
        ServerMsg::Tick(rec) if rec.view.pause.is_some_and(|pause| pause.unpause_lock.count() <= 150)
    )));
    // Drop r0 again so disconnect episode remains active across unpause -> tick 2 -> second disconnect.
    h4.rst(r0_back);

    // Advance 30 host ticks (1s min pause), ally r2 unpauses, advance 90 host ticks (3s countdown) -> tick 2.
    for _ in 0..30 {
        assert!(h4.advance(TICK).expect("min pause").is_none());
    }
    send_msg(&mut h4, r2, &ClientMsg::Match(MatchAction::Unpause));
    assert!(
        h4.advance(Duration::ZERO)
            .expect("unpause broadcast")
            .is_none()
    );
    assert!(drain_replies(&mut h4, d1).iter().any(|m| matches!(
        m,
        ServerMsg::Tick(rec) if rec.view.pause.is_some_and(|pause| !pause.resume_countdown.is_zero())
    )));
    for _ in 0..90 {
        assert!(h4.advance(TICK).expect("resume").is_none());
    }
    let _ = drain_replies(&mut h4, d1);
    let _ = drain_replies(&mut h4, r2);
    let _ = drain_replies(&mut h4, r3);
    let t2 = step_lockstep(&mut h4, &[d1, r2, r3], 1);
    assert_eq!(last_snapshot(&t2[0]).expect("t2").tick, Tick::new(2));

    // Second teammate r2 disconnects and r3 re-pauses: episode lock must be <= 820 (never reset to 900!).
    h4.rst(r2);
    send_msg(&mut h4, r3, &ClientMsg::Match(MatchAction::Pause));
    assert!(
        h4.advance(Duration::ZERO)
            .expect("re-pause broadcast")
            .is_none()
    );
    let lock2 = drain_replies(&mut h4, d1)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::Tick(rec) if rec.tick == Tick::new(2) => {
                rec.view.pause.map(|p| p.unpause_lock.count())
            }
            _ => None,
        })
        .expect("re-pause");
    assert!(lock2 > 0 && lock2 <= 820, "reused episode lock: {lock2}");
}

#[test]
fn captains_mode_over_wire_manual_and_timeout_auto_draft() {
    // 1. Full 10-seat Captains Mode draft over MemoryHost wire protocol.
    let mut o = make_lockstep(opts(211));
    o.map = DOTA_ID;
    o.rules = RulePreset::CaptainsMode;
    o.players = 10;
    o.same_heroes = false;
    let mut host =
        MemoryHost::new_captains_mode(o.clone(), CaptainsModeConfig::standard(Team::Radiant))
            .expect("cm host");

    let mut peers = Vec::new();
    let mut slots = Vec::new();
    for i in 0..10 {
        let p = connect_and_hello(&mut host, Role::Bot, &format!("cm_{i}"), None);
        let (slot, _) = extract_welcome(&drain_replies(&mut host, p)).expect("welcome");
        peers.push(p);
        slots.push(slot.expect("slot"));
    }
    assert!(host.advance(Duration::ZERO).expect("enter cm").is_none());
    let init_cm = drain_replies(&mut host, peers[0])
        .into_iter()
        .rev()
        .find_map(|m| match m {
            ServerMsg::LobbyState { pick, .. } => match *pick {
                PickPhase::CaptainsMode(cm) => Some(cm),
                _ => None,
            },
            _ => None,
        })
        .expect("cm lobby state");
    assert_eq!(init_cm.phase, CaptainsModePhase::CaptainPick);

    // Radiant slots: 0, 2, 4, 6, 8; Dire slots: 1, 3, 5, 7, 9.
    send_msg(
        &mut host,
        peers[0],
        &ClientMsg::Draft(DraftAction::SetCaptain(
            slots[0].seat().expect("valid seat"),
        )),
    );
    send_msg(
        &mut host,
        peers[1],
        &ClientMsg::Draft(DraftAction::SetCaptain(
            slots[1].seat().expect("valid seat"),
        )),
    );
    let mut rad_picks = Vec::new();
    let mut dire_picks = Vec::new();
    for (idx, step_def) in CM_DRAFT_ORDER.iter().enumerate() {
        let team = step_def.side.team(Team::Radiant);
        let cap = if team == Team::Radiant {
            peers[0]
        } else {
            peers[1]
        };
        let hero = HeroId(idx as u16);
        match step_def.action {
            CmRuleAction::Ban(_) => {
                send_msg(&mut host, cap, &ClientMsg::Draft(DraftAction::Ban(hero)));
            }
            CmRuleAction::Pick(_) => {
                send_msg(&mut host, cap, &ClientMsg::Draft(DraftAction::Draft(hero)));
                if team == Team::Radiant {
                    rad_picks.push(hero);
                } else {
                    dire_picks.push(hero);
                }
            }
        }
    }
    for (i, &hero) in rad_picks.iter().enumerate() {
        send_msg(
            &mut host,
            peers[i * 2],
            &ClientMsg::Draft(DraftAction::PickHero(hero)),
        );
    }
    for (i, &hero) in dire_picks.iter().enumerate() {
        send_msg(
            &mut host,
            peers[i * 2 + 1],
            &ClientMsg::Draft(DraftAction::PickHero(hero)),
        );
    }
    let opening = start_lockstep_match(&mut host, &peers);
    let info = opening[0]
        .iter()
        .find_map(|m| match m {
            ServerMsg::MatchStart { info } => Some(info),
            _ => None,
        })
        .expect("MatchStart");
    assert_eq!(info.rules.preset, RulePreset::CaptainsMode);
    assert_eq!(info.picks.len(), 10);
    assert_eq!(last_snapshot(&opening[0]).expect("t1").tick, Tick::new(1));

    // 2. Timeout auto-draft over MemoryHost (zero manual inputs, exact host-tick timers).
    let fast_cfg = CaptainsModeConfig {
        first_pick: Team::Dire,
        intro_ms: 0,
        captain_pick_ms: 100,
        ban_phase1_ms: 100,
        ban_later_ms: 100,
        pick_ms: 100,
        reserve_ms: 100,
        hero_assign_ms: 100,
    };
    let mut th = MemoryHost::new_captains_mode(o, fast_cfg).expect("timeout cm");
    let t_peers: Vec<PlayerId> = (0..10)
        .map(|i| {
            let p = connect_and_hello(&mut th, Role::Bot, &format!("t_{i}"), None);
            let _ = drain_replies(&mut th, p);
            p
        })
        .collect();
    let mut info2 = None;
    for _ in 0..400 {
        assert!(th.advance(TICK).expect("cm tick").is_none());
        for m in drain_replies(&mut th, t_peers[0]) {
            match m {
                ServerMsg::LobbyState { pick, .. } => {
                    if let PickPhase::CaptainsMode(cm) = *pick {
                        assert!(cm.bans.is_empty(), "timed-out bans skipped");
                    }
                }
                ServerMsg::MatchStart { info } => info2 = Some(info),
                _ => {}
            }
        }
        if info2.is_some() {
            break;
        }
    }
    let info2 = info2.expect("timeout CM started");
    let unique: BTreeSet<HeroId> = info2.picks.iter().map(|p| p.hero).collect();
    assert_eq!(unique.len(), 10);
}

#[test]
fn check_opts_rejects_invalid_configurations() {
    let mut o = opts(212);
    o.order_delays = vec![OrderDelay { base: 1, jitter: 0 }; 3];
    assert_eq!(
        check_opts(&o),
        Err("3 order delays for 2 seats; give one for all or one per seat".to_owned())
    );

    let mut o2 = opts(213);
    o2.heroes = Some(vec![HeroId::PUDGE; dotaoss_core::HEROES.len() + 1]);
    assert_eq!(
        check_opts(&o2),
        Err(format!(
            "the allowed heroes name hero {} twice",
            HeroId::PUDGE.0
        ))
    );

    let mut o3 = opts(214);
    o3.reserved = vec![reserved_seat(KEYS[0], "bad", Team::Neutral)];
    assert!(check_opts(&o3).is_err());

    // More than 10 seats (either open `players` or `reserved`) are refused with options.
    let mut o5 = opts(216);
    o5.players = 11;
    assert!(check_opts(&o5).is_err(), "players=11 must be refused");

    let mut o6 = opts(217);
    o6.reserved = (0..11u8)
        .map(|i| {
            reserved_seat(
                SeatKey([100 + i; 32]),
                &format!("s{i}"),
                if i < 6 { Team::Radiant } else { Team::Dire },
            )
        })
        .collect();
    assert!(
        check_opts(&o6).is_err(),
        "11 reserved seats must be refused"
    );
}

#[test]
fn late_joining_reserved_seat_counts_as_disconnected_for_pause_rules_and_same_window_leave_does_not()
 {
    // P1-1: a player who misses match start (seated_at_start == false), joins mid-match, and later
    // disconnects MUST unlock early pre-3:00 pause and arm the 30s enemy unpause lock.
    let mut o = make_lockstep(opts(220));
    o.players = 3;
    o.reserved = vec![
        reserved_seat(KEYS[0], "late_r0", Team::Radiant),
        reserved_seat(KEYS[1], "r1", Team::Radiant),
        reserved_seat(KEYS[2], "d2", Team::Dire),
    ];
    o.start_after = Some(Duration::from_millis(300));
    let mut host = MemoryHost::new(o).expect("host");
    let (r1, _, _) = join_bot(&mut host, "r1", Some(KEYS[1]), HeroId::SHADOW_FIEND, true);
    let (d2, _, _) = join_bot(&mut host, "d2", Some(KEYS[2]), HeroId::SHADOW_FIEND, true);
    // Start after deadline without r0 holding its seat at match start!
    assert!(
        host.advance(Duration::from_millis(300))
            .expect("deadline start")
            .is_none()
    );
    assert!(host.advance(Duration::ZERO).expect("tick 1").is_none());
    let _ = drain_replies(&mut host, r1);
    let _ = drain_replies(&mut host, d2);

    // Before r0 ever joins, early 3:00 pause ban still applies (never-joined seat != disconnected).
    send_msg(&mut host, r1, &ClientMsg::Match(MatchAction::Pause));
    let _ = step_lockstep(&mut host, &[r1, d2], 1);
    assert!(
        !drain_replies(&mut host, d2)
            .iter()
            .any(|m| matches!(m, ServerMsg::Tick(rec) if rec.view.pause.is_some())),
        "never-joined seat must not bypass early pause ban"
    );

    // r0 joins late mid-match with its reserved key, then disconnects.
    let r0 = connect_and_hello(&mut host, Role::Bot, "late_r0", Some(KEYS[0]));
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, r0)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );
    host.rst(r0);

    // Now r1 pauses before 3:00 -> succeeds AND enemy d2 sees full 900-tick (30s) disconnect lock!
    send_msg(&mut host, r1, &ClientMsg::Match(MatchAction::Pause));
    assert!(host.advance(Duration::ZERO).expect("pause").is_none());
    let lock = drain_replies(&mut host, d2)
        .into_iter()
        .find_map(|m| match m {
            ServerMsg::Tick(rec) => rec.view.pause.map(|p| p.unpause_lock.count()),
            _ => None,
        })
        .expect("late-join disconnect must allow pre-3:00 pause");
    assert_eq!(lock, 900, "enemy must face full 30s disconnect lock");

    // P2-1: Leave + hang-up in the same gather window before 3:00 must NOT allow a teammate
    // to bypass the 3:00 early pause ban.
    let mut o2 = make_lockstep(opts(221));
    o2.players = 3;
    o2.reserved = vec![
        reserved_seat(KEYS[0], "leaver", Team::Radiant),
        reserved_seat(KEYS[1], "ally", Team::Radiant),
        reserved_seat(KEYS[2], "enemy", Team::Dire),
    ];
    let mut h2 = MemoryHost::new(o2).expect("h2");
    let (l0, _, _) = join_bot(&mut h2, "leaver", Some(KEYS[0]), HeroId::AXE, true);
    let (ally, _, _) = join_bot(&mut h2, "ally", Some(KEYS[1]), HeroId::SVEN, true);
    let (enemy, _, _) = join_bot(&mut h2, "enemy", Some(KEYS[2]), HeroId::LINA, true);
    let _ = start_lockstep_match(&mut h2, &[l0, ally, enemy]);

    // Same gather window: Leave, immediate hang-up, and ally Pause before any tick_turn runs!
    send_msg(&mut h2, l0, &ClientMsg::Match(MatchAction::Leave));
    h2.rst(l0);
    send_msg(&mut h2, ally, &ClientMsg::Match(MatchAction::Pause));
    let msgs = step_lockstep(&mut h2, &[ally, enemy], 1);
    assert!(
        !msgs[1]
            .iter()
            .any(|m| matches!(m, ServerMsg::Tick(rec) if rec.view.pause.is_some())),
        "leaver who hung up in same gather window must not bypass 3:00 pause ban"
    );
}

#[test]
fn referee_receives_match_result_but_zero_snapshots_events_or_orders() {
    let mut host = MemoryHost::new(make_lockstep(reserved_opts(222))).expect("host");
    let referee = connect_and_hello(&mut host, Role::Referee, "ref", Some(REFEREE));
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, referee)).map(|(s, _)| s),
        Some(None)
    );
    let (p0, _, _) = join_bot(&mut host, "zero", Some(KEYS[0]), HeroId::AXE, true);
    let (p1, _, _) = join_bot(&mut host, "one", Some(KEYS[1]), HeroId::SVEN, true);
    let _ = start_lockstep_match(&mut host, &[p0, p1]);
    let _ = step_lockstep(&mut host, &[p0, p1], 1);
    send_msg(&mut host, p0, &ClientMsg::Match(MatchAction::Leave));
    send_msg(&mut host, p1, &ClientMsg::Ack { tick: Tick::new(2) });
    let end = host
        .advance(Duration::ZERO)
        .expect("forfeit")
        .expect("MatchEnd::Over");
    assert!(matches!(
        end,
        MatchEnd::Over {
            winner: Team::Dire,
            ..
        }
    ));

    let ref_msgs = drain_replies(&mut host, referee);
    assert!(
        ref_msgs
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. })),
        "referee must receive MatchStart"
    );
    assert!(
        ref_msgs.iter().any(|m| matches!(
            m,
            ServerMsg::MatchOver {
                winner: Team::Dire,
                ..
            }
        )),
        "referee must receive MatchOver"
    );
    assert!(
        !ref_msgs.iter().any(|m| matches!(
            m,
            ServerMsg::Tick(_) | ServerMsg::Spectate(_) | ServerMsg::Orders { .. }
        )),
        "referee must receive zero snapshots, events, or orders: {ref_msgs:?}"
    );
}
