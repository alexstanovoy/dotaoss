use std::io::{self, Cursor, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_proto::{EntityId, EventKind, MAX_PAYLOAD_LEN, ReplayRecord, ServerMsg, SlotId};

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
    let messages = player.poll(0.0);

    assert_eq!(messages.len(), 1);
    assert!(matches!(&messages[0], ServerMsg::Snapshot { view } if view.tick == 0));
    assert_eq!(bytes.load(Ordering::Relaxed), wire(&[snapshot(0)]).len());
}

#[test]
fn fragmented_io_preserves_every_message_for_each_fragment_size() {
    let records: Vec<_> = (0..20).map(snapshot).collect();
    for fragment in 1..=32 {
        let (reader, _, _) = counted(wire(&records), fragment);
        let mut player = ReplayPlayer::from_reader(reader);
        let mut received = player.poll(0.0);
        player.advance_ticks(20.0);
        for _ in 0..100 {
            received.extend(player.poll(0.0));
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
            tick: Some(2),
            from: Speaker::Seat(SlotId(1)),
            line: Line {
                to: Audience::Team,
                body: Body::Text("мид 下路 한국어".to_string()),
            },
        }),
    );
    let packed = compress_to_vec(&wire(&records)[..], CompressionLevel::Fastest);
    for fragment in [1, 7, 4096] {
        let (reader, _, _) = counted(packed.clone(), fragment);
        let mut player = ReplayPlayer::from_reader(reader);
        let mut received = player.poll(0.0);
        player.advance_ticks(20.0);
        for _ in 0..200 {
            received.extend(player.poll(0.0));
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
    let stream = compress_to_vec(&wire(&records)[..], CompressionLevel::Fastest);
    assert!(stream.len() > MAX_READS_PER_POLL);
    let payload_len = 3 * MAX_READS_PER_POLL;
    let mut packed = stream;
    packed.extend(0x184D_2A50u32.to_le_bytes());
    packed.extend((payload_len as u32).to_le_bytes());
    packed.resize(packed.len() + payload_len, 7);
    let length = packed.len();
    let (reader, bytes, calls) = counted(packed, 1);
    let mut player = ReplayPlayer::from_reader(reader);
    player.paused = true;
    player.advance_ticks(200.0);
    let mut received = Vec::new();
    for _ in 0..length {
        let before = calls.load(Ordering::Relaxed);
        received.extend(player.poll(1.0));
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
        assert_eq!(player.poll(60.0), vec![message(snapshot(0))]);
        assert_eq!(player.bytes_read(), head + frame.len() as u64);
        assert_eq!(bytes.load(Ordering::Relaxed), REPLAY_BUFFER_CAPACITY);
        let mut received = 1;
        for _ in 0..20 {
            let before = player.bytes_read();
            let batch = player.poll(60.0);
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
    // Pad a valid ServerMsg::Events batch up to exact MAX_PAYLOAD_LEN bytes using legal events.
    let small = EventKind::LevelUp {
        unit: EntityId {
            idx: 1,
            generation: 1,
        },
        level: 2,
    };
    let one_len = frames(&[ReplayRecord::Msg(ServerMsg::Events {
        tick: 0,
        events: vec![small.clone()],
    })])
    .len()
        - frames(&[ReplayRecord::Msg(ServerMsg::Events {
            tick: 0,
            events: Vec::new(),
        })])
        .len();
    let count = (MAX_PAYLOAD_LEN - 32) / one_len;
    let mut events = vec![small.clone(); count];
    loop {
        let len = frames(&[ReplayRecord::Msg(ServerMsg::Events {
            tick: 0,
            events: events.clone(),
        })])
        .len()
            - 4;
        if len + one_len <= MAX_PAYLOAD_LEN {
            events.push(small.clone());
        } else {
            let rem = MAX_PAYLOAD_LEN - len;
            if rem > 0 {
                // Adjust last event's varint-encoded idx to land on exact MAX_PAYLOAD_LEN.
                let mut padded = 0u32;
                let mut left = rem;
                for shift in 0..4 {
                    if left == 0 {
                        break;
                    }
                    padded |= 0x80u32 << (shift * 7);
                    left -= 1;
                }
                if let Some(EventKind::LevelUp { unit, .. }) = events.last_mut() {
                    unit.idx = padded;
                }
            }
            break;
        }
    }
    let record = ReplayRecord::Msg(ServerMsg::Events { tick: 0, events });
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
        received.extend(player.poll(60.0));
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
    assert_eq!(player.status(), crate::reader::ReplayStatus::Playing);
}

#[test]
fn read_call_budget_yields_with_a_partial_payload_and_preserves_loading_clock() {
    let mut record = snapshot(0);
    let ReplayRecord::Msg(ServerMsg::Snapshot { view }) = &mut record else {
        unreachable!()
    };
    view.felled_trees = vec![1; MAX_READS_PER_POLL * 2];
    let (reader, _, calls) = counted(wire(&[record.clone(), snapshot(1)]), 1);
    let mut player = ReplayPlayer::from_reader(reader);
    assert!(player.poll(60.0).is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), MAX_READS_PER_POLL);
    assert_eq!(player.status(), crate::reader::ReplayStatus::Loading);
    let mut received = Vec::new();
    for _ in 0..8 {
        let before = calls.load(Ordering::Relaxed);
        received.extend(player.poll(60.0));
        assert!(calls.load(Ordering::Relaxed) - before <= MAX_READS_PER_POLL);
        if !received.is_empty() {
            break;
        }
    }
    assert_eq!(received, vec![message(record)]);
    assert!(player.poll(60.0).is_empty());
    assert_eq!(player.poll(1.0 / 30.0), vec![message(snapshot(1))]);
}

#[test]
fn queued_seek_completes_under_backpressure_without_adding_elapsed_time() {
    let records: Vec<_> = (0..300).map(snapshot).collect();
    let mut player = ReplayPlayer::from_reader(Cursor::new(wire(&records)));
    player.poll(0.0);
    player.advance_ticks(150.0);
    let mut received = Vec::new();
    for _ in 0..4 {
        received.extend(player.poll(60.0));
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
    assert_eq!(player.poll(1.0 / 30.0), vec![message(snapshot(151))]);
}

#[test]
fn orders_before_any_snapshot_flow_out_in_bounded_batches() {
    let record = ReplayRecord::Orders {
        tick: 0,
        orders: Vec::new(),
    };
    let reader = RepeatedRead::new(
        frames(&[record]),
        1024 * 1024 * 1024,
        Arc::new(AtomicUsize::new(0)),
    );
    let mut player = ReplayPlayer::from_reader(reader);
    for _ in 0..100 {
        let batch = player.poll(0.0);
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
