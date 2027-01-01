use super::*;

const ORIGIN: Origin = Origin {
    stream: 300,
    incarnation: 7,
};
const HASH_VALUE: u64 = 0x0123_4567_89AB_CDEF;

fn change(seq: u64, hash: Option<u64>, payload: &[u8]) -> Change<'_> {
    Change {
        seq,
        tick: 1_000 + seq as u32,
        ticks: 1,
        hash,
        payload,
    }
}

fn every_kind() -> Vec<Frame<'static>> {
    let pair = SnapshotPair {
        origin: ORIGIN,
        answers: 3,
        seq: 9,
        tick: 50,
        ticks: 2,
        hash: HASH_VALUE,
        older: b"older",
        step: Some(b"step"),
    };
    vec![
        Frame::Snapshot(Snapshot {
            origin: ORIGIN,
            seq: 1,
            tick: u32::MAX,
            hash: HASH_VALUE,
            state: b"state",
        }),
        Frame::Delta(ORIGIN, change(2, None, b"")),
        Frame::Delta(ORIGIN, change(2, Some(HASH_VALUE), b"step")),
        Frame::Bundle(Bundle {
            origin: ORIGIN,
            changes: vec![
                change(2, None, b"one"),
                change(3, Some(HASH_VALUE), b""),
                change(4, None, b"three"),
            ],
        }),
        Frame::TickSync(TickSync {
            origin: ORIGIN,
            seq: u64::MAX,
            tick: 0,
            hash: None,
        }),
        Frame::TickSync(TickSync {
            origin: ORIGIN,
            seq: 5,
            tick: 9,
            hash: Some(HASH_VALUE),
        }),
        Frame::TickSync(TickSync {
            origin: ORIGIN,
            seq: 0,
            tick: 9,
            hash: Some(HASH_VALUE),
        }),
        Frame::SnapshotPair(pair),
        Frame::SnapshotPair(SnapshotPair { step: None, ..pair }),
        Frame::SnapshotPair(SnapshotPair {
            step: None,
            ticks: 0,
            ..pair
        }),
        Frame::Sideband(Sideband {
            tick: 8,
            tag: u16::MAX,
            bytes: b"aside",
        }),
    ]
}

fn encoded(frame: &Frame<'_>) -> Vec<u8> {
    let mut bytes = Vec::new();
    frame.encode(&mut bytes);
    bytes
}

/// Why bytes are refused; none if they are not.
fn refused(bytes: &[u8]) -> Option<StreamError> {
    Frame::decode(bytes, &FrameLimits::default(), &mut Vec::new()).err()
}

#[test]
fn every_frame_is_read_back() {
    for frame in every_kind() {
        let bytes = encoded(&frame);
        let mut unpacked = Vec::new();
        let read = Frame::decode(&bytes, &FrameLimits::default(), &mut unpacked);
        assert_eq!(read, Ok(frame));
    }
}

#[test]
fn a_frame_with_a_reserved_bit_is_refused() {
    for frame in every_kind() {
        for bit in [5, 7] {
            let mut bytes = encoded(&frame);
            bytes[0] |= 1 << bit;
            assert_eq!(refused(&bytes), Some(StreamError::Reserved), "{frame:?}");
        }
    }
}

#[test]
fn a_frame_that_must_or_must_not_have_a_hash_says_so_in_its_lead() {
    for frame in every_kind() {
        let mut bytes = encoded(&frame);
        bytes[0] ^= HASH;
        match frame {
            Frame::Delta(..) | Frame::TickSync(_) => {}
            _ => assert_eq!(refused(&bytes), Some(StreamError::Reserved), "{frame:?}"),
        }
    }
}

#[test]
fn a_frame_with_a_byte_more_or_less_is_refused() {
    for frame in every_kind() {
        let bytes = encoded(&frame);
        let open_end = matches!(
            frame,
            Frame::Snapshot(_)
                | Frame::Delta(..)
                | Frame::SnapshotPair(SnapshotPair { step: Some(_), .. })
        );
        if !open_end {
            let mut longer = bytes.clone();
            longer.push(0);
            assert_eq!(refused(&longer), Some(StreamError::Trailing), "{frame:?}");
            let shorter = &bytes[..bytes.len() - 1];
            assert_eq!(refused(shorter), Some(StreamError::Truncated), "{frame:?}");
        }
        assert_eq!(
            refused(&bytes[..1]),
            Some(StreamError::Truncated),
            "{frame:?}"
        );
    }
    assert_eq!(refused(&[]), Some(StreamError::Truncated));
}

#[test]
fn a_tag_that_no_publisher_sends_is_refused() {
    for tag in [0, 5, 7, 9, 10, 11, 12, 13, 14, 15] {
        assert_eq!(refused(&[tag, 0, 1]), Some(StreamError::UnknownTag(tag)));
    }
}

#[test]
fn numbers_that_mean_nothing_are_refused() {
    let zero_incarnation = [Tag::TickSync as u8, 0, 0, 1, 1];
    let zero_number = [Tag::TickSync as u8, 0, 1, 0, 1];
    let longer_than_time = [Tag::Delta as u8, 0, 1, 1, 5, 6];
    let empty_bundle = [Tag::Bundle as u8, 0, 1, 0];
    for bytes in [
        &zero_incarnation[..],
        &zero_number,
        &longer_than_time,
        &empty_bundle,
    ] {
        assert_eq!(refused(bytes), Some(StreamError::OutOfRange), "{bytes:?}");
    }
    let odd_flag = [Tag::Bundle as u8, 0, 1, 1, 2];
    assert_eq!(refused(&odd_flag), Some(StreamError::Reserved));
}

#[test]
fn a_bundle_with_a_gap_in_numbers_or_time_is_refused() {
    let steps = |second: Change<'static>| {
        encoded(&Frame::Bundle(Bundle {
            origin: ORIGIN,
            changes: vec![change(2, None, b"a"), second],
        }))
    };
    assert_eq!(refused(&steps(change(3, None, b"b"))), None);
    assert_eq!(
        refused(&steps(change(4, None, b"b"))),
        Some(StreamError::Gap)
    );
    assert_eq!(
        refused(&steps(change(2, None, b"b"))),
        Some(StreamError::Gap)
    );
    let later = Change {
        tick: 1_005,
        ..change(3, None, b"b")
    };
    assert_eq!(refused(&steps(later)), Some(StreamError::Gap));
}

#[test]
fn a_pair_without_an_older_state_has_no_step() {
    let mut bytes = Vec::new();
    Frame::SnapshotPair(SnapshotPair {
        origin: ORIGIN,
        answers: 0,
        seq: 1,
        tick: 5,
        ticks: 0,
        hash: 0,
        older: b"",
        step: Some(b"step"),
    })
    .encode(&mut bytes);
    assert_eq!(refused(&bytes), Some(StreamError::OutOfRange));
}

#[test]
fn what_passes_a_limit_is_refused_and_what_meets_it_is_not() {
    let limits = FrameLimits {
        max_snapshot_bytes: 10,
        max_delta_bytes: 4,
    };
    let refused = |frame: Frame<'_>| {
        let bytes = encoded(&frame);
        Frame::decode(&bytes, &limits, &mut Vec::new()).err()
    };
    let snapshot = |state| {
        Frame::Snapshot(Snapshot {
            origin: ORIGIN,
            seq: 1,
            tick: 1,
            hash: 0,
            state,
        })
    };
    assert_eq!(refused(snapshot(&[0; 10])), None);
    assert_eq!(
        refused(snapshot(&[0; 11])),
        Some(StreamError::TooLarge("a snapshot"))
    );
    let delta = |payload| Frame::Delta(ORIGIN, change(2, None, payload));
    assert_eq!(refused(delta(&[0; 4])), None);
    assert_eq!(
        refused(delta(&[0; 5])),
        Some(StreamError::TooLarge("a delta"))
    );
    let bundle = |payload| {
        Frame::Bundle(Bundle {
            origin: ORIGIN,
            changes: vec![change(2, None, payload)],
        })
    };
    assert_eq!(refused(bundle(&[0; 4])), None);
    assert_eq!(
        refused(bundle(&[0; 5])),
        Some(StreamError::TooLarge("a delta"))
    );
    let many = |count: u64| {
        Frame::Bundle(Bundle {
            origin: ORIGIN,
            changes: (1..=count).map(|seq| change(seq, None, &[])).collect(),
        })
    };
    assert_eq!(refused(many(MAX_BUNDLE_DELTAS as u64)), None);
    let too_many = refused(many(MAX_BUNDLE_DELTAS as u64 + 1));
    assert_eq!(too_many, Some(StreamError::TooLarge("a bundle")));
    let sideband = |bytes| {
        Frame::Sideband(Sideband {
            tick: 1,
            tag: 1,
            bytes,
        })
    };
    assert_eq!(refused(sideband(&[0; 10])), None);
    assert_eq!(
        refused(sideband(&[0; 11])),
        Some(StreamError::TooLarge("a sideband"))
    );
}
