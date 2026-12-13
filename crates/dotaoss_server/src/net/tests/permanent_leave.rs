//! A permanent departure revokes seat-key admission for both reservation modes.
use super::*;
use crate::lobby::ReservedSeat;
use dotaoss_proto::SeatKey;

#[test]
fn a_departed_claim_key_cannot_reclaim_or_open_a_fogged_spectator_view() {
    assert_revoked(false);
}

#[test]
fn a_departed_reserved_key_cannot_reclaim_or_open_a_fogged_spectator_view() {
    assert_revoked(true);
}

fn running_three(
    reserved: bool,
    spectators: Spectators,
) -> (RunningServer, Vec<TestClient>, [SeatKey; 3]) {
    let keys = [SeatKey([1; 32]), SeatKey([2; 32]), SeatKey([3; 32])];
    let mut opts = realtime(5);
    opts.players = 3;
    opts.spectators = spectators;
    opts.mode = dotaoss_proto::TickMode::Lockstep;
    opts.empty_after = Some(Duration::from_secs(1));
    if reserved {
        opts.reserved = keys
            .iter()
            .enumerate()
            .map(|(i, key)| ReservedSeat {
                version: crate::lobby::VersionSource::Client,
                key: *key,
                name: format!("seat{i}"),
                team: if i == 1 { Team::Dire } else { Team::Radiant },
                kind: None,
            })
            .collect();
    }
    let server = start_ending_server(opts);
    let mut clients = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        let mut client = TestClient::connect(server.addr);
        client.hello(Role::Bot, Some(*key));
        assert_eq!(client.welcome(), Some(SlotId(i as u8)));
        client.send(&ClientMsg::PickHero {
            hero: HeroId::SHADOW_FIEND,
        });
        client.send(&ClientMsg::SetReady(true));
        clients.push(client);
    }
    for client in &mut clients {
        client.match_start();
        client.collect_through_tick(1);
    }
    (server, clients, keys)
}

fn assert_revoked(reserved: bool) {
    let (server, mut clients, keys) = running_three(reserved, Spectators::Off);
    clients[0].send(&ClientMsg::LeaveGame);
    for client in &mut clients {
        client.send(&ClientMsg::Ack { tick: 1 });
    }
    // Tick two requires either the leaver's post-leave Ack (old behavior) or its
    // permanent departure (fixed behavior), so LeaveGame has been handled in both.
    clients[1].collect_through_tick(2);
    let mut watcher = TestClient::connect(server.addr);
    watcher.hello(Role::Spectator, Some(keys[0]));
    assert_eq!(
        watcher.refusal(),
        RejectReason::NotAdmitted,
        "reserved={reserved}"
    );
    drop(watcher);
    drop(clients.remove(0));
    let mut reclaim = TestClient::connect(server.addr);
    reclaim.hello(Role::Bot, Some(keys[0]));
    assert_eq!(
        reclaim.refusal(),
        RejectReason::NotAdmitted,
        "reserved={reserved}"
    );
    drop(reclaim);
    drop(clients);
    let end = server
        .ended
        .recv_timeout(HANG_GUARD)
        .expect("server ended")
        .expect("ran");
    let MatchEnd::Abandoned { leaves, .. } = end else {
        panic!("remaining seats only disconnected: {end:?}")
    };
    assert_eq!(
        leaves,
        vec![dotaoss_proto::MatchLeave {
            slot: SlotId(0),
            tick: 1
        }]
    );
}

#[test]
fn an_open_spectator_can_choose_a_departed_seats_public_team_view() {
    let (server, mut clients, _) = running_three(false, Spectators::Open);
    clients[0].send(&ClientMsg::LeaveGame);
    for client in &mut clients {
        client.send(&ClientMsg::Ack { tick: 1 });
    }
    for client in &mut clients[1..] {
        client.collect_through_tick(2);
    }
    let mut watcher = TestClient::connect(server.addr);
    watcher.hello(Role::Spectator, None);
    assert_eq!(watcher.welcome(), None);
    watcher.match_start();
    watcher.send(&ClientMsg::ViewAs {
        seat: Some(SlotId(0)),
    });
    let started = Instant::now();
    let mut tick = 2;
    loop {
        assert!(
            started.elapsed() < HANG_GUARD,
            "public ViewAs was never applied"
        );
        for client in &mut clients[1..] {
            client.send(&ClientMsg::Ack { tick });
        }
        tick += 1;
        for client in &mut clients[1..] {
            client.collect_through_tick(tick);
        }
        let view = watcher.recv_until(|msg| snapshot(msg).filter(|view| view.tick >= tick));
        if view.viewer == Some(Team::Radiant) {
            break;
        }
    }
    drop(watcher);
    drop(clients);
    let end = server
        .ended
        .recv_timeout(HANG_GUARD)
        .expect("server ended")
        .expect("ran");
    assert!(matches!(end, MatchEnd::Abandoned { .. }));
}

#[test]
fn pause_freezes_snapshot_ticks_until_the_resume_countdown_ends() {
    let (_server, mut clients, _) = running_three(true, Spectators::Off);
    // Disconnect one player so early pause (<3:00) is permitted under Dota 7.42a (`ECON-12`).
    let disconnected = clients.pop().expect("seat 2");
    disconnected.leave();
    clients[0].send(&ClientMsg::Pause);
    let tick = clients[1].recv_until(|msg| match msg {
        ServerMsg::PauseChanged { tick, pause } => {
            assert_eq!(pause.paused_by, Some(SlotId(0)));
            assert_eq!(pause.resume_countdown_ticks, 0);
            Some(tick)
        }
        _ => None,
    });
    for client in &mut clients {
        client.send(&ClientMsg::Ack { tick });
    }
    // Wait out the 1s minimum pause duration, then pausing team unpauses.
    std::thread::sleep(Duration::from_millis(1_100));
    let requested = Instant::now();
    clients[0].send(&ClientMsg::Unpause);
    clients[1].recv_until(|msg| match msg {
        ServerMsg::PauseChanged {
            tick: frozen,
            pause,
        } if pause.resume_countdown_ticks > 0 => {
            assert_eq!(frozen, tick);
            Some(())
        }
        ServerMsg::Snapshot { view } => panic!("advanced to {} while paused", view.tick),
        _ => None,
    });
    let view = clients[1].recv_until(snapshot);
    assert_eq!(view.tick, tick + 1);
    assert_eq!(view.pause, None);
    assert!(requested.elapsed() >= Duration::from_secs(3));
}

#[test]
fn a_bot_debug_pause_stops_a_live_match_before_the_normal_pause_window() {
    let (_server, mut clients, _) = running_three(true, Spectators::Off);
    clients[0].send(&ClientMsg::Order {
        seq: 71,
        unit: None,
        order: Order::DebugPause,
        seen: Some(1),
        queue: false,
    });
    for client in &mut clients {
        client.send(&ClientMsg::Ack { tick: 1 });
    }
    let tick = clients[1].recv_until(|msg| match msg {
        ServerMsg::PauseChanged { tick, pause } => {
            assert_eq!(pause.paused_by, Some(SlotId(0)));
            assert_eq!(pause.resume_countdown_ticks, 0);
            Some(tick)
        }
        _ => None,
    });
    assert_eq!(tick, 2);
    clients[1].send(&ClientMsg::Order {
        seq: 72,
        unit: None,
        order: Order::Move {
            target: Target::None,
        },
        seen: Some(tick),
        queue: false,
    });
    clients[1].recv_until(|msg| match msg {
        ServerMsg::OrderRejected { seq: 72, reason } => {
            assert_eq!(reason, RejectReason::NotReady);
            Some(())
        }
        ServerMsg::Snapshot { view } => {
            assert_eq!(view.tick, tick);
            None
        }
        _ => None,
    });
}

#[test]
fn orders_during_active_pause_are_rejected_and_reconnect_broadcasts_unlocked_pause_state() {
    let (server, mut clients, keys) = running_three(true, Spectators::Off);
    let mut c2 = clients.pop().expect("seat 2");
    let mut c1 = clients.pop().expect("seat 1");
    let c0 = clients.pop().expect("seat 0");

    // Seat 0 disconnects cleanly, then teammate seat 2 pauses: enemy seat 1 sees 30s lock (>150).
    c0.leave();
    c2.send(&ClientMsg::Pause);
    let paused_view = c1.recv_until(|msg| match msg {
        ServerMsg::PauseChanged { pause, .. } => Some(pause),
        _ => None,
    });
    assert_eq!(paused_view.paused_by, Some(SlotId(2)));
    assert!(paused_view.unpause_locked_ticks > 150);

    // F-4: an order sent while paused is rejected with RejectReason::NotReady.
    c1.send(&ClientMsg::Order {
        seq: 77,
        unit: None,
        order: Order::Move {
            target: Target::Pos(Vec2::from_ints(500, 500)),
        },
        seen: Some(1),
        queue: false,
    });
    let rejected = c1.recv_until(|msg| match msg {
        ServerMsg::OrderRejected { seq, reason } => Some((seq, reason)),
        _ => None,
    });
    assert_eq!(rejected, (77, RejectReason::NotReady));

    // F-5a: when seat 0 reconnects during the pause, disconnect lock drops from 30s to the
    // remaining 5s normal enemy lock (<= 150 ticks, `ECON-12`).
    let mut rejoined = TestClient::connect(server.addr);
    rejoined.hello(Role::Bot, Some(keys[0]));
    assert_eq!(rejoined.welcome(), Some(SlotId(0)));
    rejoined.match_start();
    let rejoined_pause = rejoined.recv_until(|msg| match msg {
        ServerMsg::PauseChanged { pause, .. } => Some(pause),
        _ => None,
    });
    assert!(rejoined_pause.unpause_locked_ticks <= 150);

    let reduced_on_enemy = c1.recv_until(|msg| match msg {
        ServerMsg::PauseChanged { pause, .. } if pause.unpause_locked_ticks <= 150 => Some(pause),
        _ => None,
    });
    assert_eq!(reduced_on_enemy.paused_by, Some(SlotId(2)));

    // Wait out the 1s minimum pause duration, then ally c2 starts the resume countdown.
    std::thread::sleep(Duration::from_millis(1_100));
    c2.send(&ClientMsg::Unpause);
    let countdown_on_enemy = c1.recv_until(|msg| match msg {
        ServerMsg::PauseChanged { pause, .. } if pause.resume_countdown_ticks > 0 => Some(pause),
        _ => None,
    });
    assert!(countdown_on_enemy.resume_countdown_ticks > 0);
}

#[test]
fn update_pause_preserves_disconnect_episode_lock_across_tick_advance_and_second_disconnect() {
    let keys = [
        SeatKey([11; 32]),
        SeatKey([12; 32]),
        SeatKey([13; 32]),
        SeatKey([14; 32]),
    ];
    let mut opts = realtime(59);
    opts.players = 4;
    opts.mode = dotaoss_proto::TickMode::Lockstep;
    opts.empty_after = Some(Duration::from_secs(1));
    opts.reserved = keys
        .iter()
        .enumerate()
        .map(|(i, key)| ReservedSeat {
            version: crate::lobby::VersionSource::Client,
            key: *key,
            name: format!("p{i}"),
            team: if i == 1 { Team::Dire } else { Team::Radiant },
            kind: None,
        })
        .collect();
    let server4 = start_ending_server(opts);
    let mut c4 = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        let mut client = TestClient::connect(server4.addr);
        client.hello(Role::Bot, Some(*key));
        assert_eq!(client.welcome(), Some(SlotId(i as u8)));
        client.send(&ClientMsg::PickHero {
            hero: HeroId::SHADOW_FIEND,
        });
        client.send(&ClientMsg::SetReady(true));
        c4.push(client);
    }
    for client in &mut c4 {
        client.match_start();
        client.collect_through_tick(1);
    }
    let mut r3 = c4.pop().expect("seat 3 Radiant");
    let mut r2 = c4.pop().expect("seat 2 Radiant");
    let mut d1 = c4.pop().expect("seat 1 Dire");
    let r0 = c4.pop().expect("seat 0 Radiant");

    // 1. Radiant seat 0 disconnects; Radiant seat 2 pauses on tick 1.
    r0.leave();
    r2.send(&ClientMsg::Pause);
    let lock1 = d1
        .recv_until(|msg| match msg {
            ServerMsg::PauseChanged { pause, .. } => Some(pause),
            _ => None,
        })
        .unpause_locked_ticks;
    assert!(lock1 > 870, "initial episode lock near 900: {lock1}");

    // 2. Ally r2 waits out the 1s minimum pause, then unpauses; 3s countdown elapses and simulation advances to tick 2.
    for c in [&mut d1, &mut r2, &mut r3] {
        c.send(&ClientMsg::Ack { tick: 1 });
    }
    std::thread::sleep(Duration::from_millis(1_100));
    r2.send(&ClientMsg::Unpause);
    assert_eq!(d1.recv_until(snapshot).tick, 2);
    assert_eq!(r2.recv_until(snapshot).tick, 2);
    assert_eq!(r3.recv_until(snapshot).tick, 2);

    // 3. On tick 2, second teammate r2 also disconnects, and third teammate r3 re-pauses!
    // Because the Radiant disconnect episode started >3s ago on tick 1, the lock on tick 2 must
    // reuse the existing episode deadline (<= 820 ticks, NEVER reset to 900)!
    r2.leave();
    r3.send(&ClientMsg::Pause);
    let lock2 = d1
        .recv_until(|msg| match msg {
            ServerMsg::PauseChanged { tick: 2, pause } => Some(pause),
            _ => None,
        })
        .unpause_locked_ticks;
    assert!(
        lock2 > 0 && lock2 <= 820,
        "re-pause after tick advance + second teammate disconnect must reuse episode lock (<= 820), got {lock2}"
    );
}
