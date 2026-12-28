//! Exercise both sides of the connection without a listener or timer thread.

use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc;
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, FrameReader, PREAMBLE_LEN, PlayerId, Role, SeatKey, ServerMsg, WIRE_PREAMBLE_MAGIC,
    encode_frame_to_vec, encode_preamble,
};

use super::*;
use crate::MonoTime;

const HANG_GUARD: Duration = dotaoss_dev_features::hang_guard();

fn test_preamble() -> [u8; PREAMBLE_LEN] {
    encode_preamble(WIRE_PREAMBLE_MAGIC, crate::test_config().build_id)
}

fn pair(now: MonoTime) -> (Connection, Conn) {
    Connection::in_memory(
        PlayerId(3),
        &Terms {
            events: &mpsc::channel().0,
            inbound: &InboundBudget::default(),
            idle_timeout: Some(Duration::from_secs(5)),
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &Arc::new(AtomicU32::new(7)),
            live: &LiveConnections::default(),
            linger: &Linger::SERVED,
            build_id: crate::test_config().build_id,
        },
        now,
    )
    .unwrap()
}

fn drain_server_preamble(link: &mut Conn, now: MonoTime) {
    let preamble = link.poll_transmit(now).unwrap().expect("server preamble");
    assert_eq!(preamble, test_preamble());
    let len = preamble.len();
    link.written(len).unwrap();
}

#[test]
fn partial_writes_keep_the_frame_and_pings_obey_the_clock() {
    let start = MonoTime::ZERO;
    let (host, mut link) = pair(start);
    drain_server_preamble(&mut link, start);
    let hello = ClientMsg::hello(Role::Referee, "observer", None);
    let mut bytes = test_preamble().to_vec();
    bytes.extend_from_slice(&encode_frame_to_vec(&hello).unwrap());
    let mut fragments = bytes.as_slice();
    let NetEvent::Msg(id, received) = link.receive(start, &mut fragments).unwrap() else {
        panic!("a whole greeting reaches the host")
    };
    assert_eq!(id, PlayerId(3));
    assert_eq!(received.into_message(), hello);
    host.greet();
    host.send(&ServerMsg::Echo { id: 29 });
    let first = link.poll_transmit(start).unwrap().unwrap()[0];
    link.written(1).unwrap();
    let due = start + PING_INTERVAL;
    let mut reader = FrameReader::new();
    reader.push(&[first]).unwrap();
    for expected in [ServerMsg::Echo { id: 29 }, ServerMsg::Ping] {
        let rest = link.poll_transmit(due).unwrap().unwrap();
        reader.push(rest).unwrap();
        let len = rest.len();
        link.written(len).unwrap();
        assert_eq!(reader.next_message::<ServerMsg>().unwrap(), Some(expected));
    }
    assert!(link.poll_transmit(due).unwrap().is_none());
    assert!(link.written(1).is_err());
    assert!(link.poll_transmit(start).is_err());
    assert!(
        link.on_timeout(start + Duration::from_secs(5) - Duration::from_nanos(1))
            .is_none()
    );
    assert!(matches!(
        link.on_timeout(start + Duration::from_secs(5)),
        Some(NetEvent::Disconnected(PlayerId(3)))
    ));
    assert!(link.on_timeout(start + Duration::from_secs(6)).is_none());
}

#[test]
fn an_oversized_prefix_ends_only_its_link_before_payload_arrives() {
    let now = MonoTime::ZERO;
    let (_host, mut link) = pair(now);
    let preamble = test_preamble();
    assert!(link.receive(now, &mut preamble.as_slice()).is_none());
    let len = dotaoss_proto::MAX_CLIENT_PAYLOAD_LEN + 1;
    let prefix = (len as u32).to_le_bytes();
    assert!(link.receive(now, &mut &prefix[..3]).is_none());
    assert!(
        matches!(link.receive(now, &mut &prefix[3..]), Some(NetEvent::Breached(PlayerId(3), Breach::Oversized { len: announced })) if announced == len)
    );
    let frame = encode_frame_to_vec(&ClientMsg::Pong).unwrap();
    assert!(link.receive(now, &mut frame.as_slice()).is_none());
}

#[test]
fn preamble_mismatch_on_memory_link_reports_both_build_ids() {
    let now = MonoTime::ZERO;
    let server_id = [0x11; 32];
    let client_id = [0x22; 32];
    let (_host, mut link) = Connection::in_memory(
        PlayerId(9),
        &Terms {
            events: &mpsc::channel().0,
            inbound: &InboundBudget::default(),
            idle_timeout: None,
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &Arc::new(AtomicU32::new(0)),
            live: &LiveConnections::default(),
            linger: &Linger::SERVED,
            build_id: server_id,
        },
        now,
    )
    .unwrap();
    // Client sends wrong build preamble -> server breaches with BuildMismatch.
    let bad = encode_preamble(WIRE_PREAMBLE_MAGIC, client_id);
    let mut bad_slice = bad.as_slice();
    assert!(matches!(
        link.receive(now, &mut bad_slice),
        Some(NetEvent::Breached(PlayerId(9), Breach::BuildMismatch { theirs })) if theirs == client_id
    ));
    // Client reads server's preamble -> gets BuildMismatchError naming both 12-hex prefixes.
    let mut client = client::Stream::new(client_id);
    let mut server_bytes = link.poll_transmit(now).unwrap().expect("server preamble");
    let err = client
        .next(&mut server_bytes)
        .expect_err("client must reject mismatched server build");
    assert_eq!(
        crate::build_mismatch(&err),
        Some(crate::BuildMismatchError {
            ours: client_id,
            theirs: server_id,
        })
    );
    let text = err.to_string();
    assert!(
        text.contains(&dotaoss_proto::build_id_short_hex(&client_id)),
        "{text}"
    );
    assert!(
        text.contains(&dotaoss_proto::build_id_short_hex(&server_id)),
        "{text}"
    );
}

use crate::client::{self, Delivery};
use crate::{Greeting, Transport};
use dotaoss_proto::{HeroId, SlotId, TickMode};
use std::io;

/// Reliable transport. Lost packets stall until the retransmission, so
/// the byte stream remains ordered. A write may deliver just a prefix.
struct Network {
    seed: u64,
    state: u64,
    budget: usize,
    start: MonoTime,
    elapsed: Duration,
    server: Connection,
    link: Conn,
    client: client::Conn,
    stream: client::Stream,
    pending: Vec<u8>,
    actions: Vec<ClientMsg>,
}

impl Network {
    fn new(seed: u64) -> Self {
        let start = MonoTime::ZERO;
        let (server, link) = pair(start);
        let mut net = Self {
            seed,
            state: seed,
            budget: 8192,
            start,
            elapsed: Duration::ZERO,
            server,
            link,
            client: client::Conn::default(),
            stream: client::Stream::new(crate::test_config().build_id),
            pending: Vec::new(),
            actions: Vec::new(),
        };
        let preamble = test_preamble();
        assert!(net.link.receive(start, &mut preamble.as_slice()).is_none());
        net
    }

    fn packet(&mut self) -> usize {
        assert!(
            self.budget > 0,
            "network made no progress, seed {}",
            self.seed
        );
        self.budget -= 1;
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        let delay = if x & 7 == 0 { 25 } else { (x >> 3) % 5 };
        self.elapsed += Duration::from_millis(delay);
        ((x >> 12) % 19 + 1) as usize
    }

    fn accept(&mut self, event: NetEvent) {
        let NetEvent::Msg(id, queued) = event else {
            panic!("unexpected connection loss, seed {}", self.seed);
        };
        let msg = queued.into_message();
        if let Ok(hello) = Greeting::from_message(msg.clone()) {
            assert_eq!(hello.role, Role::Bot);
            self.server.seat();
            self.server.send(&ServerMsg::Welcome {
                player_id: id,
                slot: Some(SlotId::of::<1>()),
                tick_rate: 30,
                mode: TickMode::Realtime,
                rejoin: SeatKey([0x77; 32]),
            });
        }
        if matches!(msg, ClientMsg::Compress(_)) {
            self.server.compress();
        }
        self.actions.push(msg);
    }
}

impl Transport for Network {
    fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
        self.client.sent(self.elapsed, msg);
        let frame = client::encode(msg)?;
        let mut rest = frame.as_slice();
        while !rest.is_empty() {
            let n = self.packet().min(rest.len());
            let mut part = &rest[..n];
            if let Some(event) = self.link.receive(self.start + self.elapsed, &mut part) {
                self.accept(event);
            }
            assert!(part.is_empty(), "seed {}", self.seed);
            rest = &rest[n..];
        }
        Ok(())
    }

    fn recv(&mut self) -> io::Result<Option<ServerMsg>> {
        loop {
            let mut fragment = self.pending.as_slice();
            let decoded = self.stream.next(&mut fragment)?;
            self.pending.drain(..self.pending.len() - fragment.len());
            if let Some(msg) = decoded {
                match self.client.on_message(self.elapsed, &msg) {
                    Delivery::Application => return Ok(Some(msg)),
                    Delivery::Pong => self.send(&ClientMsg::Pong)?,
                    Delivery::Consumed => {}
                }
                continue;
            }
            let n = self.packet();
            let Some(bytes) = self.link.poll_transmit(self.start + self.elapsed)? else {
                return Ok(None);
            };
            let n = n.min(bytes.len());
            self.pending.extend_from_slice(&bytes[..n]);
            self.link.written(n)?;
        }
    }
}

#[test]
fn seeded_stalls_keep_the_opening_receipts_and_every_skipped_tick_in_order() {
    for seed in [1, 77, 20261212, 0xfeedbeef] {
        let mut net = Network::new(seed);
        let build = crate::test_config();
        let hero = HeroId::PUDGE;
        let hello = Greeting {
            role: Role::Bot,
            name: "bot".into(),
            key: None,
            agent: Some("v1".into()),
        };
        let seat = build.join(&mut net, hello, hero).unwrap();
        assert_eq!(seat.slot, SlotId::of::<1>(), "seed {seed}");
        assert_eq!(
            net.actions[1..],
            [
                ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(hero)),
                ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(true)),
            ],
            "seed {seed}"
        );
        net.send(&ClientMsg::Compress(dotaoss_proto::Codec::Deflate))
            .unwrap();
        let probe = net.client.probe(net.elapsed).unwrap();
        net.send(&probe).unwrap();
        net.send(&ClientMsg::SeatOrder {
            seq: 1,
            seen: None,
            order: dotaoss_proto::SeatOrder::Glyph,
        })
        .unwrap();
        for tick in 1..=4 {
            let tick_id = dotaoss_proto::Tick::new(tick);
            let mut rec = dotaoss_proto::SideRecord::empty(dotaoss_proto::Team::Radiant);
            rec.tick = tick_id;
            rec.view.tick = tick_id;
            rec.view.viewer = Some(dotaoss_proto::Team::Radiant);
            let bytes = encode_frame_to_vec(&ServerMsg::Tick(Box::new(rec))).unwrap();
            net.server
                .send_tick(bytes, tick_id, Arc::from([]), None, false);
        }
        net.elapsed += PING_INTERVAL;
        for tick in [1, 4] {
            let Some(ServerMsg::Tick(rec)) = net.recv().unwrap() else {
                panic!("missing tick, seed {seed}")
            };
            assert_eq!(rec.tick, dotaoss_proto::Tick::new(tick), "seed {seed}");
            assert_eq!(rec.view.tick, dotaoss_proto::Tick::new(tick), "seed {seed}");
            let skipped: Vec<_> = rec
                .view
                .skipped_ticks
                .iter()
                .map(|entry| entry.tick.index())
                .collect();
            assert_eq!(skipped, (2..tick).collect::<Vec<_>>(), "seed {seed}");
            assert!(rec.events.is_empty(), "seed {seed}");
        }
        assert_eq!(
            net.client.receipts().last().unwrap().tick,
            dotaoss_proto::Tick::new(8),
            "seed {seed}"
        );
        assert_eq!(net.client.receipts().pending(), 0, "seed {seed}");
        assert!(net.client.ping().is_some(), "seed {seed}");
        assert_eq!(
            net.actions.len(),
            5,
            "control frames reached the host, seed {seed}"
        );
        net.server.close_and_wait();
        assert_eq!(net.recv().unwrap(), None, "seed {seed}");
        assert!(net.link.is_closed(), "seed {seed}");
    }
}

#[test]
fn traffic_cannot_extend_a_greeting_deadline_but_a_grant_cancels_it() {
    let start = MonoTime::ZERO;
    let (pending_host, mut pending) = pair(start);
    let (admitted_host, mut admitted) = pair(start);
    admitted_host.greet();

    let mut ping = test_preamble().to_vec();
    ping.extend_from_slice(&encode_frame_to_vec(&ClientMsg::Pong).unwrap());
    let pong = encode_frame_to_vec(&ClientMsg::Pong).unwrap();
    for i in 1..10 {
        let now = start + Duration::from_secs(i);
        let bytes = if i == 1 {
            ping.as_slice()
        } else {
            pong.as_slice()
        };
        for link in [&mut pending, &mut admitted] {
            let mut slice = bytes;
            assert!(link.receive(now, &mut slice).is_none());
        }
    }
    let deadline = start + HELLO_DEADLINE;
    assert!(
        pending
            .on_timeout(deadline - Duration::from_nanos(1))
            .is_none()
    );
    assert!(
        matches!(pending.on_timeout(deadline), Some(NetEvent::Disconnected(id)) if id == pending_host.id)
    );
    assert!(admitted.on_timeout(deadline).is_none());
    assert!(!admitted.is_closed());
}

#[test]
fn coalescing_keeps_castability_with_its_snapshot() {
    use dotaoss_proto::{SideRecord, Team, Tick};
    let now = MonoTime::ZERO;
    let (host, mut link) = pair(now);
    drain_server_preamble(&mut link, now);
    host.seat();
    for tick in 1..=3 {
        let tick_id = Tick::new(tick);
        let mut rec = SideRecord::empty(Team::Radiant);
        rec.tick = tick_id;
        rec.view.tick = tick_id;
        rec.view.viewer = Some(Team::Radiant);
        let msg = ServerMsg::Tick(Box::new(rec));
        let observation = ServerMsg::WorkshopCastability(dotaoss_proto::WorkshopCastabilityView {
            tick: tick_id,
            team: Team::Radiant,
            units: Vec::new(),
        });
        host.send_tick(
            encode_frame_to_vec(&msg).expect("tick encodes"),
            tick_id,
            Arc::from([]),
            Some(encode_frame_to_vec(&observation).expect("observation encodes")),
            false,
        );
    }
    for (tick, skipped) in [(1, None), (3, Some(2))] {
        let mut reader = FrameReader::new();
        let frame = link.poll_transmit(now).unwrap().expect("queued tick");
        let len = frame.len();
        reader.push(frame).unwrap();
        link.written(len).unwrap();
        let messages: [Option<ServerMsg>; 3] =
            core::array::from_fn(|_| reader.next_message().expect("decodable frame"));
        assert!(matches!(messages, [
            Some(ServerMsg::WorkshopCastability(workshop)),
            Some(ServerMsg::Tick(rec)),
            None,
        ] if workshop.tick == Tick::new(tick)
            && rec.tick == Tick::new(tick)
            && rec.view.tick == Tick::new(tick)
            && rec.view.skipped_ticks.iter().map(|s| s.tick.index()).eq(skipped)));
    }
    assert!(link.poll_transmit(now).unwrap().is_none());
}

#[test]
fn a_recorded_peer_preserves_frames_and_reports_a_bad_prefix_after_the_greeting() {
    let hello = ClientMsg::hello(Role::Bot, "recorded", None);
    let ready = ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(true));
    let mut bytes = test_preamble().to_vec();
    bytes.extend(encode_frame_to_vec(&hello).unwrap());
    bytes.extend(encode_frame_to_vec(&ready).unwrap());
    let len = dotaoss_proto::MAX_CLIENT_PAYLOAD_LEN + 1;
    bytes.extend((len as u32).to_le_bytes());
    let start = MonoTime::ZERO;
    let (host, mut link) = pair(start);
    let mut remaining = bytes.as_slice();
    for expected in [hello, ready] {
        let Some(NetEvent::Msg(who, msg)) = link.receive(start, &mut remaining) else {
            panic!("expected a client message");
        };
        assert_eq!(who, host.id);
        assert_eq!(msg.into_message(), expected);
        host.seat();
    }
    assert!(matches!(link.receive(start, &mut remaining),
        Some(NetEvent::Breached(who, Breach::Oversized { len: reported })) if who == host.id && reported == len));
    host.close_and_wait();
}

#[cfg(feature = "native")]
#[test]
fn tcp_preamble_mismatch_closes_and_reports_build_mismatch_both_sides() {
    let server_id = [0xaa; 32];
    let client_id = [0xbb; 32];
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let (tx, rx) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let time = HeldTime::start().expect("runtime");
    let deadlines = time.deadlines();

    let client_thread = std::thread::spawn(move || {
        let cfg = crate::ClientConfig {
            build_id: client_id,
        };
        let mut link = crate::Link::open(
            crate::Endpoint::parse(&addr.to_string()).expect("endpoint"),
            HANG_GUARD,
            cfg,
        )
        .expect("open tcp");
        cfg.greet(
            &mut link,
            Greeting {
                role: Role::Bot,
                name: "client".into(),
                key: None,
                agent: None,
            },
        )
    });

    let (socket, _) = listener.accept().expect("accept");
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_secs(5)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &Linger::SERVED,
        build_id: server_id,
    };
    let conn = Connection::spawn(
        PlayerId(1),
        Box::new(socket),
        &terms,
        &deadlines,
        HELLO_DEADLINE,
    )
    .expect("spawn");
    let event = rx.recv_timeout(HANG_GUARD).expect("server event");
    assert!(
        matches!(event, NetEvent::Breached(PlayerId(1), Breach::BuildMismatch { theirs }) if theirs == client_id),
        "expected server BuildMismatch breach"
    );
    conn.close();

    let err = client_thread
        .join()
        .expect("client thread")
        .expect_err("client must fail greet on build mismatch");
    assert!(
        matches!(err, crate::HandshakeError::BuildMismatch { ours, theirs } if ours == client_id && theirs == server_id),
        "unexpected client error: {err:?}"
    );
    let rendered = err.to_string();
    assert!(
        rendered.contains(&dotaoss_proto::build_id_short_hex(&client_id)),
        "{rendered}"
    );
    assert!(
        rendered.contains(&dotaoss_proto::build_id_short_hex(&server_id)),
        "{rendered}"
    );
}

#[cfg(all(feature = "native", feature = "websocket", feature = "tokio"))]
#[test]
fn websocket_preamble_mismatch_closes_and_reports_build_mismatch_both_sides() {
    let server_id = [0xcc; 32];
    let client_id = [0xdd; 32];
    let (tx, rx) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let time = HeldTime::start().expect("runtime");
    let deadlines = time.deadlines();
    let ws_tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ws");
    let addr = ws_tcp.local_addr().expect("ws addr");
    let ws_listener = crate::server::WsListener::new(ws_tcp, None);
    let (handle, _) = deadlines.runtime_handle().expect("handle");
    let pending = super::pending::PendingAdmissions::start_on(&handle);
    ws_listener
        .spawn_on(&handle, tx.clone(), pending, None)
        .expect("start ws");

    let client_thread = std::thread::spawn(move || {
        let cfg = crate::ClientConfig {
            build_id: client_id,
        };
        let mut link = crate::Link::open(
            crate::Endpoint::parse(&format!("ws://{addr}")).expect("endpoint"),
            HANG_GUARD,
            cfg,
        )
        .expect("open ws");
        cfg.greet(
            &mut link,
            Greeting {
                role: Role::Bot,
                name: "ws-client".into(),
                key: None,
                agent: None,
            },
        )
    });

    let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("connected") else {
        panic!("expected Connected event");
    };
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_secs(5)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &Linger::SERVED,
        build_id: server_id,
    };
    let conn =
        Connection::spawn(PlayerId(2), stream, &terms, &deadlines, HELLO_DEADLINE).expect("spawn");
    let event = rx.recv_timeout(HANG_GUARD).expect("server event");
    assert!(
        matches!(event, NetEvent::Breached(PlayerId(2), Breach::BuildMismatch { theirs }) if theirs == client_id),
        "expected server BuildMismatch breach on WS"
    );
    conn.close();

    let err = client_thread
        .join()
        .expect("client thread")
        .expect_err("ws client must fail greet on build mismatch");
    assert!(
        matches!(err, crate::HandshakeError::BuildMismatch { ours, theirs } if ours == client_id && theirs == server_id),
        "unexpected ws client error: {err:?}"
    );
}

#[cfg(all(feature = "native", feature = "websocket", feature = "tokio"))]
#[test]
fn websocket_preamble_mismatch_after_server_close_reports_build_mismatch() {
    for zero_linger in [false, true] {
        for redial in [crate::Redial::DEFAULT, crate::Redial::OFF] {
            let server_id = [0xcc; 32];
            let client_id = [0xdd; 32];
            let (tx, rx) = mpsc::channel();
            let (go_tx, go_rx) = mpsc::channel();
            let live = LiveConnections::default();
            let inbound = InboundBudget::default();
            let tick = Arc::new(AtomicU32::new(0));
            let time = HeldTime::start().expect("runtime");
            let deadlines = time.deadlines();
            let ws_tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ws");
            let addr = ws_tcp.local_addr().expect("ws addr");
            let ws_listener = crate::server::WsListener::new(ws_tcp, None);
            let (handle, _) = deadlines.runtime_handle().expect("handle");
            let pending = super::pending::PendingAdmissions::start_on(&handle);
            ws_listener
                .spawn_on(&handle, tx.clone(), pending, None)
                .expect("start ws");

            let client_thread = std::thread::spawn(move || {
                let cfg = crate::ClientConfig {
                    build_id: client_id,
                };
                let mut link = crate::Link::open(
                    crate::Endpoint::parse(&format!("ws://{addr}")).expect("endpoint"),
                    HANG_GUARD,
                    cfg,
                )
                .expect("open ws")
                .with_redial(redial);
                go_rx.recv_timeout(HANG_GUARD).expect("server closed");
                cfg.greet(
                    &mut link,
                    Greeting {
                        role: Role::Bot,
                        name: "ws-client".into(),
                        key: None,
                        agent: None,
                    },
                )
            });

            let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("connected")
            else {
                panic!("expected Connected event");
            };
            let linger = if zero_linger {
                Linger::For(Duration::ZERO)
            } else {
                Linger::SERVED
            };
            let terms = Terms {
                events: &tx,
                inbound: &inbound,
                idle_timeout: Some(Duration::from_secs(5)),
                messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
                world_tick: &tick,
                live: &live,
                linger: &linger,
                build_id: server_id,
            };
            let conn = Connection::spawn(PlayerId(2), stream, &terms, &deadlines, HELLO_DEADLINE)
                .expect("spawn");
            // Wait until the mismatch reader has closed the outbox and the writer has flushed both
            // the server's 40-byte preamble and the WebSocket Close frame before the client sends Hello.
            conn.wait_sent();
            if zero_linger {
                let event = rx.recv_timeout(HANG_GUARD).expect("server event");
                assert!(
                    matches!(event, NetEvent::Breached(PlayerId(2), Breach::BuildMismatch { theirs }) if theirs == client_id),
                    "expected server BuildMismatch breach on WS"
                );
                let deadline = std::time::Instant::now() + HANG_GUARD;
                while live.count() > 0 {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "server tasks did not finish after zero-linger close"
                    );
                    std::thread::yield_now();
                }
            }
            go_tx.send(()).expect("signal client");

            let err = client_thread
                .join()
                .expect("client thread")
                .expect_err("ws client must fail greet on build mismatch");
            assert!(
                matches!(err, crate::HandshakeError::BuildMismatch { ours, theirs } if ours == client_id && theirs == server_id),
                "unexpected ws client error (zero_linger={zero_linger}, redial={redial:?}): {err:?}"
            );
            if !zero_linger {
                let event = rx.recv_timeout(HANG_GUARD).expect("server event");
                assert!(
                    matches!(event, NetEvent::Breached(PlayerId(2), Breach::BuildMismatch { theirs }) if theirs == client_id),
                    "expected server BuildMismatch breach on WS after client closed"
                );
                let deadline = std::time::Instant::now() + HANG_GUARD;
                while live.count() > 0 {
                    assert!(
                        std::time::Instant::now() < deadline,
                        "server tasks did not finish after client closed"
                    );
                    std::thread::yield_now();
                }
            }
            assert!(
                rx.try_recv().is_err(),
                "BuildMismatch must be the reader's single final event"
            );
        }
    }
}

#[cfg(all(feature = "native", feature = "websocket", feature = "tokio"))]
#[test]
fn mismatched_peer_flooding_past_drain_cap_emits_single_build_mismatch() {
    use std::io::Write;
    use std::net::TcpStream;

    let server_id = [0xaa; 32];
    let client_id = [0xbb; 32];

    // 1. TCP mismatched peer stays open and floods past MAX_LET_GO_DRAIN_BYTES while linger is held.
    {
        let tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = tcp.local_addr().expect("addr");
        let (tx, rx) = mpsc::channel();
        let live = LiveConnections::default();
        let inbound = InboundBudget::default();
        let tick = Arc::new(AtomicU32::new(0));
        let switch = LingerSwitch::default();
        let linger = Linger::Held(switch.clone());
        let time = HeldTime::start().expect("runtime");
        let deadlines = time.deadlines();
        Listeners::from(tcp)
            .start_with_deadlines(&tx, deadlines.clone())
            .expect("listeners start");

        let mut peer = TcpStream::connect(addr).expect("connect");
        peer.set_write_timeout(Some(HANG_GUARD))
            .expect("write timeout");
        peer.write_all(&dotaoss_proto::encode_preamble(
            WIRE_PREAMBLE_MAGIC,
            client_id,
        ))
        .expect("preamble");

        let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("connected") else {
            panic!("expected Connected");
        };
        let terms = Terms {
            events: &tx,
            inbound: &inbound,
            idle_timeout: Some(Duration::from_secs(300)),
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &tick,
            live: &live,
            linger: &linger,
            build_id: server_id,
        };
        let conn = Connection::spawn(PlayerId(1), stream, &terms, &deadlines, HELLO_DEADLINE)
            .expect("spawn");
        conn.wait_sent();
        assert!(
            rx.try_recv().is_err(),
            "Breached must wait until the bounded drain ends"
        );

        let flood = vec![0u8; 96 * 1024];
        drop(peer.write_all(&flood));

        let event = rx
            .recv_timeout(HANG_GUARD)
            .expect("flooding mismatched TCP peer must be cut off at drain cap");
        assert!(
            matches!(event, NetEvent::Breached(PlayerId(1), Breach::BuildMismatch { theirs }) if theirs == client_id),
            "expected BuildMismatch after exceeding drain cap"
        );
        switch.fire();
        drop(peer);
        let deadline = std::time::Instant::now() + HANG_GUARD;
        while live.count() > 0 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(
            rx.try_recv().is_err(),
            "flooding mismatched TCP peer must emit exactly one event"
        );
        drop(conn);
        drop(deadlines);
    }

    // 2. WebSocket mismatched peer stays open and floods frames past MAX_LET_GO_DRAIN_BYTES.
    {
        let ws_tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ws");
        let addr = ws_tcp.local_addr().expect("ws addr");
        let (tx, rx) = mpsc::channel();
        let live = LiveConnections::default();
        let inbound = InboundBudget::default();
        let tick = Arc::new(AtomicU32::new(0));
        let switch = LingerSwitch::default();
        let linger = Linger::Held(switch.clone());
        let time = HeldTime::start().expect("runtime");
        let deadlines = time.deadlines();
        let (handle, _) = deadlines.runtime_handle().expect("handle");
        let pending = super::pending::PendingAdmissions::start_on(&handle);
        crate::server::WsListener::new(ws_tcp, None)
            .spawn_on(&handle, tx.clone(), pending, None)
            .expect("start ws");

        let socket = TcpStream::connect(addr).expect("connect ws");
        socket
            .set_write_timeout(Some(HANG_GUARD))
            .expect("write timeout");
        let (mut ws, _) = tungstenite::client(format!("ws://{addr}"), socket).expect("upgrade");
        ws.send(tungstenite::Message::Binary(
            dotaoss_proto::encode_preamble(WIRE_PREAMBLE_MAGIC, client_id)
                .to_vec()
                .into(),
        ))
        .expect("ws preamble");

        let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("ws connected") else {
            panic!("expected WS Connected");
        };
        let terms = Terms {
            events: &tx,
            inbound: &inbound,
            idle_timeout: Some(Duration::from_secs(300)),
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &tick,
            live: &live,
            linger: &linger,
            build_id: server_id,
        };
        let conn = Connection::spawn(PlayerId(2), stream, &terms, &deadlines, HELLO_DEADLINE)
            .expect("spawn");
        conn.wait_sent();
        assert!(
            rx.try_recv().is_err(),
            "WS Breached must wait until the bounded drain ends"
        );

        let chunk: tungstenite::Bytes = vec![0u8; 1024].into();
        for _ in 0..96 {
            if ws
                .send(tungstenite::Message::Binary(chunk.clone()))
                .is_err()
            {
                break;
            }
        }

        let event = rx
            .recv_timeout(HANG_GUARD)
            .expect("flooding mismatched WS peer must be cut off at drain cap");
        assert!(
            matches!(event, NetEvent::Breached(PlayerId(2), Breach::BuildMismatch { theirs }) if theirs == client_id),
            "expected WS BuildMismatch after exceeding drain cap"
        );
        switch.fire();
        drop(ws);
        let deadline = std::time::Instant::now() + HANG_GUARD;
        while live.count() > 0 {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert!(
            rx.try_recv().is_err(),
            "flooding mismatched WS peer must emit exactly one event"
        );
        drop(conn);
        drop(deadlines);
    }
}

#[cfg(all(feature = "native", feature = "websocket", feature = "tokio"))]
#[test]
fn silent_mismatched_peer_terminates_at_deadline_with_single_build_mismatch() {
    use std::io::Write;
    use std::net::TcpStream;

    let server_id = [0x11; 32];
    let client_id = [0x22; 32];

    for (use_ws, hold_linger) in [(false, false), (true, false), (false, true)] {
        let tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = tcp.local_addr().expect("addr");
        let (tx, rx) = mpsc::channel();
        let live = LiveConnections::default();
        let inbound = InboundBudget::default();
        let tick = Arc::new(AtomicU32::new(0));
        let switch = LingerSwitch::default();
        let linger = if hold_linger {
            Linger::Held(switch.clone())
        } else {
            Linger::SERVED
        };
        let time = HeldTime::start().expect("runtime");
        let deadlines = time.deadlines();
        if use_ws {
            let (handle, _) = deadlines.runtime_handle().expect("handle");
            let pending = super::pending::PendingAdmissions::start_on(&handle);
            crate::server::WsListener::new(tcp, None)
                .spawn_on(&handle, tx.clone(), pending, None)
                .expect("start ws");
        } else {
            Listeners::from(tcp)
                .start_with_deadlines(&tx, deadlines.clone())
                .expect("listeners start");
        }

        // Keep the silent peer open for the whole test so only the server's timer can end it.
        let _peer_guard: Box<dyn std::any::Any> = if use_ws {
            let socket = TcpStream::connect(addr).expect("connect ws");
            socket
                .set_write_timeout(Some(HANG_GUARD))
                .expect("write timeout");
            let (mut ws, _) = tungstenite::client(format!("ws://{addr}"), socket).expect("upgrade");
            ws.send(tungstenite::Message::Binary(
                dotaoss_proto::encode_preamble(WIRE_PREAMBLE_MAGIC, client_id)
                    .to_vec()
                    .into(),
            ))
            .expect("ws preamble");
            Box::new(ws)
        } else {
            let mut peer = TcpStream::connect(addr).expect("connect");
            peer.set_write_timeout(Some(HANG_GUARD))
                .expect("write timeout");
            peer.write_all(&dotaoss_proto::encode_preamble(
                WIRE_PREAMBLE_MAGIC,
                client_id,
            ))
            .expect("preamble");
            Box::new(peer)
        };

        let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("connected") else {
            panic!("expected Connected");
        };
        let terms = Terms {
            events: &tx,
            inbound: &inbound,
            idle_timeout: Some(Duration::from_secs(300)),
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &tick,
            live: &live,
            linger: &linger,
            build_id: server_id,
        };
        let conn = Connection::spawn(PlayerId(3), stream, &terms, &deadlines, HELLO_DEADLINE)
            .expect("spawn");
        conn.wait_sent();
        assert_eq!(
            live.count(),
            1,
            "silent mismatched peer remains live while draining"
        );
        assert!(
            rx.try_recv().is_err(),
            "Breached must not fire while silent mismatched peer is still draining"
        );

        // Advance past LINGER (when using Linger::SERVED) or past the hard stranger cutoff
        // (when linger is held indefinitely).
        let step = if hold_linger {
            HELLO_DEADLINE + crate::server::STRANGER_CLOSE_GRACE + Duration::from_secs(1)
        } else {
            Duration::from_secs(11)
        };
        time.advance(step);

        let event = rx.recv_timeout(HANG_GUARD).expect("deadline breach");
        assert!(
            matches!(event, NetEvent::Breached(PlayerId(3), Breach::BuildMismatch { theirs }) if theirs == client_id),
            "expected BuildMismatch at deadline (use_ws={use_ws}, hold_linger={hold_linger})"
        );
        let deadline = std::time::Instant::now() + HANG_GUARD;
        while live.count() > 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "live connection did not exit after deadline (use_ws={use_ws}, hold_linger={hold_linger})"
            );
            std::thread::yield_now();
        }
        assert!(
            rx.try_recv().is_err(),
            "silent mismatched peer must emit exactly one event"
        );
        drop(conn);
        drop(deadlines);
    }
}

#[cfg(all(feature = "native", feature = "tokio"))]
#[test]
fn async_link_greet_after_mismatched_server_close_reports_build_mismatch() {
    let server_id = [0xcc; 32];
    let client_id = [0xdd; 32];
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = tcp.local_addr().expect("addr");
    let (tx, rx) = mpsc::channel();
    let (go_tx, go_rx) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let time = HeldTime::start().expect("runtime");
    let deadlines = time.deadlines();

    let client = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("client runtime");
        rt.block_on(async move {
            let cfg = crate::ClientConfig {
                build_id: client_id,
            };
            let mut link = crate::AsyncLink::connect(&addr.to_string(), HANG_GUARD, cfg)
                .await
                .expect("connect");
            go_rx.recv_timeout(HANG_GUARD).expect("server closed");
            link.greet(Greeting {
                role: Role::Bot,
                name: "async-client".into(),
                key: None,
                agent: None,
            })
            .await
        })
    });

    let (stream, _) = tcp.accept().expect("accept");
    let linger = Linger::For(Duration::ZERO);
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_secs(300)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &linger,
        build_id: server_id,
    };
    let conn = Connection::spawn(
        PlayerId(1),
        Box::new(stream),
        &terms,
        &deadlines,
        HELLO_DEADLINE,
    )
    .expect("spawn");
    let event = rx.recv_timeout(HANG_GUARD).expect("server breach");
    assert!(
        matches!(event, NetEvent::Breached(PlayerId(1), Breach::BuildMismatch { theirs }) if theirs == client_id),
        "expected server BuildMismatch breach"
    );
    let deadline = std::time::Instant::now() + HANG_GUARD;
    while live.count() > 0 {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    go_tx.send(()).expect("signal client");

    let err = client
        .join()
        .expect("client thread")
        .expect_err("async client must fail greet on build mismatch");
    assert!(
        matches!(err, crate::HandshakeError::BuildMismatch { ours, theirs } if ours == client_id && theirs == server_id),
        "unexpected async client error: {err:?}"
    );
    drop(conn);
    drop(deadlines);
}

#[test]
fn async_tokio_client_speaks_to_async_tokio_server_driver() {
    let build_id = crate::test_config().build_id;
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = tcp.local_addr().expect("addr");
    let (tx, rx) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let time = HeldTime::start().expect("runtime");
    let deadlines = time.deadlines();
    Listeners::from(tcp)
        .start_with_deadlines(&tx, deadlines.clone())
        .expect("listeners start");

    let client_task = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("client runtime");
        rt.block_on(async move {
            let cfg = crate::ClientConfig { build_id };
            let mut link = crate::AsyncLink::connect(&addr.to_string(), HANG_GUARD, cfg)
                .await
                .expect("async connect");
            let welcome = link
                .greet(Greeting {
                    role: Role::Bot,
                    name: "async-bot".into(),
                    key: None,
                    agent: None,
                })
                .await
                .expect("async greet");
            assert_eq!(welcome.slot, Some(SlotId::of::<0>()));
            let echo = link.recv().await.expect("recv echo");
            assert_eq!(echo, Some(ServerMsg::Echo { id: 99 }));
            let eof = link.recv().await.expect("recv clean close");
            assert_eq!(eof, None);
        });
    });

    let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("connected") else {
        panic!("expected Connected event");
    };
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_secs(5)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &Linger::SERVED,
        build_id,
    };
    let conn =
        Connection::spawn(PlayerId(1), stream, &terms, &deadlines, HELLO_DEADLINE).expect("spawn");
    let NetEvent::Msg(PlayerId(1), queued) = rx.recv_timeout(HANG_GUARD).expect("hello") else {
        panic!("expected Hello message");
    };
    assert!(Greeting::from_message(queued.into_message()).is_ok());
    conn.seat();
    conn.send(&ServerMsg::Welcome {
        player_id: PlayerId(1),
        slot: Some(SlotId::of::<0>()),
        tick_rate: 30,
        mode: TickMode::Realtime,
        rejoin: SeatKey([0x55; 32]),
    });
    conn.send(&ServerMsg::Echo { id: 99 });
    conn.close_and_wait();
    client_task.join().expect("async client finished");
    drop(conn);
    drop(deadlines);
}

#[test]
fn async_tokio_client_compresses_and_answers_compressed_pings() {
    let build_id = crate::test_config().build_id;
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = tcp.local_addr().expect("addr");
    let (tx, rx) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let time = HeldTime::start().expect("runtime");
    let deadlines = time.deadlines();
    Listeners::from(tcp)
        .start_with_deadlines(&tx, deadlines.clone())
        .expect("listeners start");

    let client_task = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("client runtime");
        rt.block_on(async move {
            let cfg = crate::ClientConfig { build_id };
            let mut link = crate::AsyncLink::connect(&addr.to_string(), HANG_GUARD, cfg)
                .await
                .expect("async connect");
            let welcome = link
                .greet(Greeting {
                    role: Role::Bot,
                    name: "async-compress".into(),
                    key: None,
                    agent: None,
                })
                .await
                .expect("async greet");
            assert_eq!(welcome.slot, Some(SlotId::of::<0>()));
            link.send(&ClientMsg::Compress(dotaoss_proto::Codec::Deflate))
                .await
                .expect("send compress");
            // Server sends a compressed Ping followed by a compressed Echo; AsyncLink must unpack
            // ServerMsg::Compressed, auto-answer the Ping with Pong, and deliver Echo { id: 42 }.
            let msg = link.recv().await.expect("recv unpacked echo");
            assert_eq!(msg, Some(ServerMsg::Echo { id: 42 }));
            let eof = link.recv().await.expect("recv clean close");
            assert_eq!(eof, None);
        });
    });

    let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("connected") else {
        panic!("expected Connected");
    };
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_secs(5)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &Linger::SERVED,
        build_id,
    };
    let conn =
        Connection::spawn(PlayerId(1), stream, &terms, &deadlines, HELLO_DEADLINE).expect("spawn");
    let NetEvent::Msg(PlayerId(1), _) = rx.recv_timeout(HANG_GUARD).expect("hello") else {
        panic!("expected Hello");
    };
    conn.seat();
    conn.send(&ServerMsg::Welcome {
        player_id: PlayerId(1),
        slot: Some(SlotId::of::<0>()),
        tick_rate: 30,
        mode: TickMode::Realtime,
        rejoin: SeatKey([0x77; 32]),
    });
    let NetEvent::Msg(PlayerId(1), compress_msg) =
        rx.recv_timeout(HANG_GUARD).expect("compress request")
    else {
        panic!("expected Compress message");
    };
    assert_eq!(
        compress_msg.into_message(),
        ClientMsg::Compress(dotaoss_proto::Codec::Deflate)
    );
    conn.compress();
    conn.send(&ServerMsg::Ping);
    conn.send(&ServerMsg::Echo { id: 42 });
    conn.close_and_wait();
    client_task.join().expect("async client finished");
    drop(conn);
    drop(deadlines);
}

/// Runs on one thread, in time that moves on by itself when everything waits for it.
fn paused<T>(test: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .start_paused(true)
        .build()
        .expect("paused runtime")
        .block_on(test)
}

#[test]
fn async_tokio_client_greet_times_out_under_ping_only_server() {
    use tokio::io::AsyncWriteExt;

    const TIMEOUT: Duration = Duration::from_millis(120);
    let build_id = crate::test_config().build_id;
    let (greeted, waited) = paused(async {
        let (client, mut server) = tokio::io::duplex(4096);
        tokio::spawn(async move {
            server.write_all(&test_preamble()).await.expect("preamble");
            let ping = encode_frame_to_vec(&ServerMsg::Ping).expect("ping");
            // Often enough that no single read of the client runs into its timeout.
            while server.write_all(&ping).await.is_ok() {
                tokio::time::sleep(TIMEOUT / 12).await;
            }
        });
        let began = tokio::time::Instant::now();
        let mut link =
            crate::AsyncLink::from_stream(client, TIMEOUT, crate::ClientConfig { build_id })
                .await
                .expect("connect");
        let greeting = Greeting {
            role: Role::Bot,
            name: "ping-only".into(),
            key: None,
            agent: None,
        };
        (link.greet(greeting).await, began.elapsed())
    });
    assert!(
        matches!(greeted, Err(crate::HandshakeError::Io(ref err)) if err.kind() == std::io::ErrorKind::TimedOut),
        "greet must time out under a ping-only server, got {greeted:?}"
    );
    assert_eq!(waited, TIMEOUT);
}

#[test]
fn tcp_abort_sends_connection_reset_not_eof() {
    use std::io::{ErrorKind, Read, Write};
    use std::net::TcpStream;

    let build_id = crate::test_config().build_id;
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = tcp.local_addr().expect("addr");
    let (tx, rx) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let time = HeldTime::start().expect("runtime");
    let deadlines = time.deadlines();
    Listeners::from(tcp)
        .start_with_deadlines(&tx, deadlines.clone())
        .expect("listeners start");

    let mut client = TcpStream::connect(addr).expect("connect");
    client.set_nodelay(true).expect("nodelay");
    client.set_read_timeout(Some(HANG_GUARD)).expect("timeout");
    client
        .write_all(&dotaoss_proto::encode_preamble(
            dotaoss_proto::WIRE_PREAMBLE_MAGIC,
            build_id,
        ))
        .expect("preamble");
    client
        .write_all(
            &dotaoss_proto::encode_frame_to_vec(&ClientMsg::hello(Role::Bot, "rst-peer", None))
                .expect("hello"),
        )
        .expect("write hello");

    let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("connected") else {
        panic!("expected Connected");
    };
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_secs(5)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &Linger::SERVED,
        build_id,
    };
    let conn =
        Connection::spawn(PlayerId(1), stream, &terms, &deadlines, HELLO_DEADLINE).expect("spawn");
    let NetEvent::Msg(PlayerId(1), _) = rx.recv_timeout(HANG_GUARD).expect("hello") else {
        panic!("expected Hello");
    };
    conn.seat();

    // Drain the server preamble so the client is synchronized with the live connection.
    let mut preamble = [0u8; dotaoss_proto::PREAMBLE_LEN];
    client.read_exact(&mut preamble).expect("server preamble");

    // Abort must reset the socket (SO_LINGER=0 without a prior FIN), so reads fail with
    // ConnectionReset rather than returning clean EOF Ok(0).
    conn.abort();
    let mut buf = [0u8; 64];
    let err = loop {
        match client.read(&mut buf) {
            Ok(0) => panic!("TCP abort sent clean EOF (FIN) instead of RST"),
            Ok(_) => continue,
            Err(err) => break err,
        }
    };
    assert_eq!(
        err.kind(),
        ErrorKind::ConnectionReset,
        "expected ConnectionReset after abort, got {err:?}"
    );
    drop(conn);
    drop(deadlines);
}

#[test]
fn let_go_tcp_peer_flooding_empty_frames_is_cut_off_after_drain_cap() {
    use std::io::Write;
    use std::net::TcpStream;

    let build_id = crate::test_config().build_id;
    let tcp = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = tcp.local_addr().expect("addr");
    let (tx, rx) = mpsc::channel();
    let live = LiveConnections::default();
    let inbound = InboundBudget::default();
    let tick = Arc::new(AtomicU32::new(0));
    let switch = LingerSwitch::default();
    let linger = Linger::Held(switch.clone());
    let time = HeldTime::start().expect("runtime");
    let deadlines = time.deadlines();
    Listeners::from(tcp)
        .start_with_deadlines(&tx, deadlines.clone())
        .expect("listeners start");

    let mut client = TcpStream::connect(addr).expect("connect");
    client
        .set_write_timeout(Some(HANG_GUARD))
        .expect("write timeout");
    client
        .write_all(&dotaoss_proto::encode_preamble(
            dotaoss_proto::WIRE_PREAMBLE_MAGIC,
            build_id,
        ))
        .expect("preamble");
    client
        .write_all(
            &dotaoss_proto::encode_frame_to_vec(&ClientMsg::hello(Role::Bot, "flooder", None))
                .expect("hello"),
        )
        .expect("hello");

    let NetEvent::Connected(stream) = rx.recv_timeout(HANG_GUARD).expect("connected") else {
        panic!("expected Connected");
    };
    let terms = Terms {
        events: &tx,
        inbound: &inbound,
        idle_timeout: Some(Duration::from_secs(5)),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        world_tick: &tick,
        live: &live,
        linger: &linger,
        build_id,
    };
    let conn =
        Connection::spawn(PlayerId(1), stream, &terms, &deadlines, HELLO_DEADLINE).expect("spawn");
    let NetEvent::Msg(PlayerId(1), _) = rx.recv_timeout(HANG_GUARD).expect("hello") else {
        panic!("expected Hello");
    };
    // Refuse and let go while linger is held indefinitely — the reader must still cut off a
    // peer flooding 4-byte zero-length frames once the raw drain cap (64 KiB) is exceeded.
    conn.send(&ServerMsg::Refused {
        reason: dotaoss_proto::RejectReason::NotAdmitted,
    });
    conn.close();

    let flood = vec![0u8; 96 * 1024];
    drop(client.write_all(&flood));

    let event = rx
        .recv_timeout(HANG_GUARD)
        .expect("flooding let-go TCP peer must terminate instead of burning the I/O thread");
    assert!(
        matches!(event, NetEvent::Disconnected(PlayerId(1))),
        "expected Disconnected after exceeding drain cap"
    );
    switch.fire();
    drop(conn);
    drop(deadlines);
}

#[test]
fn slow_but_steady_tcp_reader_survives_write_longer_than_idle_timeout() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const IDLE: Duration = Duration::from_millis(200);
    // The peer takes 16 KiB every 8 ms, so the frame takes it almost four idle timeouts. It answers often enough
    // that only the writer could give up on it.
    const PACE: Duration = Duration::from_millis(8);
    let big_msg = ServerMsg::Compressed(vec![0x5Au8; 1536 * 1024]);
    let expected_frame = encode_frame_to_vec(&big_msg).expect("encode big");
    let hello = encode_frame_to_vec(&ClientMsg::hello(Role::Bot, "slow-peer", None)).unwrap();
    let pong = encode_frame_to_vec(&ClientMsg::Pong).expect("pong");

    let (received, took) = paused(async {
        let deadlines = AdmissionDeadlines::from_handle(tokio::runtime::Handle::current());
        let (mut client, server) = tokio::io::duplex(SEND_BUFFER_BYTES);
        let (read, write) = tokio::io::split(server);
        let stream = GenericTcpStream::new(read, write, SocketControl::new(None));
        let (tx, _rx) = mpsc::channel();
        let terms = Terms {
            events: &tx,
            inbound: &InboundBudget::default(),
            idle_timeout: Some(IDLE),
            messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
            world_tick: &Arc::default(),
            live: &LiveConnections::default(),
            linger: &Linger::SERVED,
            build_id: crate::test_config().build_id,
        };
        let conn = Connection::spawn(
            PlayerId(1),
            Box::new(stream),
            &terms,
            &deadlines,
            HELLO_DEADLINE,
        )
        .expect("spawn");
        client.write_all(&test_preamble()).await.expect("preamble");
        client.write_all(&hello).await.expect("hello");
        conn.seat();
        conn.send(&big_msg);
        conn.close();

        let mut preamble = [0u8; PREAMBLE_LEN];
        client
            .read_exact(&mut preamble)
            .await
            .expect("server preamble");
        let began = tokio::time::Instant::now();
        let mut received = Vec::with_capacity(expected_frame.len());
        let mut buf = [0u8; 16 * 1024];
        let mut steps = 0usize;
        loop {
            match client.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    received.extend_from_slice(&buf[..n]);
                    steps += 1;
                    if steps.is_multiple_of(4) {
                        drop(client.write_all(&pong).await);
                    }
                    tokio::time::sleep(PACE).await;
                }
                Err(err) => panic!(
                    "slow-but-steady reader aborted after {} / {} bytes: {err:?}",
                    received.len(),
                    expected_frame.len()
                ),
            }
        }
        (received, began.elapsed())
    });
    assert!(took > 3 * IDLE, "the peer read it all within {took:?}");
    assert!(
        received.starts_with(&expected_frame),
        "truncated frame: got {} bytes, expected at least {}",
        received.len(),
        expected_frame.len()
    );
}

#[test]
fn server_transport_has_zero_std_mutex_condvar_or_per_connection_threads() {
    fn collect_rs_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read src/server") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }

    /// Strips comments while preserving string/raw-string literals (so `"ws://..."` does not
    /// swallow subsequent code on the same line) and replaces string contents with empty quotes.
    fn strip_comments_and_strings(src: &str) -> String {
        let b = src.as_bytes();
        let mut out = String::with_capacity(src.len());
        let mut i = 0;
        while i < b.len() {
            // Line comment `// ...`
            if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            // Nested block comment `/* ... */`
            if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                let mut depth = 1usize;
                i += 2;
                while i + 1 < b.len() && depth > 0 {
                    if b[i] == b'/' && b[i + 1] == b'*' {
                        depth += 1;
                        i += 2;
                    } else if b[i] == b'*' && b[i + 1] == b'/' {
                        depth -= 1;
                        i += 2;
                    } else {
                        if b[i] == b'\n' {
                            out.push('\n');
                        }
                        i += 1;
                    }
                }
                continue;
            }
            // Raw string literal `r"..."`, `r#"..."#`, `br#"..."#`
            if (b[i] == b'r' || (b[i] == b'b' && b.get(i + 1) == Some(&b'r')))
                && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
            {
                let start = if b[i] == b'b' { i + 2 } else { i + 1 };
                let mut hashes = 0usize;
                while b.get(start + hashes) == Some(&b'#') {
                    hashes += 1;
                }
                if b.get(start + hashes) == Some(&b'"') {
                    out.push_str("\"\"");
                    i = start + hashes + 1;
                    while i < b.len() {
                        if b[i] == b'"'
                            && i + hashes < b.len()
                            && b[i + 1..=i + hashes].iter().all(|&c| c == b'#')
                        {
                            i += hashes + 1;
                            break;
                        }
                        if b[i] == b'\n' {
                            out.push('\n');
                        }
                        i += 1;
                    }
                    continue;
                }
            }
            // Normal string literal `"..."`
            if b[i] == b'"' {
                out.push_str("\"\"");
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i = (i + 2).min(b.len());
                    } else if b[i] == b'"' {
                        i += 1;
                        break;
                    } else {
                        if b[i] == b'\n' {
                            out.push('\n');
                        }
                        i += 1;
                    }
                }
                continue;
            }
            out.push(b[i] as char);
            i += 1;
        }
        out
    }

    /// Removes only test-only items (`#[cfg(test)]` and `#[cfg(any(test, feature = "test-support"))]`,
    /// brace-balanced or semicolon-terminated) without discarding production items that follow them.
    fn strip_cfg_test_items(code: &str) -> String {
        const TEST_CFGS: [&str; 2] = ["#[cfg(test)]", "#[cfg(any(test, feature = \"\"))]"];
        let mut out = String::with_capacity(code.len());
        let bytes = code.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if let Some(prefix) = TEST_CFGS.iter().find(|p| code[i..].starts_with(*p)) {
                i += prefix.len();
                // Skip any chained attributes like `#[test]`, `#[expect(...)]`, etc.
                loop {
                    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    if code[i..].starts_with("#[") {
                        let mut bracket = 0usize;
                        while i < bytes.len() {
                            if bytes[i] == b'[' {
                                bracket += 1;
                            } else if bytes[i] == b']' {
                                bracket -= 1;
                                if bracket == 0 {
                                    i += 1;
                                    break;
                                }
                            }
                            i += 1;
                        }
                    } else {
                        break;
                    }
                }
                // Skip the annotated item: either `{ ... }` block or `;`-terminated statement/field.
                let mut brace = 0usize;
                let mut saw_brace = false;
                while i < bytes.len() {
                    match bytes[i] {
                        b'{' => {
                            saw_brace = true;
                            brace += 1;
                        }
                        b'}' if saw_brace => {
                            brace -= 1;
                            if brace == 0 {
                                i += 1;
                                break;
                            }
                        }
                        b';' | b',' if !saw_brace => {
                            i += 1;
                            break;
                        }
                        _ => {}
                    }
                    i += 1;
                }
            } else {
                out.push(bytes[i] as char);
                i += 1;
            }
        }
        out
    }

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/server");
    let test_files = ["tests.rs", "inbound_tests.rs", "pending_tests.rs"];
    let mut files = Vec::new();
    collect_rs_files(&dir, &mut files);
    assert!(
        !files.is_empty(),
        "expected production files under src/server"
    );

    for path in files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if test_files.contains(&name) {
            continue;
        }
        let content = std::fs::read_to_string(&path).expect("read server source");
        let code = strip_cfg_test_items(&strip_comments_and_strings(&content));

        for forbidden in ["Mutex", "Condvar", "RwLock", "Barrier"] {
            assert!(
                !code.contains(forbidden),
                "{name} must not use `{forbidden}` in production server transport code"
            );
        }
        if name != "admission_deadlines.rs" {
            for forbidden in [
                "thread::spawn",
                "thread::Builder",
                "thread::scope",
                "spawn_blocking",
            ] {
                assert!(
                    !code.contains(forbidden),
                    "{name} must not spawn OS threads (`{forbidden}`) in production server transport code"
                );
            }
        }
        for forbidden in ["recv_timeout", "blocking_", "sync_channel"] {
            assert!(
                !code.contains(forbidden),
                "{name} must not use blocking call `{forbidden}` in production server transport code"
            );
        }
        // Any `.recv()` call in production server transport code must be async (`.recv().await`
        // or a `tokio::select!` arm followed by `=>` or `, if `); synchronous `.recv()` is banned.
        let mut rest = code.as_str();
        while let Some(at) = rest.find(".recv()") {
            let after = rest[at + ".recv()".len()..].trim_start();
            let is_async =
                after.starts_with(".await") || after.starts_with("=>") || after.starts_with(", if");
            assert!(
                is_async,
                "{name} must not use synchronous `.recv()` without `.await` in production server transport code"
            );
            rest = &rest[at + ".recv()".len()..];
        }
        if name != "outbox.rs" {
            assert!(
                !code.contains("std_mpsc::Receiver") && !code.contains("mpsc::Receiver"),
                "{name} must not hold a blocking std::sync::mpsc::Receiver in production server transport code"
            );
        }
    }
}
