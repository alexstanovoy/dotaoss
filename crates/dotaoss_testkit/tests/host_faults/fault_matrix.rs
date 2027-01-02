//! Complete 8-mode deterministic `FaultPipe` bad-network matrix (`< 0.5 s`).

use std::io;
use std::num::NonZeroU32;
use std::time::Duration;

use dotaoss_core::BUILD_ID;
use dotaoss_proto::{
    Audience, Body, ClientMsg, Codec, DraftAction, FrameReader, HeroId, MAX_CLIENT_PAYLOAD_LEN,
    MAX_PAYLOAD_LEN, MatchAction, Order, PREAMBLE_LEN, RejectReason, Role, SeatKey, ServerMsg,
    SlotId, Team, Tick, WIRE_PREAMBLE_MAGIC, WorldView, check_preamble, encode_preamble,
};
use dotaoss_testkit::host::{
    Breach, HELLO_DEADLINE, LOBBY_BROADCAST_INTERVAL, MemoryHost, NetEvent, Spectators,
    drain_replies, encode_deflate_bomb_frame, extract_welcome, send_msg,
};

use crate::{
    KEYS, TICK, assert_refused, connect_and_hello, join_bot, last_snapshot, make_lockstep,
    move_order, opts, reserved_opts, reserved_seat, say, start_lockstep_match, step_lockstep,
};

/// 1. RST / sudden drop mid-lobby and mid-match releases the seat while healthy peers continue.
#[test]
fn fault_1_rst_mid_lobby_and_mid_match_preserves_healthy_peer() {
    let mut o = make_lockstep(opts(101));
    o.players = 2;
    let mut host = MemoryHost::new(o).expect("host");

    // Mid-lobby RST frees seat 0 for a fresh peer.
    let p0 = connect_and_hello(&mut host, Role::Bot, "drop_lobby", None);
    let _ = drain_replies(&mut host, p0);
    host.rst(p0);
    assert!(!host.is_connected(p0));

    let (p1, slot1, rejoin1) = join_bot(&mut host, "alpha", None, HeroId::SHADOW_FIEND, true);
    assert_eq!(slot1, SlotId::of::<0>(), "RST in lobby freed seat 0");
    let (p2, slot2, _) = join_bot(&mut host, "beta", None, HeroId::PUDGE, true);
    assert_eq!(slot2, SlotId::of::<1>());

    let opening = start_lockstep_match(&mut host, &[p1, p2]);
    assert_eq!(last_snapshot(&opening[0]).expect("t1").tick, Tick::new(1));
    assert_eq!(last_snapshot(&opening[1]).expect("t1").tick, Tick::new(1));

    // Mid-match RST on seat 0 notifies healthy seat 1 and lockstep advances without waiting for seat 0.
    host.rst(p1);
    let msgs2 = step_lockstep(&mut host, &[p2], 1).pop().expect("p2");
    assert!(msgs2.iter().any(|m| matches!(
        m,
        ServerMsg::ParticipantLeft {
            slot: Some(slot),
            ..
        } if *slot == SlotId::of::<0>()
    )));
    assert_eq!(last_snapshot(&msgs2).expect("t2").tick, Tick::new(2));

    // Seat 0 reclaims cleanly on a fresh pipe with server-minted rejoin key.
    let returned = connect_and_hello(&mut host, Role::Bot, "alpha", Some(rejoin1));
    let ret_msgs = drain_replies(&mut host, returned);
    assert_eq!(
        extract_welcome(&ret_msgs),
        Some((Some(SlotId::of::<0>()), rejoin1))
    );
    assert!(
        ret_msgs
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. }))
    );
}

/// 2. Split & coalesced frames across arbitrary byte boundaries in both directions (plain + compressed).
#[test]
fn fault_2_split_and_coalesced_frames_both_directions() {
    let mut host = MemoryHost::new(opts(102)).expect("host");

    // Peer 0 sends preamble + Hello + Compress + PickHero + SetReady coalesced, split into 3-byte chunks.
    let p0 = host.connect().expect("p0");
    {
        let pipe = host.pipe_mut(p0).expect("pipe 0");
        pipe.set_up_chunk_limit(Some(3));
        pipe.set_down_chunk_limit(Some(5));
        pipe.queue_preamble(BUILD_ID);
        pipe.queue_msg(&ClientMsg::hello(Role::Bot, "split_packed", None))
            .expect("hello");
    }
    assert!(host.pump_all(p0));
    let r0 = drain_replies(&mut host, p0);
    assert_eq!(
        extract_welcome(&r0).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );

    // Now coalesce 3 frames into one upstream buffer and pump in 7-byte chunks.
    {
        let pipe = host.pipe_mut(p0).expect("pipe 0");
        pipe.set_up_chunk_limit(Some(7));
        pipe.queue_msg(&ClientMsg::Compress(Codec::Deflate))
            .expect("compress");
        pipe.queue_msg(&ClientMsg::Draft(DraftAction::PickHero(
            HeroId::SHADOW_FIEND,
        )))
        .expect("pick");
        pipe.queue_msg(&ClientMsg::Draft(DraftAction::SetReady(true)))
            .expect("ready");
    }
    assert!(host.pump_all(p0));

    let (p1, _, _) = join_bot(&mut host, "plain", None, HeroId::PUDGE, true);
    assert!(host.advance(Duration::ZERO).expect("start").is_none());

    // Step 5 realtime ticks and verify p0 decodes every compressed tick cleanly across 5-byte chunks.
    let mut last = 0u32;
    for _ in 0..5 {
        assert!(host.advance(TICK).expect("tick").is_none());
        let msgs = drain_replies(&mut host, p0);
        if let Some(view) = last_snapshot(&msgs) {
            assert!(view.tick.index() > last);
            last = view.tick.index();
        }
        let _ = drain_replies(&mut host, p1);
    }
    assert_eq!(last, 5);
}

/// 3. Virtual-tick stalls, exact nanosecond idle timeout, and hello deadline isolation.
#[test]
fn fault_3_virtual_stall_idle_timeout_and_hello_deadline() {
    let idle = Duration::from_secs(5);
    let mut o = reserved_opts(103);
    o.idle_timeout = Some(idle);
    o.max_connections = Some(4);
    let mut host = MemoryHost::new(o).expect("host");

    // 3a. Stranger answering pings keeps its 5s idle timer alive, yet CANNOT extend HELLO_DEADLINE!
    let stranger = host.connect().expect("stranger");
    {
        let pipe = host.pipe_mut(stranger).expect("pipe");
        pipe.queue_preamble(BUILD_ID);
        pipe.queue_msg(&ClientMsg::Pong).expect("pong");
    }
    host.pump_all(stranger);
    for _ in 0..2 {
        assert!(
            host.advance(Duration::from_secs(4))
                .expect("keepalive")
                .is_none()
        );
        assert!(host.is_connected(stranger), "pong keeps idle timer alive");
        send_msg(&mut host, stranger, &ClientMsg::Pong);
    }
    assert!(
        host.advance(HELLO_DEADLINE - Duration::from_secs(8) - Duration::from_nanos(1))
            .expect("before hello deadline")
            .is_none()
    );
    assert!(
        host.is_connected(stranger),
        "stranger survives until exact HELLO_DEADLINE"
    );
    assert!(
        host.advance(Duration::from_nanos(1))
            .expect("at hello deadline")
            .is_none()
    );
    assert!(
        !host.is_connected(stranger),
        "stranger dropped at exact HELLO_DEADLINE despite Pong traffic"
    );
    host.disconnect(stranger);

    // 3b. Seated peer goes silent (stalled upstream): alive at idle-1ns (SeatHeld), dropped at idle!
    let (p0, _, rejoin0) = join_bot(&mut host, "staller", Some(KEYS[0]), HeroId::PUDGE, true);
    let (p1, _, _) = join_bot(
        &mut host,
        "steady",
        Some(KEYS[1]),
        HeroId::SHADOW_FIEND,
        true,
    );
    assert!(host.advance(Duration::ZERO).expect("start").is_none());
    let _ = drain_replies(&mut host, p0);
    let _ = drain_replies(&mut host, p1);

    let stalled_until = host.now() + Duration::from_secs(10);
    host.pipe_mut(p0).expect("p0").stall_up_until(stalled_until);

    // Advance idle - 1ns: keep p1 active with Pong, verify p0 is STILL held (`SeatHeld`).
    let half = Duration::from_secs(2);
    assert!(host.advance(half).expect("half").is_none());
    send_msg(&mut host, p1, &ClientMsg::Pong);
    assert!(
        host.advance(idle - half - Duration::from_nanos(1))
            .expect("idle - 1ns")
            .is_none()
    );
    assert!(host.is_connected(p0), "alive at idle_timeout - 1ns");
    let early = connect_and_hello(&mut host, Role::Bot, "staller", Some(rejoin0));
    assert_refused(&mut host, early, RejectReason::SeatHeld);
    host.disconnect(early);

    // Advance final 1ns: p0 hits exact idle_timeout and drops; p1 stays connected and sees ParticipantLeft.
    assert!(
        host.advance(Duration::from_nanos(1))
            .expect("exact idle")
            .is_none()
    );
    assert!(!host.is_connected(p0), "dropped at exact idle_timeout");
    assert!(host.is_connected(p1), "active peer stayed alive");
    let p1_msgs = drain_replies(&mut host, p1);
    assert!(p1_msgs.iter().any(|m| matches!(
        m,
        ServerMsg::ParticipantLeft {
            slot: Some(slot),
            ..
        } if *slot == SlotId::of::<0>()
    )));

    // Now reclaim succeeds immediately!
    let back = connect_and_hello(&mut host, Role::Bot, "staller", Some(rejoin0));
    let back_msgs = drain_replies(&mut host, back);
    assert_eq!(
        extract_welcome(&back_msgs),
        Some((Some(SlotId::of::<0>()), rejoin0))
    );
}

/// 4. Truncated frames, malformed postcard bytes, bad preamble magic/build, and pre-Hello orders.
#[test]
fn fault_4_malformed_truncated_and_bad_preamble_drop_offender_alone() {
    let mut host = MemoryHost::new(opts(104)).expect("host");
    let staying = connect_and_hello(&mut host, Role::Bot, "staying", None);
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, staying)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );

    // 4a. Bad build ID & bad magic preambles close peer cleanly with server's 40-byte preamble.
    let expected_preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, BUILD_ID);
    let mut wrong_build = BUILD_ID;
    wrong_build[0] ^= 1;
    for bad_preamble in [
        encode_preamble(WIRE_PREAMBLE_MAGIC, wrong_build),
        encode_preamble(*b"BADMAGIC", BUILD_ID),
    ] {
        let p = host.connect().expect("bad preamble peer");
        let mut slice = bad_preamble.as_slice();
        assert!(!host.input(p, &mut slice));
        assert!(!host.is_connected(p));
        let raw = host
            .raw_transmit(p)
            .expect("raw transmit")
            .expect("server preamble reply");
        assert_eq!(raw.as_slice(), expected_preamble.as_slice());
        host.disconnect(p);
    }

    // 4b. Pre-Hello non-greeting frames (SetReady, PickHero, Order) close unauthenticated peer.
    for msg in [
        ClientMsg::Draft(DraftAction::SetReady(true)),
        ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE)),
        move_order(1, 0, 0),
    ] {
        let p = host.connect().expect("stranger");
        let pipe = host.pipe_mut(p).expect("pipe");
        pipe.queue_preamble(BUILD_ID);
        pipe.queue_msg(&msg).expect("queue");
        assert!(!host.pump_all(p));
        assert!(drain_replies(&mut host, p).is_empty());
        host.disconnect(p);
    }

    // 4c. Undecodable postcard variant drops offender alone and frees its seat.
    let bad = connect_and_hello(&mut host, Role::Bot, "bad", None);
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, bad)).map(|(s, _)| s),
        Some(Some(SlotId::of::<1>()))
    );
    let payload = [0xFFu8, 0xFF, 0xFF, 0xFF, 0x0F];
    let mut undecodable = (payload.len() as u32).to_le_bytes().to_vec();
    undecodable.extend_from_slice(&payload);
    host.pipe_mut(bad).expect("bad").queue_raw_up(&undecodable);
    let ev = host.pump_event(bad);
    assert!(matches!(
        ev,
        Some(NetEvent::Breached(id, Breach::Undecodable)) if id == bad
    ));
    host.feed_event(ev.expect("breach"));
    assert!(!host.is_connected(bad));
    host.disconnect(bad);

    // 4d. Truncated frame + EOF drops peer cleanly without affecting healthy peer.
    let trunc = connect_and_hello(&mut host, Role::Bot, "trunc", None);
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, trunc)).map(|(s, _)| s),
        Some(Some(SlotId::of::<1>()))
    );
    host.pipe_mut(trunc)
        .expect("trunc")
        .queue_raw_up(&[10, 0, 0, 0, 1, 2]);
    host.pump_all(trunc);
    host.half_close_write(trunc);
    assert!(!host.is_connected(trunc));
    host.disconnect(trunc);

    // 4e. Oversized Hello.agent (> MAX_VERSION_LEN) rejected at wire decoder without Welcome/Refused.
    let over_agent = host.connect().expect("over_agent");
    {
        let pipe = host.pipe_mut(over_agent).expect("pipe");
        pipe.queue_preamble(BUILD_ID);
        pipe.queue_msg(&ClientMsg::hello_with_agent(
            Role::Bot,
            "engine",
            None,
            Some("x".repeat(dotaoss_proto::MAX_VERSION_LEN + 1)),
        ))
        .expect("queue");
    }
    assert!(!host.pump_all(over_agent));
    assert!(drain_replies(&mut host, over_agent).is_empty());
    host.disconnect(over_agent);

    // Healthy peer is untouched and seat 1 is free for a clean newcomer.
    assert!(host.is_connected(staying));
    let fresh = connect_and_hello(&mut host, Role::Bot, "fresh", None);
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, fresh)).map(|(s, _)| s),
        Some(Some(SlotId::of::<1>()))
    );
}

/// 5. Independent read & write half-close: queued refusal drains after write EOF; read EOF stalls only reader.
#[test]
fn fault_5_independent_read_and_write_half_close() {
    let mut host = MemoryHost::new(reserved_opts(105)).expect("host");

    // 5a. Peer sends unauthorized Hello and immediately half-closes its write side: Refused still drains!
    let p = host.connect().expect("p");
    {
        let pipe = host.pipe_mut(p).expect("pipe");
        pipe.queue_preamble(BUILD_ID);
        pipe.queue_msg(&ClientMsg::hello(Role::Bot, "uninvited", None))
            .expect("hello");
    }
    host.pump_all(p);
    host.half_close_write(p);
    let replies = drain_replies(&mut host, p);
    assert_eq!(
        replies,
        vec![ServerMsg::Refused {
            reason: RejectReason::NotAdmitted
        }]
    );
    host.disconnect(p);

    // 5b. Read half-close on peer 0 stops draining downstream while healthy peer 1 continues playing.
    let (p0, _, _) = join_bot(&mut host, "a", Some(KEYS[0]), HeroId::SHADOW_FIEND, true);
    let (p1, _, _) = join_bot(&mut host, "b", Some(KEYS[1]), HeroId::PUDGE, true);
    assert!(host.advance(Duration::ZERO).expect("start").is_none());
    let _ = drain_replies(&mut host, p0);
    let _ = drain_replies(&mut host, p1);

    host.pipe_mut(p0).expect("p0").half_close_read();
    for tick in 1..=5u32 {
        assert!(host.advance(TICK).expect("tick").is_none());
        assert!(drain_replies(&mut host, p0).is_empty());
        assert_eq!(
            last_snapshot(&drain_replies(&mut host, p1))
                .expect("p1 snap")
                .tick,
            Tick::new(tick)
        );
    }
}

/// 6. Flood (`Breach::Flood`), oversize length prefix (`Breach::Oversized`), and deflate bomb.
#[test]
fn fault_6_flood_oversize_and_deflate_bomb_rejected() {
    let mut o = opts(106);
    o.messages_per_sec = NonZeroU32::new(10).expect("nonzero");
    let mut host = MemoryHost::new(o).expect("host");

    let staying = connect_and_hello(&mut host, Role::Bot, "staying", None);
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, staying)).map(|(s, _)| s),
        Some(Some(SlotId::of::<0>()))
    );

    // 6a. Oversized length prefix rejected before reading payload bytes.
    let over = connect_and_hello(&mut host, Role::Bot, "over", None);
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, over)).map(|(s, _)| s),
        Some(Some(SlotId::of::<1>()))
    );
    let bad_len = (MAX_CLIENT_PAYLOAD_LEN as u32 + 1).to_le_bytes();
    host.pipe_mut(over).expect("over").queue_raw_up(&bad_len);
    let ev = host.pump_event(over);
    assert!(matches!(
        ev,
        Some(NetEvent::Breached(id, Breach::Oversized { .. })) if id == over
    ));
    host.feed_event(ev.expect("oversized"));
    assert!(!host.is_connected(over));
    host.disconnect(over);

    // 6b. Flood exceeding messages_per_sec trips Breach::Flood alone.
    let flooder = connect_and_hello(&mut host, Role::Bot, "flooder", None);
    assert_eq!(
        extract_welcome(&drain_replies(&mut host, flooder)).map(|(s, _)| s),
        Some(Some(SlotId::of::<1>()))
    );
    {
        let pipe = host.pipe_mut(flooder).expect("flooder");
        for _ in 0..50 {
            pipe.queue_msg(&ClientMsg::Pong).expect("pong");
        }
    }
    let mut saw_flood = false;
    while host.pipe_mut(flooder).is_some_and(|p| p.has_pending_up()) {
        if let Some(ev) = host.pump_event(flooder) {
            if matches!(ev, NetEvent::Breached(id, Breach::Flood) if id == flooder) {
                saw_flood = true;
            }
            host.feed_event(ev);
        }
    }
    assert!(saw_flood, "flooding peer must trigger Breach::Flood");
    assert!(!host.is_connected(flooder));
    assert!(host.is_connected(staying));
    host.disconnect(flooder);

    // 6c. Deflate bomb injected downstream fails client decode with InvalidData without OOM.
    let bomb = encode_deflate_bomb_frame(MAX_PAYLOAD_LEN + 2048).expect("deflate bomb");
    host.pipe_mut(staying)
        .expect("staying")
        .inject_raw_down(&bomb);
    let err = host
        .recv(staying)
        .expect_err("deflate bomb must be refused by client unpacker");
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
}

/// 7. Slow-peer outbox coalescing, skipped-tick eviction, and lobby toggle-spam coalescing.
#[test]
fn fault_7_slow_peer_outbox_coalesces_evicts_and_throttles_lobby_spam() {
    // 7a. Lobby PickHero toggle spam (> 1,024 toggles) coalesces without overflowing outboxes,
    // disclosing unconfirmed picks only to allies while keeping them redacted from opponents.
    let mut o = opts(107);
    o.players = 3;
    o.reserved = vec![
        reserved_seat(KEYS[0], "attacker", Team::Radiant),
        reserved_seat(KEYS[1], "bystander", Team::Radiant),
        reserved_seat(KEYS[2], "enemy", Team::Dire),
    ];
    let mut host = MemoryHost::new(o).expect("host");
    let attacker = connect_and_hello(&mut host, Role::Bot, "attacker", Some(KEYS[0]));
    let bystander = connect_and_hello(&mut host, Role::Bot, "bystander", Some(KEYS[1]));
    let enemy = connect_and_hello(&mut host, Role::Bot, "enemy", Some(KEYS[2]));
    let _ = drain_replies(&mut host, attacker);
    let _ = drain_replies(&mut host, bystander);
    let _ = drain_replies(&mut host, enemy);

    // 60 toggles in one instant + one LOBBY_BROADCAST_INTERVAL yields one coalesced LobbyState.
    for i in 0..60usize {
        let hero = if i.is_multiple_of(2) {
            HeroId::AXE
        } else {
            HeroId::PUDGE
        };
        send_msg(
            &mut host,
            attacker,
            &ClientMsg::Draft(DraftAction::PickHero(hero)),
        );
    }
    assert!(
        host.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("throttle tick")
            .is_none()
    );
    let states: Vec<_> = drain_replies(&mut host, bystander)
        .into_iter()
        .filter(|m| matches!(m, ServerMsg::LobbyState { .. }))
        .collect();
    assert_eq!(
        states.len(),
        1,
        "60 toggles in one throttle window coalesce into 1 LobbyState"
    );
    let enemy_states: Vec<_> = drain_replies(&mut host, enemy)
        .into_iter()
        .filter_map(|m| match m {
            ServerMsg::LobbyState { slots, .. } => Some(slots[0].clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        enemy_states.len(),
        1,
        "opposing peer also receives 1 coalesced LobbyState"
    );
    assert_eq!(
        enemy_states[0].hero, None,
        "initial coalesced LobbyState must redact opposing unconfirmed pick"
    );

    // 1,550 toggles across 50 bursts while bystander and enemy never read (> QUEUE_LIMIT = 1024).
    let mut pick_axe = true;
    for _ in 0..50 {
        for _ in 0..31 {
            let hero = if pick_axe { HeroId::AXE } else { HeroId::PUDGE };
            send_msg(
                &mut host,
                attacker,
                &ClientMsg::Draft(DraftAction::PickHero(hero)),
            );
            pick_axe = !pick_axe;
        }
        assert!(
            host.advance(LOBBY_BROADCAST_INTERVAL)
                .expect("burst")
                .is_none()
        );
        let _ = drain_replies(&mut host, attacker);
    }
    send_msg(
        &mut host,
        attacker,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    assert!(
        host.advance(LOBBY_BROADCAST_INTERVAL)
            .expect("pick flush")
            .is_none()
    );
    let seen: Vec<_> = drain_replies(&mut host, bystander)
        .into_iter()
        .filter_map(|m| match m {
            ServerMsg::LobbyState { slots, .. } => Some(slots[0].clone()),
            _ => None,
        })
        .collect();
    assert!(seen.len() < 1024);
    assert_eq!(seen.last().and_then(|s| s.hero), Some(HeroId::SHADOW_FIEND));
    let enemy_seen: Vec<_> = drain_replies(&mut host, enemy)
        .into_iter()
        .filter_map(|m| match m {
            ServerMsg::LobbyState { slots, .. } => Some(slots[0].clone()),
            _ => None,
        })
        .collect();
    assert!(
        !enemy_seen.is_empty() && enemy_seen.len() < 1024,
        "opposing peer must receive coalesced LobbyState updates below queue cap"
    );
    assert!(
        enemy_seen.iter().all(|s| s.hero.is_none()),
        "unconfirmed enemy lobby picks must stay redacted from opposing peer"
    );

    // 7b. Mid-match slow reader coalesces skipped ticks and is evicted past MAX_SKIPPED_TICKS (900).
    let mut match_host = MemoryHost::new(opts(108)).expect("host2");
    let (slow, _, _) = join_bot(&mut match_host, "slow", None, HeroId::SHADOW_FIEND, true);
    let (steady, _, _) = join_bot(&mut match_host, "steady", None, HeroId::PUDGE, true);
    assert!(match_host.advance(Duration::ZERO).expect("start").is_none());
    let _ = drain_replies(&mut match_host, slow);
    let _ = drain_replies(&mut match_host, steady);

    // Stall slow peer for 30 ticks, then resume: opening tick 1 is never skipped, followed by
    // coalesced tick 30 carrying exact skipped_ticks 2..30.
    for tick in 1..=30u32 {
        assert!(match_host.advance(TICK).expect("tick").is_none());
        assert_eq!(
            last_snapshot(&drain_replies(&mut match_host, steady))
                .expect("steady")
                .tick,
            Tick::new(tick)
        );
    }
    let resumed = drain_replies(&mut match_host, slow);
    let first_snap = resumed
        .iter()
        .find_map(|m| match m {
            ServerMsg::Tick(rec) => Some(&rec.view),
            _ => None,
        })
        .expect("opening tick 1");
    assert_eq!(
        (first_snap.tick, first_snap.skipped_ticks.len()),
        (Tick::new(1), 0)
    );
    let view30 = last_snapshot(&resumed).expect("coalesced tick 30");
    assert_eq!(view30.tick, Tick::new(30));
    assert_eq!(
        view30
            .skipped_ticks
            .iter()
            .map(|s| s.tick.index())
            .collect::<Vec<_>>(),
        (2..30).collect::<Vec<_>>()
    );

    // Now stall slow peer for 905 ticks (> MAX_SKIPPED_TICKS = 900): outbox aborts slow peer alone!
    for _ in 0..905 {
        assert!(match_host.advance(TICK).expect("tick").is_none());
        let _ = drain_replies(&mut match_host, steady);
    }
    assert!(
        match_host.recv(slow).expect("aborted").is_none(),
        "stalled peer past MAX_SKIPPED_TICKS is aborted"
    );
    assert!(
        match_host.is_connected(steady),
        "healthy peer stays connected after slow-peer eviction"
    );
}

/// 8. Clean reconnect with server-minted `Welcome.rejoin`, neutral catchup, lockstep ack guard,
///    and mid-match breach eviction preserving seat role & disconnect pause lock.
#[test]
fn fault_8_reconnect_rejoin_key_neutral_catchup_ack_guard_and_breach_pause() {
    // 8a. Unreserved seat mints server Welcome.rejoin, rejects client-chosen key, reclaims cleanly,
    //     and lockstep future Ack { tick: u32::MAX } cannot bypass pacing or persist across reconnect.
    let mut o = make_lockstep(opts(109));
    o.neutral_items = true;
    o.cheats = true;
    let mut host = MemoryHost::new(o).expect("host");

    let client_chosen = SeatKey([0x55; 32]);
    let p0 = connect_and_hello(&mut host, Role::Bot, "alpha", Some(client_chosen));
    let (slot0, minted) = extract_welcome(&drain_replies(&mut host, p0)).expect("welcome");
    assert_eq!(slot0, Some(SlotId::of::<0>()));
    assert_ne!(minted, client_chosen);
    assert_ne!(minted, SeatKey([0; 32]));
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Draft(DraftAction::SetReady(true)),
    );
    let (p1, _, _) = join_bot(&mut host, "beta", None, HeroId::SHADOW_FIEND, true);

    let opening = start_lockstep_match(&mut host, &[p0, p1]);
    assert_eq!(last_snapshot(&opening[0]).expect("t1").tick, Tick::new(1));
    assert_eq!(last_snapshot(&opening[1]).expect("t1").tick, Tick::new(1));

    // Future Ack { tick: u32::MAX } does not advance lockstep!
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Ack {
            tick: Tick::new(u32::MAX),
        },
    );
    send_msg(&mut host, p1, &ClientMsg::Ack { tick: Tick::new(1) });
    assert!(host.advance(Duration::ZERO).expect("blocked").is_none());
    assert_eq!(host.tick(), Some(1), "future Ack must not advance lockstep");

    // Grant Madstone + craft neutral on Radiant before disconnecting.
    for (seq, cheat) in [
        (1, dotaoss_proto::Cheat::StartGame),
        (
            2,
            dotaoss_proto::Cheat::Madstone {
                amount: dotaoss_proto::CheatMadstone::of::<6>(),
            },
        ),
    ] {
        send_msg(
            &mut host,
            p0,
            &ClientMsg::Cheat {
                seq,
                unit: None,
                cheat: Box::new(cheat),
                seen: None,
            },
        );
    }
    send_msg(
        &mut host,
        p1,
        &ClientMsg::Cheat {
            seq: 1,
            unit: None,
            cheat: Box::new(dotaoss_proto::Cheat::Madstone {
                amount: dotaoss_proto::CheatMadstone::of::<6>(),
            }),
            seen: None,
        },
    );
    for tick in 1..=5u32 {
        step_lockstep(&mut host, &[p0, p1], tick);
    }
    send_msg(
        &mut host,
        p0,
        &ClientMsg::Order {
            seq: 3,
            unit: None,
            order: Order::CraftNeutral {
                artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
            },
            seen: None,
            queue: dotaoss_proto::QueueMode::Now,
            layout: None,
        },
    );
    step_lockstep(&mut host, &[p0, p1], 6);
    step_lockstep(&mut host, &[p0, p1], 7);

    // Disconnect p0; impostor with client_chosen key is refused; rightful peer with minted key reclaims!
    host.rst(p0);
    let impostor = connect_and_hello(&mut host, Role::Bot, "imp", Some(client_chosen));
    assert_refused(&mut host, impostor, RejectReason::NotAdmitted);
    host.disconnect(impostor);

    let back = connect_and_hello(&mut host, Role::Bot, "alpha", Some(minted));
    let back_welcome = drain_replies(&mut host, back);
    assert_eq!(
        extract_welcome(&back_welcome),
        Some((Some(SlotId::of::<0>()), minted))
    );
    assert!(
        back_welcome
            .iter()
            .any(|m| matches!(m, ServerMsg::MatchStart { .. }))
    );

    // Next tick delivers Radiant's own private neutral_offer inside PlayerView, with zero Dire leak.
    let step8 = step_lockstep(&mut host, &[p1], 8);
    let back_tick9 = drain_replies(&mut host, back);
    let rad_view9 = last_snapshot(&back_tick9).expect("t9");
    assert_eq!(rad_view9.tick, Tick::new(9));
    let has_rad_neutral = rad_view9
        .player(SlotId::of::<0>())
        .and_then(|p| p.neutral_offer())
        .is_some_and(|v| v.crafted_tier == 1);
    let has_dire_neutral = rad_view9
        .player(SlotId::of::<1>())
        .and_then(|p| p.neutral_offer())
        .is_some();
    assert!(
        has_rad_neutral,
        "rejoined seat receives own private neutral offer in snapshot"
    );
    assert!(
        !has_dire_neutral,
        "rejoined seat receives no enemy neutral offer"
    );
    assert!(
        last_snapshot(&step8[0])
            .expect("dire t9")
            .player(SlotId::of::<0>())
            .and_then(|p| p.neutral_offer())
            .is_none(),
        "Dire never sees Radiant's neutral offer"
    );

    // Second tick after reconnect: own offer stays consistent with zero enemy leak.
    let step9 = step_lockstep(&mut host, &[back, p1], 9);
    assert!(
        last_snapshot(&step9[0])
            .expect("rad t10")
            .player(SlotId::of::<0>())
            .and_then(|p| p.neutral_offer())
            .is_some_and(|v| v.crafted_tier == 1)
    );
    assert!(
        last_snapshot(&step9[0])
            .expect("rad t10")
            .player(SlotId::of::<1>())
            .and_then(|p| p.neutral_offer())
            .is_none()
    );

    // 8b. Mid-match breach eviction preserves seat role & disconnect pause lock.
    let mut o3 = make_lockstep(opts(110));
    o3.players = 3;
    o3.spectators = Spectators::Open;
    let mut h3 = MemoryHost::new(o3).expect("h3");
    let (s0, _, _) = join_bot(&mut h3, "r0", None, HeroId::SHADOW_FIEND, true);
    let (s1, _, _) = join_bot(&mut h3, "d1", None, HeroId::SHADOW_FIEND, true);
    let (s2, _, _) = join_bot(&mut h3, "r2", None, HeroId::SHADOW_FIEND, true);
    let _ = start_lockstep_match(&mut h3, &[s0, s1, s2]);

    let bad_len = (MAX_CLIENT_PAYLOAD_LEN as u32 + 1).to_le_bytes();
    h3.pipe_mut(s0).expect("s0").queue_raw_up(&bad_len);
    h3.pump_all(s0);
    assert!(!h3.is_connected(s0));
    send_msg(&mut h3, s2, &ClientMsg::Match(MatchAction::Pause));
    assert!(
        h3.advance(Duration::ZERO)
            .expect("pause broadcast")
            .is_none()
    );
    let pause_msgs = drain_replies(&mut h3, s2);
    assert!(
        pause_msgs.iter().any(|m| matches!(
            m,
            ServerMsg::Tick(rec) if rec.view.pause.is_some_and(|pause| pause.unpause_lock.count() > 150)
        )),
        "mid-match breach preserves seat role so disconnect pause lock holds: {pause_msgs:?}"
    );
    let watcher = connect_and_hello(&mut h3, Role::Spectator, "w", None);
    let w_msgs = drain_replies(&mut h3, watcher);
    assert!(w_msgs.iter().any(|m| matches!(
        m,
        ServerMsg::SeatIdentity(id) if id.slot == SlotId::of::<0>() && id.bot
    )));
}

/// Outer-frame compression check: snapshots travel inside `ServerMsg::Compressed` while chat stays plain.
#[test]
fn fault_compressed_link_carries_snapshots_compressed_and_chat_plain() {
    let mut host = MemoryHost::new(opts(111)).expect("host");
    let packed = connect_and_hello(&mut host, Role::Bot, "packed", None);
    send_msg(&mut host, packed, &ClientMsg::Compress(Codec::Deflate));
    send_msg(
        &mut host,
        packed,
        &ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
    );
    send_msg(
        &mut host,
        packed,
        &ClientMsg::Draft(DraftAction::SetReady(true)),
    );
    let (plain, _, _) = join_bot(&mut host, "plain", None, HeroId::SHADOW_FIEND, true);

    assert!(host.advance(Duration::ZERO).expect("start").is_none());
    let _ = drain_replies(&mut host, plain);
    send_msg(&mut host, plain, &say(Audience::All, "gg wp — ありがとう"));
    let mut raw = Vec::new();
    for _ in 0..12 {
        assert!(host.advance(TICK).expect("tick").is_none());
        let _ = drain_replies(&mut host, plain);
        while let Some(chunk) = host.raw_transmit(packed).expect("raw") {
            raw.extend_from_slice(&chunk);
        }
    }
    assert!(raw.len() >= PREAMBLE_LEN);
    check_preamble(
        raw[..PREAMBLE_LEN].try_into().expect("preamble"),
        WIRE_PREAMBLE_MAGIC,
        BUILD_ID,
    )
    .expect("valid preamble");

    let mut frames = FrameReader::new();
    let mut unpacker = dotaoss_testkit::host::wire::Unpacker::new();
    let mut rest = &raw[PREAMBLE_LEN..];
    let mut outer = Vec::new();
    let mut views: Vec<WorldView> = Vec::new();
    let (mut wire_bytes, mut unpacked_bytes, mut parts) = (0usize, 0usize, 0usize);

    while !rest.is_empty() {
        let take = rest.len().min(frames.remaining_room());
        frames.push(&rest[..take]).expect("push");
        rest = &rest[take..];
        while let Some(msg) = frames.next_message::<ServerMsg>().expect("frame") {
            if let ServerMsg::Compressed(part) = &msg {
                parts += 1;
                wire_bytes += part.len();
            }
            outer.push(msg.clone());
            if let Some(ServerMsg::Tick(rec)) = unpacker.take(msg).expect("unpack") {
                views.push(rec.view);
            }
            while let Some(inner) = unpacker.next_message().expect("inner") {
                unpacked_bytes += dotaoss_proto::payload_len(&inner).expect("len");
                if let ServerMsg::Tick(rec) = inner {
                    views.push(rec.view);
                }
            }
        }
    }
    assert!(parts > 10, "expected compressed parts, got {parts}");
    assert!(!outer.iter().any(|m| matches!(m, ServerMsg::Tick(_))));
    assert!(outer.iter().any(|m| matches!(
        m,
        ServerMsg::Heard(h) if h.line.body == Body::Text("gg wp — ありがとう".into())
    )));
    assert!(views.windows(2).all(|w| w[0].tick < w[1].tick));
    assert!(unpacked_bytes > 5 * wire_bytes);
}
