use std::io::{self, Cursor, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use dotaoss_core::BUILD_ID;
use dotaoss_proto::limits::{MAX_SIDE_BARS, MAX_SIDE_IMAGES};
use dotaoss_proto::{
    AbilityId, EntityId, MAX_ABILITY_SLOTS, MAX_PAYLOAD_LEN, REPLAY_HEADER_LEN, ReplayHeader,
    ReplayIdCounts, ReplayRecord, ServerMsg, SideFacts, WireRevision, encode_replay_header,
};

use super::fixtures::{counted, frames, header, snapshot, wire};
use crate::reader::{MAX_READS_PER_POLL, ReplayPlayer, ReplayRefusal};

fn assert_rejected(bytes: Vec<u8>, kind: io::ErrorKind, detail: &str) {
    let mut full = header();
    full.extend(bytes);
    assert_refused_at(
        full,
        kind,
        &format!("replay record 1 at byte {REPLAY_HEADER_LEN}: {detail}"),
    );
}

fn assert_refused_at(bytes: Vec<u8>, kind: io::ErrorKind, message: &str) {
    assert_failed(bytes, |error| {
        assert_eq!(error.kind(), kind);
        assert_eq!(error.to_string(), message);
    });
}

/// A replay refused up front: the typed refusal is the error's inner one,
/// with its developer wording as the message.
fn assert_refusal(bytes: Vec<u8>, refusal: ReplayRefusal, message: &str) {
    assert_failed(bytes, |error| {
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        let inner = error.get_ref().and_then(|inner| inner.downcast_ref());
        assert_eq!(inner, Some(&refusal));
        assert_eq!(error.to_string(), message);
    });
}

fn assert_failed(bytes: Vec<u8>, check: impl FnOnce(&io::Error)) {
    let (reader, read, calls) = counted(bytes, 1);
    let mut player = ReplayPlayer::from_reader(reader);

    for _ in 0..8 {
        assert!(player.read_messages_through(0).is_empty());
        if player.error().is_some() || player.finished() {
            break;
        }
    }
    check(player.error().expect("invalid input must be reported"));
    assert!(!player.finished());
    assert_eq!(player.status(), crate::reader::ReplayStatus::Error);
    let before = (read.load(Ordering::Relaxed), calls.load(Ordering::Relaxed));
    assert!(player.read_messages_through(1).is_empty());
    assert_eq!(
        (read.load(Ordering::Relaxed), calls.load(Ordering::Relaxed)),
        before,
        "failed streams are terminal"
    );
}

#[test]
fn every_invalid_framing_is_rejected_with_its_reason() {
    use io::ErrorKind::{InvalidData, UnexpectedEof};
    let mut cases = vec![
        (
            Vec::new(),
            InvalidData,
            "no replay records in the file".to_string(),
        ),
        (vec![0; 4], InvalidData, "empty payload length".to_string()),
    ];
    for length in 1..4 {
        let detail = format!("truncated length prefix: expected 4 bytes, got {length}");
        cases.push((vec![1; length], UnexpectedEof, detail));
    }
    for length in [MAX_PAYLOAD_LEN as u32 + 1, u32::MAX] {
        let detail = format!("payload length {length} exceeds {MAX_PAYLOAD_LEN} bytes");
        cases.push((length.to_le_bytes().to_vec(), InvalidData, detail));
    }
    let frame = frames(&[snapshot(0)]);
    let length = frame.len() - 4;
    for received in 0..length {
        let detail = format!("truncated payload: expected {length} bytes, got {received}");
        cases.push((frame[..4 + received].to_vec(), UnexpectedEof, detail));
    }
    for (bytes, kind, detail) in cases {
        assert_rejected(bytes, kind, &detail);
    }
}

/// A replay is played behind its raw 56-byte header: an incompatible wire revision or larger ID
/// tables are refused up front, while a different `build_id` with a compatible revision still plays.
#[test]
fn a_replay_without_a_compatible_header_is_refused_before_any_message() {
    let newer_rev = WireRevision {
        epoch: WireRevision::CURRENT.epoch,
        minor: WireRevision::CURRENT.minor + 1,
    };
    let mut newer_file = encode_replay_header(ReplayHeader {
        revision: newer_rev,
        ..ReplayHeader::current(BUILD_ID)
    })
    .to_vec();
    newer_file.extend(frames(&[snapshot(0)]));

    let bigger_ids = ReplayIdCounts {
        items: ReplayIdCounts::CURRENT.items + 1,
        ..ReplayIdCounts::CURRENT
    };
    let mut bigger_ids_file = encode_replay_header(ReplayHeader {
        ids: bigger_ids,
        ..ReplayHeader::current(BUILD_ID)
    })
    .to_vec();
    bigger_ids_file.extend(frames(&[snapshot(0)]));

    let mut not_a_replay = vec![0u8; REPLAY_HEADER_LEN];
    not_a_replay[..8].copy_from_slice(b"nope.drp");
    not_a_replay.extend(frames(&[snapshot(0)]));
    let cases = [
        (
            Vec::new(),
            ReplayRefusal::NoHeader,
            "no replay header this build reads: not a DotaOSS replay, or one recorded before \
             replays had one"
                .to_string(),
        ),
        (
            vec![1, 0, 0, 0, 255],
            ReplayRefusal::NoHeader,
            "no replay header this build reads: not a DotaOSS replay, or one recorded before \
             replays had one"
                .to_string(),
        ),
        (
            newer_file.clone(),
            ReplayRefusal::IncompatibleRevision {
                reader: WireRevision::CURRENT,
                file: newer_rev,
            },
            format!(
                "incompatible replay wire revision: file is {}.{}, reader supports {}.0..={}.{}",
                newer_rev.epoch,
                newer_rev.minor,
                WireRevision::CURRENT.epoch,
                WireRevision::CURRENT.epoch,
                WireRevision::CURRENT.minor
            ),
        ),
        (
            bigger_ids_file,
            ReplayRefusal::UnknownIds {
                reader: ReplayIdCounts::CURRENT,
                file: bigger_ids,
            },
            format!(
                "replay references newer ID tables ({bigger_ids:?}) than this build supports ({:?})",
                ReplayIdCounts::CURRENT
            ),
        ),
        (
            not_a_replay,
            ReplayRefusal::NotDotaOSS,
            "not a DotaOSS replay".to_string(),
        ),
    ];
    for (bytes, refusal, message) in cases {
        assert_refusal(bytes, refusal, &message);
    }

    // Incompatible-revision replays are also refused by `from_keyframe` and `meta_of_replay`
    // without decoding any frames or Zstd data.
    let keyframe_err =
        ReplayPlayer::from_keyframe(Cursor::new(newer_file.clone()), REPLAY_HEADER_LEN as u64)
            .err()
            .expect("from_keyframe must refuse newer revision");
    assert_eq!(
        keyframe_err
            .get_ref()
            .and_then(|e| e.downcast_ref::<ReplayRefusal>()),
        Some(&ReplayRefusal::IncompatibleRevision {
            reader: WireRevision::CURRENT,
            file: newer_rev,
        })
    );
    let meta_err = crate::reader::meta_of_replay(Cursor::new(newer_file))
        .expect_err("meta_of_replay must refuse newer revision");
    assert_eq!(
        meta_err
            .get_ref()
            .and_then(|e| e.downcast_ref::<ReplayRefusal>()),
        Some(&ReplayRefusal::IncompatibleRevision {
            reader: WireRevision::CURRENT,
            file: newer_rev,
        })
    );
}

#[test]
fn deferred_failure_preserves_prior_messages_and_reports_record_and_offset() {
    let event = ReplayRecord::Msg(ServerMsg::Orders {
        tick: dotaoss_proto::Tick::ZERO,
        orders: Vec::new(),
    });
    let mut bytes = wire(&[snapshot(0), event.clone()]);
    let offset = bytes.len();
    bytes.extend_from_slice(&[1, 0]);
    let mut player = ReplayPlayer::from_reader(Cursor::new(bytes));
    let messages = player.read_messages_through(0);

    assert_eq!(
        messages,
        vec![
            super::fixtures::message(snapshot(0)),
            super::fixtures::message(event)
        ]
    );
    let error = player.error().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    assert_eq!(
        error.to_string(),
        format!(
            "replay record 3 at byte {offset}: truncated length prefix: expected 4 bytes, got 2"
        )
    );
    assert!(!player.finished());
}

#[test]
fn clean_eof_is_terminal_and_is_not_an_error() {
    let (reader, bytes, calls) = counted(wire(&[snapshot(0)]), 1);
    let mut player = ReplayPlayer::from_reader(reader);
    let mut got = Vec::new();
    for _ in 0..8 {
        got.extend(player.read_messages_through(0));
        if player.finished() || player.error().is_some() {
            break;
        }
    }
    assert_eq!(got.len(), 1);
    assert!(player.finished());
    assert!(player.error().is_none());
    assert_eq!(player.status(), crate::reader::ReplayStatus::Finished);
    let before = (bytes.load(Ordering::Relaxed), calls.load(Ordering::Relaxed));
    assert!(player.read_messages_through(u32::MAX).is_empty());
    assert_eq!(
        (bytes.load(Ordering::Relaxed), calls.load(Ordering::Relaxed)),
        before
    );
}

struct InterruptedRead {
    calls: Arc<AtomicUsize>,
    remaining: usize,
    source: Cursor<Vec<u8>>,
}

impl Read for InterruptedRead {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        if self.remaining > 0 {
            self.remaining -= 1;
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        self.source.read(target)
    }
}

#[test]
fn repeated_interruptions_yield_at_the_read_budget_and_resume() {
    let calls = Arc::new(AtomicUsize::new(0));
    let reader = InterruptedRead {
        calls: calls.clone(),
        remaining: MAX_READS_PER_POLL,
        source: Cursor::new(wire(&[snapshot(0)])),
    };
    let mut player = ReplayPlayer::from_reader(reader);

    assert!(player.read_messages_through(0).is_empty());

    assert_eq!(calls.load(Ordering::Relaxed), MAX_READS_PER_POLL);
    assert_eq!(player.bytes_read(), 0);
    assert!(player.error().is_none());
    assert_eq!(player.status(), crate::reader::ReplayStatus::Loading);
    assert_eq!(player.read_messages_through(0).len(), 1);
}

#[test]
fn reader_failure_keeps_the_io_kind_and_context() {
    let (mut reader, _, _) = counted(vec![1, 0], 1);
    reader.limit = 2;
    let mut player = ReplayPlayer::from_reader(reader);

    assert!(player.read_messages_through(0).is_empty());

    let error = player.error().unwrap();
    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert_eq!(
        error.to_string(),
        "replay record 1 at byte 0: read crossed the permitted replay prefix"
    );
}

/// Encodes one valid `ReplayRecord` frame of exact byte length `total_len` (for lengths >= 32).
fn frame_of_exact_len(total_len: usize) -> Vec<u8> {
    let probe =
        dotaoss_proto::encode_frame_to_vec(&ReplayRecord::Msg(ServerMsg::Compressed(vec![
            0u8;
            total_len
                - 16
        ])))
        .expect("probe frame encodes");
    let overhead = probe.len() - (total_len - 16);
    let mut payload_len = total_len - overhead;
    let mut frame =
        dotaoss_proto::encode_frame_to_vec(&ReplayRecord::Msg(ServerMsg::Compressed(vec![
            0u8;
            payload_len
        ])))
        .expect("exact frame encodes");
    if frame.len() != total_len {
        payload_len = (payload_len as isize + (total_len as isize - frame.len() as isize)) as usize;
        frame = dotaoss_proto::encode_frame_to_vec(&ReplayRecord::Msg(ServerMsg::Compressed(
            vec![0u8; payload_len],
        )))
        .expect("adjusted frame encodes");
    }
    assert_eq!(frame.len(), total_len);
    frame
}

/// Streams a valid plain-frame replay of exact byte length `head + repeats * body + tail` without
/// allocating the whole file in memory, counting every byte pulled from it.
struct PlainReplayStream {
    head: Vec<u8>,
    body: Vec<u8>,
    tail: Vec<u8>,
    repeats: u64,
    phase: u8,
    pos: usize,
    pulled: Arc<AtomicU64>,
}

impl Read for PlainReplayStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut written = 0;
        while written < buf.len() {
            let slice = match self.phase {
                0 => &self.head[..],
                1 if self.repeats > 0 => &self.body[..],
                2 => &self.tail[..],
                _ => break,
            };
            let n = (buf.len() - written).min(slice.len() - self.pos);
            buf[written..written + n].copy_from_slice(&slice[self.pos..self.pos + n]);
            written += n;
            self.pos += n;
            if self.pos == slice.len() {
                self.pos = 0;
                match self.phase {
                    0 => self.phase = if self.repeats > 0 { 1 } else { 2 },
                    1 => {
                        self.repeats -= 1;
                        if self.repeats == 0 {
                            self.phase = 2;
                        }
                    }
                    _ => self.phase = 3,
                }
            }
        }
        self.pulled.fetch_add(written as u64, Ordering::Relaxed);
        Ok(written)
    }
}

fn plain_replay_of_len(total: u64) -> (PlainReplayStream, Arc<AtomicU64>) {
    let head = header();
    let body = frame_of_exact_len(1 << 20);
    let rem = total - head.len() as u64;
    let body_len = body.len() as u64;
    let mut repeats = rem / body_len;
    let mut tail_len = (rem % body_len) as usize;
    if tail_len > 0 && tail_len < 32 {
        repeats -= 1;
        tail_len += body.len();
    }
    let tail = if tail_len == 0 {
        Vec::new()
    } else {
        frame_of_exact_len(tail_len)
    };
    assert_eq!(
        head.len() as u64 + repeats * body_len + tail.len() as u64,
        total
    );
    let pulled = Arc::new(AtomicU64::new(0));
    let stream = PlainReplayStream {
        head,
        body,
        tail,
        repeats,
        phase: 0,
        pos: 0,
        pulled: Arc::clone(&pulled),
    };
    (stream, pulled)
}

#[test]
fn uncompressed_replays_are_capped_at_the_file_size_ceiling() {
    let ceiling = crate::reader::MAX_REPLAY_FILE_BYTES;
    // Exact ceiling passes cleanly.
    let (stream, pulled) = plain_replay_of_len(ceiling);
    let mut player = ReplayPlayer::from_reader(stream);
    while !player.finished() && player.error().is_none() {
        player.read_messages_through(u32::MAX);
    }
    assert!(
        player.error().is_none(),
        "exact ceiling: {:?}",
        player.error()
    );
    assert!(player.finished());
    assert_eq!(pulled.load(Ordering::Relaxed), ceiling);

    // Exact N + 1 and large overshoot past the ceiling are both refused without reading past N + 1.
    for over in [ceiling + 1, ceiling + (1 << 20)] {
        let (stream, pulled) = plain_replay_of_len(over);
        let mut player = ReplayPlayer::from_reader(stream);
        while !player.finished() && player.error().is_none() {
            player.read_messages_through(u32::MAX);
        }
        let error = player
            .error()
            .expect("uncompressed replay past MAX_REPLAY_FILE_BYTES must be refused");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(
            error
                .to_string()
                .contains(&format!("the replay file is past {ceiling} bytes")),
            "{error}"
        );
        assert!(
            pulled.load(Ordering::Relaxed) <= ceiling + 1,
            "plain replay reader pulled {} bytes past {ceiling}",
            pulled.load(Ordering::Relaxed)
        );
    }
}

#[test]
fn side_facts_past_a_bound_are_refused_naming_their_record_and_offset() {
    let entity = |idx| EntityId::new(idx, 1);
    let hostile = |images, bars, bar_len| {
        ReplayRecord::SideFacts(SideFacts {
            tick: dotaoss_proto::Tick::new(1),
            images: vec![(entity(1), entity(2)); images],
            enemy_bars: vec![(entity(3), vec![AbilityId(780); bar_len]); bars],
        })
    };
    let cases = [
        ("images", hostile(MAX_SIDE_IMAGES + 1, 0, 0)),
        ("bars", hostile(0, MAX_SIDE_BARS + 1, 1)),
        ("abilities", hostile(0, 1, MAX_ABILITY_SLOTS + 1)),
    ];
    for (what, record) in cases {
        let mut bytes = wire(&[snapshot(0)]);
        let offset = bytes.len();
        bytes.extend(frames(&[record]));
        let mut player = ReplayPlayer::from_reader(Cursor::new(bytes));
        assert_eq!(
            player.read_messages_through(0).len(),
            1,
            "the snapshot before the {what}"
        );
        let error = player
            .error()
            .expect("an oversized record must be reported");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData, "too many {what}");
        assert_eq!(
            error.to_string(),
            format!("replay record 2 at byte {offset}: frame payload did not decode"),
            "too many {what}"
        );
        assert!(!player.finished());
    }
}
