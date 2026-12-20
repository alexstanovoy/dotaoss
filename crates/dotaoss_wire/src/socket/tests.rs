use super::*;
use dotaoss_proto::{Role, encode_frame_to_vec};
use std::sync::mpsc;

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
    use dotaoss_proto::{LEN_PREFIX, Order, Target, decode_payload};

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
                    target: Target::None,
                },
                seen: Some(dotaoss_proto::Tick::new(1)),
                queue: false,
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
    use dotaoss_proto::{LEN_PREFIX, Order, decode_payload};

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

    let queued_order = ClientMsg::Order {
        seq: 77,
        unit: None,
        order: Order::Glyph,
        seen: Some(dotaoss_proto::Tick::new(3)),
        queue: false,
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
