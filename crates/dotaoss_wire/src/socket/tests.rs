use super::*;
use dotaoss_proto::{Role, encode_frame_to_vec};
use std::sync::mpsc;

const HANG_GUARD: Duration = dotaoss_dev_features::hang_guard();

struct TestBuild;
impl Build for TestBuild {
    fn config() -> ClientConfig {
        crate::test_config()
    }
}

fn hello() -> ClientMsg {
    ClientMsg::hello(Role::Bot, "net", None)
}

#[test]
fn message_weight_counts_decoded_heap_for_wire_compact_events() {
    use dotaoss_proto::{EventKind, FullRecord, ItemId, Tick, WorldView, payload_len};

    let per_batch = 4_096;
    let msg = ServerMsg::Spectate(Box::new(FullRecord {
        tick: Tick::new(1),
        view: WorldView {
            tick: Tick::new(1),
            ..Default::default()
        },
        events: vec![
            EventKind::ItemUsed {
                caster: None,
                item: ItemId::PHASE_BOOTS,
                at: None,
                target: None,
            };
            per_batch
        ],
    }));
    let wire = payload_len(&msg).expect("wire len");
    let decoded_min = per_batch * std::mem::size_of::<EventKind>();
    assert!(wire * 10 < decoded_min, "wire={wire} decoded={decoded_min}");
    let weight = super::message_weight(&msg);
    assert!(
        weight >= decoded_min,
        "weight {weight} must account for decoded heap {decoded_min}"
    );
    let max_batches = super::MAX_INBOX_BYTES / weight;
    assert!(
        max_batches * decoded_min <= super::MAX_INBOX_BYTES,
        "held decoded bytes stay within MAX_INBOX_BYTES"
    );
    assert!(
        max_batches < super::MAX_INBOX,
        "byte cap engages well before message count cap"
    );
}

#[test]
fn a_full_threaded_inbox_keeps_its_connection_past_the_idle_bound() {
    use std::sync::{Arc, Mutex};

    use super::{FrameSink, FrameSource, INBOX_RECHECK, MAX_INBOX_BYTES, Shared, UP};

    // Like the WebSocket carrier, writing through the sink only queues bytes. The
    // reader must flush them even though it stopped reading from the connection.
    #[derive(Clone, Default)]
    struct Wire(Arc<Mutex<Line>>);

    #[derive(Default)]
    struct Line {
        pongs_queued: usize,
        now: Duration,
        last_pong: Duration,
        pongs_delivered: usize,
    }

    impl FrameSink for Wire {
        fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()> {
            assert_eq!(frames, [encode_frame_to_vec(&ClientMsg::Pong).unwrap()]);
            self.0.lock().unwrap().pongs_queued += 1;
            Ok(())
        }

        fn abort(&mut self) {
            panic!("the connection stayed up");
        }
    }

    impl FrameSource for Wire {
        fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
            panic!("the reader is held by the caller's full inbox");
        }

        fn write_queued(&mut self) -> std::io::Result<()> {
            let mut line = self.0.lock().unwrap();
            assert_eq!(line.pongs_queued, 1);
            line.pongs_queued = 0;
            line.last_pong = line.now;
            line.pongs_delivered += 1;
            Ok(())
        }
    }

    let mut wire = Wire::default();
    let shared = Shared::new(
        Box::new(wire.clone()),
        Redial::DEFAULT,
        super::DEFAULT_IO_TIMEOUT,
        crate::test_config(),
    );
    let _caller = Arc::clone(&shared);
    let (tx, inbox) = mpsc::sync_channel(1);
    let before = ServerMsg::Echo { id: 1 };
    let after = ServerMsg::Echo { id: 2 };
    tx.send((Ok(before.clone()), MAX_INBOX_BYTES)).unwrap();
    *shared.held.lock().unwrap() = MAX_INBOX_BYTES;
    let now = Instant::now();
    let line = Arc::clone(&wire.0);
    let hold = Duration::from_secs(5);
    let idle = Duration::from_secs(2);
    assert!(shared.hand_over_with(
        &tx,
        &mut wire,
        after.clone(),
        || now + line.lock().unwrap().now,
        |held| {
            drop(held);
            let mut line = line.lock().unwrap();
            line.now += INBOX_RECHECK;
            assert!(
                line.now - line.last_pong < idle,
                "the server would release its seat"
            );
            if line.now >= hold {
                let (queued, bytes) = inbox.recv().unwrap();
                assert_eq!(queued.unwrap(), before);
                shared.release(bytes);
            }
        }
    ));
    assert_eq!(inbox.try_recv().unwrap().0.unwrap(), after);
    assert_eq!(shared.state.load(std::sync::atomic::Ordering::Acquire), UP);
    assert_eq!(line.lock().unwrap().pongs_delivered, 10);
}

#[test]
fn a_threaded_clients_ping_and_order_latency_track_the_lines_round_trip() {
    use super::{FrameSink, Shared};
    use dotaoss_proto::{LEN_PREFIX, Order, decode_payload};

    struct Sink(mpsc::Sender<ClientMsg>);

    impl FrameSink for Sink {
        fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()> {
            for frame in frames {
                self.0
                    .send(decode_payload(&frame[LEN_PREFIX..]).unwrap())
                    .unwrap();
            }
            Ok(())
        }

        fn abort(&mut self) {
            panic!("the test transport did not fail");
        }
    }

    for delay_ms in [25, 35] {
        let one_way = Duration::from_millis(delay_ms);
        let (send, wire) = mpsc::channel();
        let shared = Shared::new(
            Box::new(Sink(send)),
            Redial::OFF,
            super::DEFAULT_IO_TIMEOUT,
            crate::test_config(),
        );
        let (_sender, inbox) = mpsc::sync_channel(1);
        let mut net = Net::<TestBuild> {
            build: std::marker::PhantomData,
            shared,
            inbox,
            failure: None,
        };
        let receipt_tick = dotaoss_proto::Tick::new(2);
        for seq in 1..=4 {
            let sent = Duration::from_secs(u64::from(seq));
            *net.shared.test_elapsed.lock().unwrap() = Some(sent);
            assert!(net.poll().is_empty());
            let ClientMsg::Probe { id } = wire.try_recv().unwrap() else {
                panic!("the client sent a probe");
            };
            net.send(&ClientMsg::Order {
                seq,
                unit: None,
                order: Order::Move {
                    target: dotaoss_proto::NavTarget::None,
                },
                seen: Some(dotaoss_proto::Tick::new(1)),
                queue: dotaoss_proto::QueueMode::Now,
                layout: None,
            })
            .unwrap();
            assert!(
                matches!(wire.try_recv().unwrap(), ClientMsg::Order { seq: actual, .. } if actual == seq)
            );
            assert_eq!(net.pending_orders(), 1);
            // Both replies take one trip each way, with the match held at tick 1.
            *net.shared.test_elapsed.lock().unwrap() = Some(sent + one_way * 2);
            net.shared
                .controls()
                .on_message(sent + one_way * 2, &ServerMsg::Echo { id });
            net.shared.controls().on_message(
                sent + one_way * 2,
                &ServerMsg::OrderReceived {
                    seq,
                    tick: receipt_tick,
                    at_us: 0,
                },
            );
            assert_eq!(net.pending_orders(), 0);
        }
        assert_eq!(net.ping(), Some(one_way * 2));
        assert_eq!(net.order_latency(), Some(one_way * 2));
        assert_eq!(net.last_receipt().unwrap().tick, receipt_tick);
    }
}

#[test]
fn broken_sink_queues_reconnect_orders_instead_of_writing_to_dead_channel() {
    use super::{FrameSink, REDIALING, Shared};
    use dotaoss_proto::{LEN_PREFIX, decode_payload};

    struct LiveChannelSink(mpsc::Sender<ClientMsg>);

    impl FrameSink for LiveChannelSink {
        fn send_frames(&mut self, frames: &[Vec<u8>]) -> std::io::Result<()> {
            for frame in frames {
                self.0
                    .send(decode_payload(&frame[LEN_PREFIX..]).expect("client msg"))
                    .expect("channel still open");
            }
            Ok(())
        }

        fn abort(&mut self) {}
    }

    let (dead_tx, dead_rx) = mpsc::channel();
    let shared = Shared::new(
        Box::new(LiveChannelSink(dead_tx)),
        Redial::DEFAULT,
        super::DEFAULT_IO_TIMEOUT,
        crate::test_config(),
    );
    shared.lock().send(&hello()).expect("send hello");
    assert!(matches!(dead_rx.try_recv(), Ok(ClientMsg::Hello { .. })));

    // Simulate a reader-detected break while the old channel sink would still accept writes.
    shared.lock().break_off();
    shared
        .state
        .store(REDIALING, std::sync::atomic::Ordering::Release);

    let queued_order = ClientMsg::SeatOrder {
        seq: 77,
        order: dotaoss_proto::SeatOrder::Glyph,
        seen: Some(dotaoss_proto::Tick::new(3)),
    };
    shared
        .lock()
        .send(&queued_order)
        .expect("order during redial queues without error");
    assert!(
        dead_rx.try_recv().is_err(),
        "order sent while broken/REDIALING must not be written into the dead sink channel"
    );

    // Adopting a fresh connection must replay Hello followed by the queued order.
    let (fresh_tx, fresh_rx) = mpsc::channel();
    let mut fresh = LiveChannelSink(fresh_tx);
    fresh
        .send_frames(&shared.lock().rejoin.greeting().unwrap())
        .expect("greet fresh stream");
    let greeted: Vec<ClientMsg> = fresh_rx.try_iter().collect();
    assert_eq!(greeted.len(), 2);
    assert!(matches!(greeted[0], ClientMsg::Hello { .. }));
    assert_eq!(greeted[1], queued_order);
}

fn closed_loopback_endpoint() -> Endpoint {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind ephemeral loopback");
    let addr = listener.local_addr().expect("local addr");
    drop(listener);
    Endpoint::parse(&addr.to_string()).expect("endpoint")
}

struct ScriptedStream {
    inbound: VecDeque<std::io::Result<Option<ServerMsg>>>,
    send_error: ErrorKind,
}

impl FrameSource for ScriptedStream {
    fn read_message(&mut self) -> std::io::Result<Option<ServerMsg>> {
        self.inbound.pop_front().unwrap_or(Ok(None))
    }
}

impl FrameSink for ScriptedStream {
    fn send_frames(&mut self, _: &[Vec<u8>]) -> std::io::Result<()> {
        Err(std::io::Error::new(self.send_error, "peer closed"))
    }

    fn abort(&mut self) {}
}

impl FrameStream for ScriptedStream {
    fn split(self: Box<Self>) -> std::io::Result<(Box<dyn FrameSource>, Box<dyn FrameSink>)> {
        Err(std::io::Error::other("Link does not split its FrameStream"))
    }
}

#[derive(Clone)]
struct CountingSink {
    error: ErrorKind,
    aborted: Arc<std::sync::atomic::AtomicBool>,
}

impl FrameSink for CountingSink {
    fn send_frames(&mut self, _: &[Vec<u8>]) -> std::io::Result<()> {
        Err(std::io::Error::new(self.error, "send failed"))
    }

    fn abort(&mut self) {
        self.aborted
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

#[test]
fn link_recv_drains_buffered_messages_after_peer_closed_send_before_redial() {
    use dotaoss_proto::{AbortReason, MatchStats, SideRecord, Team, Tick, Ticks};

    let closed = closed_loopback_endpoint();
    let make_link = |inbound: Vec<std::io::Result<Option<ServerMsg>>>, send_error: ErrorKind| {
        let mut rejoin = Rejoin::new();
        let _ = rejoin.outgoing(&hello());
        Link {
            endpoint: closed.clone(),
            build_id: crate::test_config().build_id,
            timeout: HANG_GUARD,
            redial: Redial {
                attempts: 1,
                first_wait: Duration::ZERO,
                longest_wait: Duration::ZERO,
            },
            rejoin,
            stream: Box::new(ScriptedStream {
                inbound: inbound.into(),
                send_error,
            }),
            receive_wait: Duration::ZERO,
            broken: None,
            frame: Vec::new(),
        }
    };

    // Case 1: [Tick, MatchOver] buffered after BrokenPipe -> delivers both without redialing.
    let mut tick_rec = SideRecord::empty(Team::Radiant);
    tick_rec.view.tick = Tick::new(10);
    let tick_msg = ServerMsg::Tick(Box::new(tick_rec));
    let over_msg = ServerMsg::MatchOver {
        winner: Team::Radiant,
        stats: MatchStats {
            duration: Ticks::new(10),
            leaves: Vec::new(),
            slots: Vec::new(),
        },
    };
    let mut link = make_link(
        vec![Ok(Some(tick_msg)), Ok(Some(over_msg))],
        ErrorKind::BrokenPipe,
    );
    link.send(&ClientMsg::Ack { tick: Tick::new(9) })
        .expect("redial-capable send defers BrokenPipe");
    assert!(matches!(link.recv().unwrap(), Some(ServerMsg::Tick(_))));
    assert!(matches!(
        link.recv().unwrap(),
        Some(ServerMsg::MatchOver {
            winner: Team::Radiant,
            ..
        })
    ));
    assert!(link.broken.is_none());

    // Case 2: MatchAborted buffered after ConnectionReset -> delivers MatchAborted without redialing.
    let mut aborted_link = make_link(
        vec![Ok(Some(ServerMsg::MatchAborted {
            reason: AbortReason::TimeLimit,
            stats: None,
        }))],
        ErrorKind::ConnectionReset,
    );
    aborted_link
        .send(&ClientMsg::Ack { tick: Tick::new(9) })
        .expect("send defers ConnectionReset");
    assert!(matches!(
        aborted_link.recv().unwrap(),
        Some(ServerMsg::MatchAborted {
            reason: AbortReason::TimeLimit,
            ..
        })
    ));

    // Case 3: EOF with no MatchOver after BrokenPipe -> still attempts reconnect and fails cleanly.
    let mut dropped_link = make_link(vec![Ok(None)], ErrorKind::BrokenPipe);
    dropped_link
        .send(&ClientMsg::Ack { tick: Tick::new(9) })
        .expect("send defers BrokenPipe");
    let err = dropped_link
        .recv()
        .expect_err("mid-match peer drop must attempt reconnect");
    assert_eq!(err.kind(), ErrorKind::BrokenPipe);
    assert!(
        err.to_string().contains("gave up after 1 attempts"),
        "expected redial failure, got: {err}"
    );
}

#[test]
fn link_reconnect_clears_stale_broken_after_seat_held_drain() {
    use dotaoss_proto::{
        PREAMBLE_LEN, PlayerId, RejectReason, SeatKey, SlotId, Tick, TickMode, WIRE_PREAMBLE_MAGIC,
        encode_preamble,
    };
    use std::io::{Read, Write};

    let build_id = crate::test_config().build_id;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let addr = listener.local_addr().expect("addr");
    let peer = thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept redial");
        stream
            .set_read_timeout(Some(HANG_GUARD))
            .expect("read timeout");
        let mut preamble = [0u8; PREAMBLE_LEN];
        stream.read_exact(&mut preamble).expect("client preamble");
        assert_eq!(preamble, encode_preamble(WIRE_PREAMBLE_MAGIC, build_id));
        let mut reader = dotaoss_proto::FrameReader::new();
        let mut buf = [0u8; 256];
        let mut read_client = |stream: &mut std::net::TcpStream| -> ClientMsg {
            loop {
                if let Some(msg) = reader.next_message::<ClientMsg>().expect("valid frame") {
                    return msg;
                }
                let n = stream.read(&mut buf).expect("read client frame");
                assert!(n > 0, "unexpected client EOF");
                reader.push(&buf[..n]).expect("push frame");
            }
        };
        // Drain the replayed Hello frame so closing sends a clean FIN rather than TCP RST.
        assert!(matches!(read_client(&mut stream), ClientMsg::Hello { .. }));

        stream.write_all(&preamble).expect("server preamble");
        // Send Ping first: if stale `broken` remained set, Link would skip Pong and hang here.
        let ping = encode_frame_to_vec(&ServerMsg::Ping).expect("encode ping");
        let welcome = encode_frame_to_vec(&ServerMsg::Welcome {
            player_id: PlayerId(1),
            slot: Some(SlotId::of::<0>()),
            tick_rate: 30,
            mode: TickMode::Lockstep,
            rejoin: SeatKey([7; 32]),
        })
        .expect("encode welcome");
        stream.write_all(&ping).expect("send ping");
        stream.write_all(&welcome).expect("send welcome");
        stream.flush().expect("flush");

        // Verify the fresh connection actively answered Ping with Pong.
        assert_eq!(read_client(&mut stream), ClientMsg::Pong);
    });

    let mut rejoin = Rejoin::new();
    let _ = rejoin.outgoing(&hello());
    let mut link = Link {
        endpoint: Endpoint::parse(&addr.to_string()).expect("endpoint"),
        build_id,
        timeout: HANG_GUARD,
        redial: Redial {
            attempts: 2,
            first_wait: Duration::ZERO,
            longest_wait: Duration::ZERO,
        },
        rejoin,
        stream: Box::new(ScriptedStream {
            inbound: vec![Ok(Some(ServerMsg::Refused {
                reason: RejectReason::SeatHeld,
            }))]
            .into(),
            send_error: ErrorKind::BrokenPipe,
        }),
        receive_wait: Duration::ZERO,
        broken: None,
        frame: Vec::new(),
    };

    // Defer a peer-closed send error, then drain Refused{SeatHeld} so reconnect dials the peer.
    link.send(&ClientMsg::Ack { tick: Tick::new(1) })
        .expect("redial-capable send defers BrokenPipe");
    assert!(link.broken.is_some());
    assert!(matches!(
        link.recv().expect("redial succeeds"),
        Some(ServerMsg::Welcome { .. })
    ));
    assert!(
        link.broken.is_none(),
        "successful reconnect must clear stale broken error"
    );
    // Clean EOF on the fresh connection must return Ok(None), not re-enter redial with stale error.
    assert!(link.recv().expect("clean EOF").is_none());
    peer.join().expect("peer thread");
}

#[test]
fn link_redial_off_preserves_failed_pong_until_eof_and_clears_on_match_over() {
    use dotaoss_proto::{MatchStats, SideRecord, Team, Tick, Ticks};

    let closed = closed_loopback_endpoint();
    let make_off_link = |inbound: Vec<std::io::Result<Option<ServerMsg>>>| Link {
        endpoint: closed.clone(),
        build_id: crate::test_config().build_id,
        timeout: HANG_GUARD,
        redial: Redial::OFF,
        rejoin: Rejoin::new(),
        stream: Box::new(ScriptedStream {
            inbound: inbound.into(),
            send_error: ErrorKind::BrokenPipe,
        }),
        receive_wait: Duration::ZERO,
        broken: None,
        frame: Vec::new(),
    };

    // (a) Redial::OFF + failed Pong + buffered Tick + EOF must still return Err(BrokenPipe).
    let mut tick_rec = SideRecord::empty(Team::Radiant);
    tick_rec.view.tick = Tick::new(4);
    let mut link = make_off_link(vec![
        Ok(Some(ServerMsg::Ping)),
        Ok(Some(ServerMsg::Tick(Box::new(tick_rec)))),
        Ok(None),
    ]);
    assert!(matches!(link.recv().unwrap(), Some(ServerMsg::Tick(_))));
    assert!(link.broken.is_some());
    let err = link
        .recv()
        .expect_err("Redial::OFF failed Pong followed by EOF must return Err");
    assert_eq!(err.kind(), ErrorKind::BrokenPipe);

    // (b) Redial::OFF + failed Pong + MatchOver + EOF clears broken and returns Ok(None).
    let over = ServerMsg::MatchOver {
        winner: Team::Radiant,
        stats: MatchStats {
            duration: Ticks::new(4),
            leaves: Vec::new(),
            slots: Vec::new(),
        },
    };
    let mut finished_link =
        make_off_link(vec![Ok(Some(ServerMsg::Ping)), Ok(Some(over)), Ok(None)]);
    assert!(matches!(
        finished_link.recv().unwrap(),
        Some(ServerMsg::MatchOver { .. })
    ));
    assert!(finished_link.broken.is_none());
    assert!(finished_link.recv().unwrap().is_none());
}

#[test]
fn net_outgoing_peer_closed_send_preserves_reader_without_abort() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let aborted_closed = Arc::new(AtomicBool::new(false));
    let shared_closed = Shared::new(
        Box::new(CountingSink {
            error: ErrorKind::BrokenPipe,
            aborted: Arc::clone(&aborted_closed),
        }),
        Redial::DEFAULT,
        super::DEFAULT_IO_TIMEOUT,
        crate::test_config(),
    );
    let _ = shared_closed.lock().rejoin.outgoing(&hello());
    shared_closed
        .lock()
        .send(&ClientMsg::Ack {
            tick: dotaoss_proto::Tick::new(1),
        })
        .expect("peer-closed send defers");
    assert!(shared_closed.lock().broken);
    assert!(
        !aborted_closed.load(Ordering::Relaxed),
        "BrokenPipe must not call shutdown(Both) and wipe buffered MatchOver"
    );

    let aborted_timeout = Arc::new(AtomicBool::new(false));
    let shared_timeout = Shared::new(
        Box::new(CountingSink {
            error: ErrorKind::TimedOut,
            aborted: Arc::clone(&aborted_timeout),
        }),
        Redial::DEFAULT,
        super::DEFAULT_IO_TIMEOUT,
        crate::test_config(),
    );
    let _ = shared_timeout.lock().rejoin.outgoing(&hello());
    shared_timeout
        .lock()
        .send(&ClientMsg::Ack {
            tick: dotaoss_proto::Tick::new(1),
        })
        .expect("timed-out send defers");
    assert!(shared_timeout.lock().broken);
    assert!(
        aborted_timeout.load(Ordering::Relaxed),
        "TimedOut must still abort the sink to wake a blocked reader"
    );
}

#[test]
fn net_read_on_handles_redial_off_break_finished_eof_and_broken_keep_alive() {
    use dotaoss_proto::{MatchStats, Team, Tick, Ticks};
    use std::sync::atomic::{AtomicBool, Ordering};

    let closed = closed_loopback_endpoint();

    // (a) Redial::OFF, failed Pong, then EOF -> reader reports Err(BrokenPipe) to caller.
    let aborted_a = Arc::new(AtomicBool::new(false));
    let shared_a = Shared::new(
        Box::new(CountingSink {
            error: ErrorKind::BrokenPipe,
            aborted: Arc::clone(&aborted_a),
        }),
        Redial::OFF,
        super::DEFAULT_IO_TIMEOUT,
        crate::test_config(),
    );
    let _caller_a = Arc::clone(&shared_a);
    let (tx_a, rx_a) = mpsc::sync_channel(4);
    let source_a = Box::new(ScriptedStream {
        inbound: vec![Ok(Some(ServerMsg::Ping)), Ok(None)].into(),
        send_error: ErrorKind::BrokenPipe,
    });
    read_on(Arc::clone(&shared_a), &closed, source_a, &tx_a);
    drop(tx_a);
    let (result_a, _) = rx_a
        .try_recv()
        .expect("Redial::OFF failed Pong + EOF must report Err, not clean close");
    let err_a = result_a.expect_err("expected Err(BrokenPipe)");
    assert_eq!(err_a.kind(), ErrorKind::BrokenPipe);

    // (b) Peer-closed send sets broken=true, buffered Ping skips break_off/abort, MatchOver sets
    // finished=true, and subsequent EOF closes cleanly (Ok(None), no error queued).
    let aborted_b = Arc::new(AtomicBool::new(false));
    let shared_b = Shared::new(
        Box::new(CountingSink {
            error: ErrorKind::BrokenPipe,
            aborted: Arc::clone(&aborted_b),
        }),
        Redial::DEFAULT,
        super::DEFAULT_IO_TIMEOUT,
        crate::test_config(),
    );
    let _ = shared_b.lock().rejoin.outgoing(&hello());
    shared_b
        .lock()
        .send(&ClientMsg::Ack { tick: Tick::new(1) })
        .expect("peer-closed send defers");
    let _caller_b = Arc::clone(&shared_b);
    let (tx_b, rx_b) = mpsc::sync_channel(4);
    let over = ServerMsg::MatchOver {
        winner: Team::Radiant,
        stats: MatchStats {
            duration: Ticks::new(5),
            leaves: Vec::new(),
            slots: Vec::new(),
        },
    };
    let source_b = Box::new(ScriptedStream {
        inbound: vec![Ok(Some(ServerMsg::Ping)), Ok(Some(over.clone())), Ok(None)].into(),
        send_error: ErrorKind::BrokenPipe,
    });
    read_on(Arc::clone(&shared_b), &closed, source_b, &tx_b);
    drop(tx_b);
    assert!(
        !aborted_b.load(Ordering::Relaxed),
        "buffered Ping while out.broken must not call break_off()/abort()"
    );
    let (first_b, _) = rx_b.try_recv().expect("MatchOver delivered");
    assert_eq!(first_b.expect("MatchOver Ok"), over);
    assert!(
        rx_b.try_recv().is_err(),
        "EOF after MatchOver with broken=true must close cleanly without queuing an error"
    );

    // (c) hand_over_with past KEEP_ALIVE while out.broken is set must neither abort nor drop msg.
    let aborted_c = Arc::new(AtomicBool::new(false));
    let shared_c = Shared::new(
        Box::new(CountingSink {
            error: ErrorKind::BrokenPipe,
            aborted: Arc::clone(&aborted_c),
        }),
        Redial::DEFAULT,
        super::DEFAULT_IO_TIMEOUT,
        crate::test_config(),
    );
    shared_c.lock().broken = true;
    let _caller_c = Arc::clone(&shared_c);
    let (tx_c, rx_c) = mpsc::sync_channel(1);
    let held_msg = ServerMsg::Echo { id: 1 };
    tx_c.send((Ok(held_msg.clone()), MAX_INBOX_BYTES)).unwrap();
    *shared_c.held.lock().unwrap() = MAX_INBOX_BYTES;
    let mut source_c = ScriptedStream {
        inbound: VecDeque::new(),
        send_error: ErrorKind::BrokenPipe,
    };
    let start = Instant::now();
    let elapsed = std::cell::Cell::new(Duration::ZERO);
    assert!(shared_c.hand_over_with(
        &tx_c,
        &mut source_c,
        over.clone(),
        || start + elapsed.get(),
        |held| {
            drop(held);
            let next = elapsed.get() + KEEP_ALIVE;
            elapsed.set(next);
            if next >= KEEP_ALIVE * 2 {
                let (first, bytes) = rx_c.recv().expect("held msg");
                assert_eq!(first.unwrap(), held_msg);
                shared_c.release(bytes);
            }
        }
    ));
    assert!(
        !aborted_c.load(Ordering::Relaxed),
        "hand_over keep-alive while broken must not call break_off()/abort()"
    );
    assert_eq!(rx_c.try_recv().expect("MatchOver kept").0.unwrap(), over);
}
