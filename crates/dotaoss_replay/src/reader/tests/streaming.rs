use std::io::{self, Cursor, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_proto::{
    EntityId, EventKind, FullRecord, MAX_PAYLOAD_LEN, ReplayRecord, ServerMsg, SlotId, Tick, Ticks,
    WorldView,
};

use super::fixtures::{CountedRead, counted, frames, header, message, snapshot, wire};
use crate::reader::{
    MAX_BYTES_PER_POLL, MAX_READS_PER_POLL, MAX_RECORDS_PER_POLL, REPLAY_BUFFER_CAPACITY,
    ReplayPlayer,
};

#[test]
fn first_snapshot_is_available_without_reading_the_replay_tail() {
    let prefix = wire(&[snapshot(0)]);
    let bytes = Arc::new(AtomicUsize::new(0));
    let reader = CountedRead {
        limit: prefix.len(),
        source: Cursor::new(prefix),
        bytes: bytes.clone(),
        calls: Arc::new(AtomicUsize::new(0)),
        fragment: usize::MAX,
    };

    let mut player = ReplayPlayer::from_reader(reader);
    assert_eq!(
        bytes.load(Ordering::Relaxed),
        0,
        "construction does not read the file"
    );
    let messages = player.read_messages_through(0);

    assert_eq!(messages.len(), 1);
    assert!(matches!(&messages[0], ServerMsg::Spectate(rec) if rec.tick == Tick::ZERO));
    assert_eq!(bytes.load(Ordering::Relaxed), wire(&[snapshot(0)]).len());
}

#[test]
fn fragmented_io_preserves_every_message_for_each_fragment_size() {
    let records: Vec<_> = (0..20).map(snapshot).collect();
    for fragment in 1..=32 {
        let (reader, _, _) = counted(wire(&records), fragment);
        let mut player = ReplayPlayer::from_reader(reader);
        let mut received = Vec::new();
        for _ in 0..100 {
            received.extend(player.read_messages_through(20));
            if player.finished() {
                break;
            }
        }
        assert!(player.finished(), "fragment {fragment}");
        assert!(player.error().is_none());
        assert_eq!(
            received,
            records.iter().cloned().map(message).collect::<Vec<_>>()
        );
    }
}

/// A replay as a server writes it, one Zstandard stream, plays exactly as
/// its frames do, read in any fragments, chat lines among them.
#[test]
fn a_packed_replay_plays_as_its_frames_do() {
    use dotaoss_proto::{Audience, Body, Heard, Line, Speaker};
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};
    let mut records: Vec<_> = (0..20).map(snapshot).collect();
    records.insert(
        3,
        ReplayRecord::Heard(Heard {
            tick: Some(Tick::new(2)),
            from: Speaker::Seat(SlotId::of::<1>()),
            line: Line {
                to: Audience::Team,
                body: Body::Text("мид 下路 한국어".to_string()),
            },
        }),
    );
    let packed = [
        header(),
        compress_to_vec(&frames(&records)[..], CompressionLevel::Fastest),
    ]
    .concat();
    for fragment in [1, 7, 4096] {
        let (reader, _, _) = counted(packed.clone(), fragment);
        let mut player = ReplayPlayer::from_reader(reader);
        let mut received = Vec::new();
        for _ in 0..200 {
            received.extend(player.read_messages_through(20));
            if player.finished() {
                break;
            }
        }
        assert!(player.error().is_none(), "{:?}", player.error());
        assert!(player.finished(), "fragment {fragment}");
        assert_eq!(
            received,
            records.iter().cloned().map(message).collect::<Vec<_>>()
        );
    }
}

#[test]
fn packed_playback_bounds_physical_reads_through_the_trailer() {
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    let records: Vec<_> = (0..200).map(snapshot).collect();
    let stream = [
        header(),
        compress_to_vec(&frames(&records)[..], CompressionLevel::Fastest),
    ]
    .concat();
    assert!(stream.len() > MAX_READS_PER_POLL);
    let payload_len = 3 * MAX_READS_PER_POLL;
    let mut packed = stream;
    packed.extend(0x184D_2A50u32.to_le_bytes());
    packed.extend((payload_len as u32).to_le_bytes());
    packed.resize(packed.len() + payload_len, 7);
    let length = packed.len();
    let (reader, bytes, calls) = counted(packed, 1);
    let mut player = ReplayPlayer::from_reader(reader);
    let mut received = Vec::new();
    for _ in 0..length {
        let before = calls.load(Ordering::Relaxed);
        received.extend(player.read_messages_through(200));
        assert!(calls.load(Ordering::Relaxed) - before <= MAX_READS_PER_POLL);
        assert!(player.error().is_none(), "{:?}", player.error());
        if player.finished() {
            break;
        }
    }
    assert!(player.finished());
    assert_eq!(bytes.load(Ordering::Relaxed), length);
    assert!(
        calls.load(Ordering::Relaxed) > length,
        "physical EOF was read"
    );
    assert_eq!(
        received,
        records.into_iter().map(message).collect::<Vec<_>>()
    );
}

/// A replay of `remaining` bytes: this build's header, then one frame over
/// and over.
struct RepeatedRead {
    head: Cursor<Vec<u8>>,
    frame: Vec<u8>,
    remaining: u64,
    position: usize,
    bytes: Arc<AtomicUsize>,
}

impl RepeatedRead {
    fn new(frame: Vec<u8>, remaining: u64, bytes: Arc<AtomicUsize>) -> RepeatedRead {
        RepeatedRead {
            head: Cursor::new(header()),
            frame,
            remaining,
            position: 0,
            bytes,
        }
    }
}

impl Read for RepeatedRead {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        let length = target.len().min(self.remaining as usize);
        let from_head = self.head.read(&mut target[..length])?;
        for byte in &mut target[from_head..length] {
            *byte = self.frame[self.position];
            self.position = (self.position + 1) % self.frame.len();
        }
        self.remaining -= length as u64;
        self.bytes.fetch_add(length, Ordering::Relaxed);
        Ok(length)
    }
}

#[test]
fn virtual_gigabyte_replays_have_constant_startup_and_per_poll_cost() {
    let frame = frames(&[snapshot(0)]);
    let head = header().len() as u64;
    for length in [1024 * 1024, 1024 * 1024 * 1024] {
        let bytes = Arc::new(AtomicUsize::new(0));
        let reader = RepeatedRead::new(frame.clone(), length, bytes.clone());
        let mut player = ReplayPlayer::from_reader(reader);
        assert_eq!(bytes.load(Ordering::Relaxed), 0);
        let first = player.read_messages_through(0);
        assert!(!first.is_empty());
        assert!(first.len() <= MAX_RECORDS_PER_POLL);
        assert!(player.bytes_read() <= head + MAX_BYTES_PER_POLL as u64);
        assert!(bytes.load(Ordering::Relaxed) <= MAX_BYTES_PER_POLL + REPLAY_BUFFER_CAPACITY);
        let mut received = first.len();
        for _ in 0..20 {
            let before = player.bytes_read();
            let batch = player.read_messages_through(0);
            assert!(!batch.is_empty());
            assert!(batch.len() <= MAX_RECORDS_PER_POLL);
            received += batch.len();
            assert!(player.bytes_read() - before <= MAX_BYTES_PER_POLL as u64);
            assert_eq!(
                (player.bytes_read() - head) / frame.len() as u64,
                received as u64
            );
            assert!(!player.finished());
            assert!(player.error().is_none());
        }
    }
}

fn maximum_payload_record() -> ReplayRecord {
    // Pad a valid ServerMsg::Spectate batch up to exact MAX_PAYLOAD_LEN bytes using legal events
    // (9 bytes per event keeps the count well under MAX_EVENTS_PER_BATCH).
    let small = EventKind::LevelUp {
        unit: EntityId::new(0x0020_0000, 0x0000_4000),
        level: 2,
    };
    let make = |events: Vec<EventKind>| {
        ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::ZERO,
            view: WorldView::default(),
            events,
        })))
    };
    let one_len = frames(&[make(vec![small.clone()])]).len() - frames(&[make(Vec::new())]).len();
    let count = (MAX_PAYLOAD_LEN - 128) / one_len;
    let mut events = vec![small.clone(); count];
    loop {
        let len = frames(&[make(events.clone())]).len() - 4;
        if len + one_len <= MAX_PAYLOAD_LEN {
            events.push(small.clone());
        } else {
            let rem = MAX_PAYLOAD_LEN - len;
            let varint_of_len = |bytes: usize| -> u32 {
                match bytes {
                    1 => 0,
                    2 => 1 << 7,
                    3 => 1 << 14,
                    4 => 1 << 21,
                    _ => 1 << 28,
                }
            };
            if rem >= 4 {
                events.push(EventKind::LevelUp {
                    unit: EntityId::new(varint_of_len(rem - 3), 0),
                    level: 2,
                });
            } else if rem > 0 {
                let extra_idx = usize::from(rem >= 3);
                let extra_gen = rem - extra_idx;
                if let Some(EventKind::LevelUp { unit, .. }) = events.last_mut() {
                    *unit =
                        EntityId::new(varint_of_len(4 + extra_idx), varint_of_len(3 + extra_gen));
                }
            }
            break;
        }
    }
    let record = make(events);
    assert_eq!(
        frames(std::slice::from_ref(&record)).len(),
        MAX_PAYLOAD_LEN + 4
    );
    record
}

#[test]
fn maximum_payload_spans_polls_without_exceeding_byte_or_read_budgets() {
    let record = maximum_payload_record();
    let (reader, bytes, calls) = counted(wire(&[record.clone(), snapshot(0)]), usize::MAX);
    let mut player = ReplayPlayer::from_reader(reader);
    let mut received = Vec::new();
    for _ in 0..32 {
        let before = (
            player.bytes_read(),
            bytes.load(Ordering::Relaxed),
            calls.load(Ordering::Relaxed),
        );
        received.extend(player.read_messages_through(0));
        assert!(player.bytes_read() - before.0 <= MAX_BYTES_PER_POLL as u64);
        assert!(
            bytes.load(Ordering::Relaxed) - before.1 <= MAX_BYTES_PER_POLL + REPLAY_BUFFER_CAPACITY
        );
        assert!(calls.load(Ordering::Relaxed) - before.2 <= MAX_READS_PER_POLL);
        assert!(player.error().is_none());
        if received.len() == 2 {
            break;
        }
    }
    assert_eq!(received, vec![message(record), message(snapshot(0))]);
    assert_eq!(player.status(), crate::reader::ReplayStatus::Finished);
}

#[test]
fn read_call_budget_yields_with_a_partial_payload_and_preserves_tick_gating() {
    let mut record = snapshot(0);
    let ReplayRecord::Msg(ServerMsg::Spectate(rec)) = &mut record else {
        panic!("expected spectate record");
    };
    rec.view.felled_trees = vec![1; MAX_READS_PER_POLL * 2];
    let (reader, _, calls) = counted(wire(&[record.clone(), snapshot(1)]), 1);
    let mut player = ReplayPlayer::from_reader(reader);
    assert!(player.read_messages_through(0).is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), MAX_READS_PER_POLL);
    assert_eq!(player.status(), crate::reader::ReplayStatus::Loading);
    let mut received = Vec::new();
    for _ in 0..8 {
        let before = calls.load(Ordering::Relaxed);
        received.extend(player.read_messages_through(0));
        assert!(calls.load(Ordering::Relaxed) - before <= MAX_READS_PER_POLL);
        if !received.is_empty() {
            break;
        }
    }
    assert_eq!(received, vec![message(record)]);
    assert!(player.read_messages_through(0).is_empty());
    assert_eq!(player.read_messages_through(1), vec![message(snapshot(1))]);
}

#[test]
fn bounded_batches_report_catching_up_until_target_tick_is_drained() {
    let records: Vec<_> = (0..300).map(snapshot).collect();
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    assert_eq!(player.read_messages_through(0), vec![message(snapshot(0))]);
    let mut received = Vec::new();
    for _ in 0..4 {
        received.extend(player.read_messages_through(150));
        if player.status() != crate::reader::ReplayStatus::CatchingUp {
            break;
        }
    }
    assert_eq!(
        received,
        (1..=150)
            .map(|tick| message(snapshot(tick)))
            .collect::<Vec<_>>()
    );
    assert_eq!(player.status(), crate::reader::ReplayStatus::Playing);
    assert_eq!(
        player.read_messages_through(151),
        vec![message(snapshot(151))]
    );
}

#[test]
fn orders_before_any_snapshot_flow_out_in_bounded_batches() {
    let record = ReplayRecord::Orders {
        tick: Tick::ZERO,
        orders: Vec::new(),
    };
    let reader = RepeatedRead::new(
        frames(&[record]),
        1024 * 1024 * 1024,
        Arc::new(AtomicUsize::new(0)),
    );
    let mut player = ReplayPlayer::from_reader(reader);
    for _ in 0..100 {
        let batch = player.read_messages_through(0);
        assert!(!batch.is_empty());
        assert!(batch.len() <= MAX_RECORDS_PER_POLL);
        assert!(
            batch
                .iter()
                .all(|message| matches!(message, ServerMsg::Orders { .. }))
        );
    }
    assert!(player.error().is_none());
}

#[test]
fn a_camera_sample_waits_for_its_tick_and_only_changes_its_seat() {
    use dotaoss_proto::{Fixed, ReplayCamera, Vec2};
    let camera = ReplayCamera::DotaEye {
        eye: Vec2::from_ints(8192, 7424),
        ground: Fixed::from_int(128),
        zoom: Fixed { raw: 32768 },
    };
    let records = [
        snapshot(0),
        snapshot(1),
        snapshot(2),
        ReplayRecord::Camera {
            tick: Tick::new(2),
            slot: SlotId::of::<0>(),
            view: camera,
        },
    ];
    let mut player = ReplayPlayer::from_bytes(wire(&records));
    assert_eq!(player.read_messages_through(1).len(), 2);
    assert_eq!(player.camera(SlotId::of::<0>()), None);
    assert_eq!(player.read_messages_through(2).len(), 1);
    assert_eq!(player.camera(SlotId::of::<0>()), Some(camera));
    assert_eq!(player.camera(SlotId::of::<1>()), None);
}

#[test]
fn a_camera_sample_for_an_out_of_range_seat_names_the_error() {
    use dotaoss_proto::{Fixed, ReplayCamera, Vec2};
    let mut player = ReplayPlayer::from_bytes(wire(&[ReplayRecord::Camera {
        tick: Tick::ZERO,
        slot: SlotId::UNOWNED,
        view: ReplayCamera::DotaEye {
            eye: Vec2::ZERO,
            ground: Fixed::ZERO,
            zoom: Fixed::ONE,
        },
    }]));
    assert!(player.read_messages_through(0).is_empty());
    assert_eq!(
        player.error().unwrap().to_string(),
        "replay camera at tick 0 names invalid seat 255"
    );
}

#[test]
fn a_quickbuy_of_an_out_of_range_seat_names_the_error() {
    let quickbuy = |slot| ReplayRecord::Quickbuy {
        tick: Tick::ZERO,
        slot,
        items: Vec::new(),
    };
    let last = SlotId::new(dotaoss_proto::limits::MAX_SEATS as u8 - 1).expect("a seat");
    let records = wire(&[quickbuy(last), quickbuy(SlotId::UNOWNED)]);
    let mut player = ReplayPlayer::from_bytes(records);
    assert_eq!(player.read_through(0), [quickbuy(last)]);
    assert_eq!(
        player.error().unwrap().to_string(),
        "replay quickbuy at tick 0 names invalid seat 255"
    );
}

fn tick_records(tick: u32) -> Vec<ReplayRecord> {
    use dotaoss_proto::{Order, SlotOrder, Team};
    let mut rec = snapshot(tick);
    if let ReplayRecord::Msg(ServerMsg::Spectate(full)) = &mut rec {
        full.events.push(EventKind::StructureDestroyed {
            unit: EntityId::new(tick, 0),
            team: Team::Dire,
            kind: dotaoss_proto::UnitKind::Tower,
            lane: Some(1),
            tier: Some(1),
            ranged: None,
        });
    }
    vec![
        rec,
        ReplayRecord::Orders {
            tick: Tick::new(tick),
            orders: vec![SlotOrder {
                slot: SlotId::of::<0>(),
                order: dotaoss_proto::RecordedOrder::Unit {
                    unit: None,
                    order: Order::Move {
                        target: dotaoss_proto::NavTarget::None,
                    },
                    queue: dotaoss_proto::QueueMode::Now,
                },
            }],
        },
    ]
}

#[test]
fn snapshots_events_orders_and_match_end_remain_in_file_order_across_batches() {
    use super::fixtures::match_start;
    use dotaoss_proto::{MatchStats, Team};
    let mut records = vec![match_start(30)];
    for tick in 0..100 {
        records.extend(tick_records(tick));
    }
    records.push(ReplayRecord::Msg(ServerMsg::MatchOver {
        winner: Team::Radiant,
        stats: MatchStats {
            duration: Ticks::new(99),
            slots: Vec::new(),
            leaves: Vec::new(),
        },
    }));
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    let mut received = Vec::new();
    for _ in 0..records.len() {
        let batch = player.read_messages_through(100);
        assert!(batch.len() <= MAX_RECORDS_PER_POLL);
        received.extend(batch);
        if player.finished() {
            break;
        }
    }
    assert!(player.finished());
    assert!(player.error().is_none());
    assert_eq!(
        received,
        records.into_iter().map(message).collect::<Vec<_>>()
    );
}

#[test]
fn future_orders_block_following_events_until_their_tick() {
    let mut records = vec![snapshot(0)];
    let future = tick_records(2);
    records.push(future[1].clone());
    records.push(future[0].clone());
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    assert_eq!(player.read_messages_through(0), vec![message(snapshot(0))]);
    assert!(player.read_messages_through(1).is_empty());
    assert_eq!(
        player.read_messages_through(2),
        vec![message(future[1].clone()), message(future[0].clone())]
    );
}

#[test]
fn future_paused_spectate_waits_for_its_tick() {
    use super::fixtures::match_start;
    let mut pause_msg = snapshot(5);
    if let ReplayRecord::Msg(ServerMsg::Spectate(rec)) = &mut pause_msg {
        rec.view.pause = Some(dotaoss_proto::PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: Ticks::ZERO,
            unpause_lock: Ticks::ZERO,
        });
    }
    let orders_msg = ReplayRecord::Orders {
        tick: Tick::new(5),
        orders: Vec::new(),
    };
    let records = vec![
        match_start(30),
        snapshot(0),
        pause_msg.clone(),
        orders_msg.clone(),
    ];
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    let initial = player.read_messages_through(0);
    assert_eq!(initial.len(), 2, "only MatchStart and snapshot(0)");
    assert!(
        player.read_messages_through(4).is_empty(),
        "tick 4 is still before tick 5"
    );
    assert_eq!(
        player.read_messages_through(5),
        vec![message(pause_msg), message(orders_msg)]
    );
}

fn facts(tick: u32) -> dotaoss_proto::SideFacts {
    let entity = |idx| EntityId::new(idx, 1);
    dotaoss_proto::SideFacts {
        tick: Tick::new(tick),
        images: vec![(entity(7), entity(3))],
        enemy_bars: vec![(
            entity(3),
            vec![dotaoss_proto::AbilityId(780), dotaoss_proto::AbilityId(781)],
        )],
    }
}

#[test]
fn side_facts_play_out_just_before_their_snapshot_and_not_before_its_tick() {
    use super::fixtures::match_start;
    let records = vec![
        match_start(30),
        snapshot(0),
        ReplayRecord::SideFacts(facts(1)),
        snapshot(1),
        ReplayRecord::SideFacts(facts(2)),
        snapshot(2),
    ];
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    assert_eq!(player.read_through(0), vec![match_start(30), snapshot(0)]);
    assert!(player.read_through(0).is_empty());
    assert_eq!(
        player.read_through(1),
        vec![ReplayRecord::SideFacts(facts(1)), snapshot(1)]
    );
    assert_eq!(
        player.read_through(2),
        vec![ReplayRecord::SideFacts(facts(2)), snapshot(2)]
    );
    assert!(player.error().is_none());
}

#[test]
fn side_facts_are_left_out_of_the_messages_a_reader_without_use_for_them_reads() {
    use super::fixtures::match_start;
    let records = vec![
        match_start(30),
        snapshot(0),
        ReplayRecord::SideFacts(facts(1)),
        snapshot(1),
    ];
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    assert_eq!(player.read_messages_through(0).len(), 2);
    assert_eq!(player.read_messages_through(1), vec![message(snapshot(1))]);
}
