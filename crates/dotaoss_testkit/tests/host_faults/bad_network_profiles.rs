//! Realistic multi-profile deterministic bad-network stress suite over `MemoryHost` + `FaultPipe`
//! + `MonoTime` (zero OS sockets, zero sleeps, zero wall-clock reads):
//!
//! - Profile A: Mobile / LTE jitter (`60–350 ms` virtual stalls), periodic `1–4 s` uplink &
//!   downlink freezes, and `17–64 B` split micro-chunks across 300 match ticks with determinism
//!   re-verification.
//! - Profile B: 10-player + 4-spectator narrow asymmetric bandwidth & bufferbloat (compressed +
//!   plain streams, tick coalescing, permanently non-draining spectator isolation).
//! - Profile C: High-churn 10-player + 20-spectator chaos across draft, disconnect-triggered
//!   pause/unpause, mid-match reconnects, and 20 reverse-proxy bad-first-message attackers.

use std::net::IpAddr;
use std::time::Duration;

use dotaoss_client_sdk::{ClientSession, MatchStatic, SessionOptions};
use dotaoss_core::BUILD_ID;
use dotaoss_proto::{
    ClientMsg, Codec, DraftAction, HeroId, MAX_CLIENT_PAYLOAD_LEN, MatchAction, PREAMBLE_LEN,
    PlayerId, Role, SeatKey, ServerMsg, SlotId, Tick,
};
use dotaoss_testkit::host::{MemoryHost, Spectators, drain_replies, extract_welcome, send_msg};

use crate::{TICK, connect_and_hello, hello_from, join_bot, move_order, opts};

/// Tiny deterministic xorshift64* PRNG for repeatable network fault schedules.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn range(&mut self, low: u64, high_inclusive: u64) -> u64 {
        low + (self.next_u64() % (high_inclusive - low + 1))
    }
}

const TEN_HEROES: [HeroId; 10] = [
    HeroId::SHADOW_FIEND,
    HeroId::PUDGE,
    HeroId::AXE,
    HeroId::CRYSTAL_MAIDEN,
    HeroId::LION,
    HeroId::SVEN,
    HeroId::ZEUS,
    HeroId::LINA,
    HeroId::TINY,
    HeroId::SNIPER,
];

fn ingest_all(session: &mut ClientSession, msgs: Vec<ServerMsg>) -> (u32, usize) {
    let mut latest = 0u32;
    let mut skipped_total = 0usize;
    for msg in msgs {
        match &msg {
            ServerMsg::Tick(rec) => {
                latest = latest.max(rec.tick.index());
                skipped_total += rec.view.skipped_ticks.len();
            }
            ServerMsg::Spectate(rec) => {
                latest = latest.max(rec.tick.index());
                skipped_total += rec.view.skipped_ticks.len();
            }
            _ => {}
        }
        session
            .ingest(msg, &mut ())
            .expect("session must ingest bad-network stream with zero protocol errors");
    }
    (latest, skipped_total)
}

fn split_after_match_start(msgs: Vec<ServerMsg>) -> (dotaoss_proto::MatchInfo, Vec<ServerMsg>) {
    let mut iter = msgs.into_iter();
    let info = iter
        .find_map(|m| match m {
            ServerMsg::MatchStart { info } => Some(*info),
            _ => None,
        })
        .expect("MatchStart must arrive before ticks");
    (info, iter.collect())
}

fn init_seat_session(
    msgs: Vec<ServerMsg>,
    player: PlayerId,
    slot: SlotId,
    hero: HeroId,
) -> (ClientSession, u32) {
    let (info, after_start) = split_after_match_start(msgs);
    let mut session = ClientSession::seat(
        MatchStatic::new(&info).expect("static"),
        slot,
        Some(hero),
        SessionOptions::default(),
    )
    .expect("seat session");
    assert!(session.bind_connection(player));
    let (latest, _) = ingest_all(&mut session, after_start);
    (session, latest)
}

fn init_spectator_session(msgs: Vec<ServerMsg>) -> (ClientSession, u32) {
    let (info, after_start) = split_after_match_start(msgs);
    let mut session = ClientSession::spectator(
        MatchStatic::new(&info).expect("static"),
        SessionOptions::default(),
    );
    let (latest, _) = ingest_all(&mut session, after_start);
    (session, latest)
}

/// Runs Profile A (Mobile/LTE jitter, 1–4 s freezes, 17–64 B micro-chunks) and returns the
/// final hero coordinates & tick observed by every seat for determinism cross-checking.
fn run_profile_a(seed: u64) -> Vec<(u32, usize, i32, i32)> {
    const TOTAL_TICKS: u32 = 300;
    let mut rng = Rng::new(seed);
    let mut o = opts(seed);
    o.players = 4;
    // Generous idle timeout (> 4 s freeze) so mobile stalls test recovery & coalescing rather
    // than hard eviction.
    o.idle_timeout = Some(Duration::from_secs(10));
    let mut host = MemoryHost::new(o).expect("host");

    let mut peers = Vec::new();
    let mut slots = Vec::new();
    for (i, &hero) in TEN_HEROES.iter().enumerate().take(4) {
        let (peer, slot, _rejoin) = join_bot(&mut host, &format!("lte_{i}"), None, hero, true);
        if i.is_multiple_of(2) {
            send_msg(&mut host, peer, &ClientMsg::Compress(Codec::Deflate));
        }
        peers.push(peer);
        slots.push(slot);
    }

    assert!(host.advance(Duration::ZERO).expect("start match").is_none());
    let mut sessions = Vec::new();
    for i in 0usize..4 {
        let opening = drain_replies(&mut host, peers[i]);
        let (session, _) = init_seat_session(opening, peers[i], slots[i], TEN_HEROES[i]);
        sessions.push(session);
    }

    // Track downlink freeze windows (in ticks) for mobile seats 0 and 2, while seats 1 and 3
    // experience jittered 60–350 ms uplink stalls + 17–64 B micro-chunked splits.
    let mut down_frozen_until = [0u32; 4];
    let mut seq = [1u32; 4];
    let mut total_skipped = [0usize; 4];
    let mut order_receipts = [0usize; 4];

    for tick in 1..=TOTAL_TICKS {
        for i in 0usize..4 {
            let chunk_up = rng.range(17, 64) as usize;
            let chunk_down = rng.range(17, 64) as usize;
            if let Some(pipe) = host.pipe_mut(peers[i]) {
                pipe.set_up_chunk_limit(Some(chunk_up));
                pipe.set_down_chunk_limit(Some(chunk_down));
            }
            // Inject deterministic 1–4 s downlink/uplink freeze bursts on seats 0 and 2.
            if (i == 0 || i == 2) && tick % 75 == (i as u32 * 20 + 15) {
                let freeze_ticks = rng.range(30, 120) as u32; // 1.0 s .. 4.0 s at 30 Hz
                down_frozen_until[i] = (tick + freeze_ticks).min(TOTAL_TICKS - 15);
                let stall = Duration::from_millis(rng.range(1_000, 3_500));
                let until = host.now() + stall;
                host.pipe_mut(peers[i]).expect("pipe").stall_up_until(until);
            } else if tick % 11 == i as u32 {
                // Fluctuating 60–350 ms LTE uplink jitter.
                let jitter = Duration::from_millis(rng.range(60, 350));
                let until = host.now() + jitter;
                host.pipe_mut(peers[i]).expect("pipe").stall_up_until(until);
            }

            // Issue deterministic move orders every 20 ticks.
            if tick % 20 == (i as u32 * 4 + 2) {
                let x = (rng.range(0, 6000) as i32) - 3000;
                let y = (rng.range(0, 6000) as i32) - 3000;
                let order = move_order(seq[i], x, y);
                seq[i] += 1;
                if let Some(pipe) = host.pipe_mut(peers[i]) {
                    pipe.queue_msg(&order).expect("queue order");
                }
            }
            // Pump ready uplink chunks (honoring stall_up_until).
            let _ = host.pump_all(peers[i]);
        }

        assert!(host.advance(TICK).expect("tick").is_none());

        for i in 0usize..4 {
            if tick < down_frozen_until[i] {
                // Downlink freeze: do not drain `recv` while the server advances ticks.
                continue;
            }
            let msgs = drain_replies(&mut host, peers[i]);
            for msg in &msgs {
                if matches!(msg, ServerMsg::OrderReceived { .. }) {
                    order_receipts[i] += 1;
                }
            }
            let (_, skipped) = ingest_all(&mut sessions[i], msgs);
            total_skipped[i] += skipped;
        }
    }

    // Flush any remaining stalled uplink/downlink buffers over 5 extra seconds of virtual time.
    for _ in 0..150 {
        for &p in &peers {
            let _ = host.pump_all(p);
        }
        assert!(host.advance(TICK).expect("settle tick").is_none());
        for i in 0usize..4 {
            let msgs = drain_replies(&mut host, peers[i]);
            for msg in &msgs {
                if matches!(msg, ServerMsg::OrderReceived { .. }) {
                    order_receipts[i] += 1;
                }
            }
            let (_, skipped) = ingest_all(&mut sessions[i], msgs);
            total_skipped[i] += skipped;
        }
    }

    // Frozen mobile seats must have experienced real coalesced skipped ticks, and every seat
    // must have had its orders acknowledged after uplink stalls.
    assert!(
        total_skipped[0] > 0 && total_skipped[2] > 0,
        "mobile seats with 1-4 s freezes must fold coalesced skipped ticks: {total_skipped:?}"
    );
    for (i, &receipts) in order_receipts.iter().enumerate() {
        assert!(
            receipts >= 5,
            "seat {i} must receive order receipts after LTE uplink stalls, got {receipts}"
        );
    }

    sessions
        .iter()
        .enumerate()
        .map(|(i, session)| {
            let tick = session.tick().expect("synced tick").index();
            let hero = session.own_hero().expect("own hero visible");
            (
                tick,
                total_skipped[i],
                hero.pos.x.to_raw(),
                hero.pos.y.to_raw(),
            )
        })
        .collect()
}

/// Profile A: Mobile / LTE jitter (60–350 ms stalls), 1–4 s freezes, and 17–64 B micro-chunks
/// preserve zero `ClientSession` ingest errors, order delivery, and bit-exact determinism.
#[test]
fn profile_a_mobile_lte_jitter_and_burst_stalls_preserve_determinism() {
    let first = run_profile_a(0x5EED_A17E);
    let second = run_profile_a(0x5EED_A17E);
    assert_eq!(
        first, second,
        "bad-network Profile A must be 100% deterministic"
    );
    for (i, (tick, _, _, _)) in first.iter().enumerate() {
        assert_eq!(*tick, 450, "seat {i} must converge to exact final tick 450");
    }
}

/// Profile B: 10 seated players + 4 spectators under narrow asymmetric bandwidth, bufferbloat,
/// and a permanently non-draining spectator — healthy seats never drop ticks and constrained
/// peers coalesce cleanly with zero session errors.
#[test]
fn profile_b_narrow_asymmetric_bandwidth_and_bufferbloat_10p_and_spectators() {
    const TOTAL_TICKS: u32 = 180;
    let mut o = opts(0x5EED_B0B0);
    o.players = 10;
    o.spectators = Spectators::Open;
    o.max_connections = Some(32);
    let mut host = MemoryHost::new(o).expect("host");

    let mut peers = Vec::new();
    let mut slots = Vec::new();
    for (i, &hero) in TEN_HEROES.iter().enumerate() {
        let (peer, slot, _) = join_bot(&mut host, &format!("p_{i}"), None, hero, true);
        if i.is_multiple_of(2) {
            send_msg(&mut host, peer, &ClientMsg::Compress(Codec::Deflate));
        }
        peers.push(peer);
        slots.push(slot);
    }
    let mut specs = Vec::new();
    for i in 0usize..4 {
        let spec = connect_and_hello(&mut host, Role::Spectator, &format!("spec_{i}"), None);
        let welcome = drain_replies(&mut host, spec);
        assert!(extract_welcome(&welcome).is_some());
        if i.is_multiple_of(2) {
            send_msg(&mut host, spec, &ClientMsg::Compress(Codec::Deflate));
        }
        specs.push(spec);
    }

    assert!(host.advance(Duration::ZERO).expect("start 5v5").is_none());
    let mut seat_sessions = Vec::new();
    for i in 0..10 {
        let opening = drain_replies(&mut host, peers[i]);
        let (session, _) = init_seat_session(opening, peers[i], slots[i], TEN_HEROES[i]);
        seat_sessions.push(session);
    }
    let mut spec_sessions = Vec::new();
    for &spec in &specs[..3] {
        let opening = drain_replies(&mut host, spec);
        let (session, _) = init_spectator_session(opening);
        spec_sessions.push(session);
    }
    // Spectator 3 never drains downstream (permanently stalled / bufferbloated sink).
    let dead_spec = specs[3];

    // Configure narrow asymmetric caps on 4 seated players (indices 6..10) and 2 spectators (1, 2).
    for &p in &peers[6..10] {
        let pipe = host.pipe_mut(p).expect("constrained seat pipe");
        pipe.set_up_chunk_limit(Some(23));
        pipe.set_down_chunk_limit(Some(31));
    }
    for &s in &specs[1..3] {
        host.pipe_mut(s)
            .expect("constrained spec pipe")
            .set_down_chunk_limit(Some(19));
    }

    let mut healthy_skipped = [0usize; 6];
    let mut constrained_skipped = [0usize; 4];

    for tick in 1..=TOTAL_TICKS {
        // Constrained seats stall uplink for 250 ms every 15 ticks and send orders.
        for (idx, &p) in peers[6..10].iter().enumerate() {
            if tick % 15 == idx as u32 + 1 {
                let until = host.now() + Duration::from_millis(250);
                host.pipe_mut(p).expect("pipe").stall_up_until(until);
                host.pipe_mut(p)
                    .expect("pipe")
                    .queue_msg(&move_order(tick, (idx as i32) * 200, -500))
                    .expect("queue order");
            }
            let _ = host.pump_all(p);
        }
        assert!(host.advance(TICK).expect("tick").is_none());

        // Healthy seats (0..6) and healthy spectator (0) drain every single tick.
        for i in 0..6 {
            let msgs = drain_replies(&mut host, peers[i]);
            let (latest, skipped) = ingest_all(&mut seat_sessions[i], msgs);
            assert_eq!(
                latest, tick,
                "healthy seat {i} must receive every tick cleanly"
            );
            healthy_skipped[i] += skipped;
        }
        let spec0_msgs = drain_replies(&mut host, specs[0]);
        let (spec0_latest, spec0_skipped) = ingest_all(&mut spec_sessions[0], spec0_msgs);
        assert_eq!(spec0_latest, tick);
        assert_eq!(spec0_skipped, 0);

        // Narrow-bandwidth seats (6..10) & spectators (1..3) drain only every 12 ticks (400 ms),
        // forcing outbox tick coalescing across compressed & plain streams.
        if tick.is_multiple_of(12) || tick == TOTAL_TICKS {
            for (idx, &p) in peers[6..10].iter().enumerate() {
                let msgs = drain_replies(&mut host, p);
                let (latest, skipped) = ingest_all(&mut seat_sessions[6 + idx], msgs);
                assert_eq!(latest, tick);
                constrained_skipped[idx] += skipped;
            }
            for (idx, &s) in specs[1..3].iter().enumerate() {
                let msgs = drain_replies(&mut host, s);
                let (latest, _) = ingest_all(&mut spec_sessions[1 + idx], msgs);
                assert_eq!(latest, tick);
            }
        }
        // Explicitly never drain `dead_spec` — in-memory Conn coalesces ticks without OOM.
        let _ = dead_spec;
    }

    assert_eq!(
        healthy_skipped, [0; 6],
        "healthy players must never skip ticks due to bufferbloated peers"
    );
    assert!(
        constrained_skipped.iter().all(|&s| s > 0),
        "constrained seats must exercise outbox tick coalescing: {constrained_skipped:?}"
    );
    for (i, session) in seat_sessions.iter().enumerate() {
        assert_eq!(
            session.tick().expect("tick").index(),
            TOTAL_TICKS,
            "seat {i} must converge to exact tick {TOTAL_TICKS}"
        );
    }
    for (i, session) in spec_sessions.iter().enumerate() {
        assert_eq!(
            session.tick().expect("spec tick").index(),
            TOTAL_TICKS,
            "spectator {i} must converge to exact tick {TOTAL_TICKS}"
        );
    }
}

/// Profile C: High-churn 10-player + 20-spectator chaos across draft, disconnect-triggered pause
/// & unpause, mid-match reconnects with server-minted rejoin keys, a permanently slow spectator,
/// and 20 reverse-proxy bad-first-message attackers from one shared IP.
#[test]
fn profile_c_high_churn_10p_20spec_chaos_and_proxy_flooders() {
    let proxy_ip: IpAddr = "198.51.100.7".parse().expect("proxy ip");
    let mut o = opts(0x5EED_C4A0);
    o.players = 10;
    o.spectators = Spectators::Open;
    o.max_connections = Some(96);
    o.idle_timeout = Some(Duration::from_secs(5));
    let mut host = MemoryHost::new(o).expect("host");

    // 1. Draft phase: 20 hostile bad-first-message connections from ONE reverse-proxy IP must
    //    NEVER leak into `parting` or lock out subsequent honest joins from that same IP.
    for round in 0..20u32 {
        let attacker = host
            .connect_from(Some(proxy_ip))
            .expect("proxy IP must never lock out after breached strangers");
        {
            let pipe = host.pipe_mut(attacker).expect("attacker pipe");
            match round % 3 {
                0 => pipe.queue_raw_up(&[0xFF; PREAMBLE_LEN]), // bad preamble
                1 => {
                    pipe.queue_preamble(BUILD_ID);
                    // Undecodable postcard payload
                    let bad_payload = [0xFFu8; 8];
                    let mut frame = (bad_payload.len() as u32).to_le_bytes().to_vec();
                    frame.extend_from_slice(&bad_payload);
                    pipe.queue_raw_up(&frame);
                }
                _ => {
                    pipe.queue_preamble(BUILD_ID);
                    // Oversized length prefix
                    let too_big = (MAX_CLIENT_PAYLOAD_LEN as u32 + 1).to_le_bytes();
                    pipe.queue_raw_up(&too_big);
                }
            }
        }
        let _ = host.pump_all(attacker);
        assert!(!host.is_connected(attacker));
        assert_eq!(
            host.parting_count(),
            0,
            "breached attacker {round} must not leak into parting"
        );
    }

    // 2. Join 10 players behind the SAME reverse-proxy IP, with 2 mid-draft RST dropouts who
    //    immediately reconnect and reclaim seats cleanly.
    let mut peers = Vec::new();
    let mut slots = Vec::new();
    let mut rejoins: Vec<SeatKey> = Vec::new();
    for (i, &hero) in TEN_HEROES.iter().enumerate() {
        let peer = hello_from(
            &mut host,
            Some(proxy_ip),
            Role::Bot,
            &format!("p_{i}"),
            None,
        )
        .expect("honest player behind proxy IP admitted");
        let replies = drain_replies(&mut host, peer);
        let (slot, rejoin) = extract_welcome(&replies).expect("welcomed");
        let slot = slot.expect("seat");
        send_msg(
            &mut host,
            peer,
            &ClientMsg::Draft(DraftAction::PickHero(hero)),
        );
        send_msg(
            &mut host,
            peer,
            &ClientMsg::Draft(DraftAction::SetReady(true)),
        );
        peers.push(peer);
        slots.push(slot);
        rejoins.push(rejoin);
    }
    // Mid-draft churn: RST seats 3 and 7, then rejoin fresh players into their released slots.
    for &idx in &[3usize, 7usize] {
        host.rst(peers[idx]);
        let fresh = hello_from(
            &mut host,
            Some(proxy_ip),
            Role::Bot,
            &format!("p_{idx}_re"),
            None,
        )
        .expect("replacement behind proxy IP admitted");
        let replies = drain_replies(&mut host, fresh);
        let (slot, rejoin) = extract_welcome(&replies).expect("re-welcomed");
        assert_eq!(slot, Some(slots[idx]));
        send_msg(
            &mut host,
            fresh,
            &ClientMsg::Draft(DraftAction::PickHero(TEN_HEROES[idx])),
        );
        send_msg(
            &mut host,
            fresh,
            &ClientMsg::Draft(DraftAction::SetReady(true)),
        );
        peers[idx] = fresh;
        rejoins[idx] = rejoin;
    }

    // 3. Connect 20 spectators (4 sharing `proxy_ip` at the per-source keyless watcher cap, 16 on
    //    distinct IPs, half compressed, #19 permanently slow / never draining).
    let mut spectators = Vec::new();
    for i in 0usize..20 {
        let ip = if i < 4 {
            Some(proxy_ip)
        } else {
            Some(IpAddr::from([198, 51, 100, 10 + i as u8]))
        };
        let spec = hello_from(&mut host, ip, Role::Spectator, &format!("w_{i}"), None)
            .expect("spectator admitted");
        let replies = drain_replies(&mut host, spec);
        assert!(extract_welcome(&replies).is_some());
        if i % 2 == 1 {
            send_msg(&mut host, spec, &ClientMsg::Compress(Codec::Deflate));
        }
        spectators.push(spec);
    }

    assert!(host.advance(Duration::ZERO).expect("start match").is_none());
    let mut seat_sessions: Vec<ClientSession> = (0..10)
        .map(|i| {
            let opening = drain_replies(&mut host, peers[i]);
            init_seat_session(opening, peers[i], slots[i], TEN_HEROES[i]).0
        })
        .collect();
    let mut spec_sessions: Vec<ClientSession> = (0..19)
        .map(|i| {
            let opening = drain_replies(&mut host, spectators[i]);
            init_spectator_session(opening).0
        })
        .collect();

    // 4. Advance 15 live ticks, then disconnect 3 players (RST), trigger ally Pause, hammer with
    //    5 more proxy attackers during pause, reconnect all 3 players via `Welcome.rejoin`,
    //    unpause, and play 30 more combat ticks.
    for tick in 1..=15u32 {
        assert!(host.advance(TICK).expect("pre-chaos tick").is_none());
        for i in 0..10 {
            let msgs = drain_replies(&mut host, peers[i]);
            let _ = ingest_all(&mut seat_sessions[i], msgs);
            send_msg(
                &mut host,
                peers[i],
                &ClientMsg::Ack {
                    tick: Tick::new(tick),
                },
            );
        }
        for i in 0..19 {
            let msgs = drain_replies(&mut host, spectators[i]);
            let _ = ingest_all(&mut spec_sessions[i], msgs);
            send_msg(&mut host, spectators[i], &ClientMsg::Pong);
        }
    }

    // Disconnect seats 1, 5, and 8 mid-match.
    for &idx in &[1usize, 5usize, 8usize] {
        host.rst(peers[idx]);
    }
    // Ally on Radiant (seat 0) pauses for disconnected teammate (seat 1).
    send_msg(&mut host, peers[0], &ClientMsg::Match(MatchAction::Pause));
    assert!(host.advance(TICK).expect("pause tick").is_none());

    // Keep healthy peers alive across 4 s of pause while 5 more bad-preamble attackers hit proxy_ip.
    for burst in 0..5 {
        let bad = host
            .connect_from(Some(proxy_ip))
            .expect("proxy IP open during pause");
        host.pipe_mut(bad)
            .expect("bad pipe")
            .queue_raw_up(&[0xEE; PREAMBLE_LEN]);
        let _ = host.pump_all(bad);
        assert_eq!(host.parting_count(), 0);
        // Step 500 ms virtual time and send Pongs for healthy peers.
        assert!(
            host.advance(Duration::from_millis(500))
                .expect("pause step")
                .is_none()
        );
        for i in 0..10 {
            if ![1, 5, 8].contains(&i) {
                send_msg(&mut host, peers[i], &ClientMsg::Pong);
                let msgs = drain_replies(&mut host, peers[i]);
                let _ = ingest_all(&mut seat_sessions[i], msgs);
            }
        }
        for i in 0..19 {
            send_msg(&mut host, spectators[i], &ClientMsg::Pong);
            let msgs = drain_replies(&mut host, spectators[i]);
            let _ = ingest_all(&mut spec_sessions[i], msgs);
        }
        let _ = burst;
    }

    // Reconnect all 3 dropped players through the shared proxy IP using server-minted rejoin keys.
    for &idx in &[1usize, 5usize, 8usize] {
        let re = hello_from(
            &mut host,
            Some(proxy_ip),
            Role::Bot,
            &format!("p_{idx}"),
            Some(rejoins[idx]),
        )
        .expect("dropped player reconnected behind proxy IP");
        let replies = drain_replies(&mut host, re);
        assert_eq!(
            extract_welcome(&replies),
            Some((Some(slots[idx]), rejoins[idx]))
        );
        assert!(seat_sessions[idx].bind_connection(re));
        let (_info, after_start) = split_after_match_start(replies);
        let _ = ingest_all(&mut seat_sessions[idx], after_start);
        peers[idx] = re;
    }

    // Unpause (3 s Dota unpause countdown + 1.5 s live combat = 135 host ticks) and verify every
    // player & 19 active spectators stay synchronized through resume and live combat.
    send_msg(&mut host, peers[0], &ClientMsg::Match(MatchAction::Unpause));
    for step in 0..135u32 {
        assert!(host.advance(TICK).expect("post-reconnect tick").is_none());
        for i in 0..10 {
            let msgs = drain_replies(&mut host, peers[i]);
            let (latest, _) = ingest_all(&mut seat_sessions[i], msgs);
            if latest > 0 {
                send_msg(
                    &mut host,
                    peers[i],
                    &ClientMsg::Ack {
                        tick: Tick::new(latest),
                    },
                );
            } else {
                send_msg(&mut host, peers[i], &ClientMsg::Pong);
            }
        }
        for i in 0..19 {
            let msgs = drain_replies(&mut host, spectators[i]);
            let _ = ingest_all(&mut spec_sessions[i], msgs);
            if step.is_multiple_of(15) {
                send_msg(&mut host, spectators[i], &ClientMsg::Pong);
            }
        }
    }

    let final_tick = seat_sessions[0].tick().expect("seat 0 tick").index();
    assert!(
        final_tick >= 30,
        "match must resume past pause and advance cleanly, got tick {final_tick}"
    );
    for (i, session) in seat_sessions.iter().enumerate() {
        assert_eq!(
            session.tick().expect("seat tick").index(),
            final_tick,
            "reconnected/healthy seat {i} must converge to exact tick {final_tick}"
        );
    }
    for (i, session) in spec_sessions.iter().enumerate() {
        assert_eq!(
            session.tick().expect("spec tick").index(),
            final_tick,
            "spectator {i} must converge to exact tick {final_tick}"
        );
    }

    // 5. Clean match completion: entire Radiant team leaves (forfeit) -> host exits cleanly.
    for (i, &p) in peers.iter().enumerate() {
        if seat_sessions[i].team() == dotaoss_proto::Team::Radiant {
            send_msg(&mut host, p, &ClientMsg::Match(MatchAction::Leave));
        }
    }
    let outcome = host.advance(TICK).expect("forfeit completes match");
    assert!(outcome.is_some(), "match must complete cleanly after chaos");
    assert_eq!(host.parting_count(), 0);
}
