#![cfg(kani)]
//! Kani proofs of what stands between the bytes of a peer or a file and the memory that they may take (D1 to D3).

use crate::StreamError;
use crate::log::{CLOSING_BYTES, Cap, MAX_CHUNKS, MAX_LOG_BYTES};
use crate::pending::Pending;
use crate::varint::{MAX_U32_BYTES, MAX_U64_BYTES, Reader, write_u64};

// ---------------------------------------------------------------------------
// D1: strict varints (gate)
// ---------------------------------------------------------------------------

/// Any bytes at all, more than a number can have: what is read is exactly what would have been written, so that no number has two
/// forms, and nothing behind it is touched.
#[kani::proof]
#[kani::unwind(12)]
fn varint_strict() {
    let bytes: [u8; MAX_U64_BYTES + 1] = kani::any();
    let length: usize = kani::any();
    kani::assume(length <= bytes.len());
    let bytes = &bytes[..length];
    let mut reader = Reader::new(bytes);
    let read = reader.u64();
    let taken = length - reader.left();
    assert!(taken <= MAX_U64_BYTES);
    match read {
        Ok(value) => {
            let mut written = Vec::with_capacity(MAX_U64_BYTES);
            write_u64(&mut written, value);
            assert_eq!(written.len(), taken);
            let at: usize = kani::any();
            kani::assume(at < taken);
            assert_eq!(written[at], bytes[at]);
            kani::cover!(taken == MAX_U64_BYTES, "a number of full length is read");
            kani::cover!(
                taken == 1 && reader.left() > 0,
                "a short one is read, and no further"
            );
        }
        Err(StreamError::Overlong) => {
            assert_eq!(bytes[taken - 1], 0);
            kani::cover!(true, "a useless last byte is refused");
        }
        Err(StreamError::OutOfRange) => {
            assert_eq!(taken, MAX_U64_BYTES);
            kani::cover!(true, "a number past 64 bits is refused");
        }
        Err(error) => {
            assert_eq!(error, StreamError::Truncated);
            assert!(bytes.iter().all(|byte| *byte >= 0x80));
            kani::cover!(length == 0, "nothing is no number");
        }
    }

    // The narrower ones take the same numbers, as far as they go.
    let narrow = Reader::new(bytes).u32();
    assert_eq!(
        narrow.ok().map(u64::from),
        read.ok().filter(|value| *value <= u64::from(u32::MAX))
    );
    let narrowest = Reader::new(bytes).u16();
    assert_eq!(
        narrowest.ok().map(u64::from),
        read.ok().filter(|value| *value <= u64::from(u16::MAX))
    );
    kani::cover!(narrow.is_ok() && narrowest.is_err() && taken <= MAX_U32_BYTES);
}

// ---------------------------------------------------------------------------
// D2: pending_bound (gate)
// ---------------------------------------------------------------------------

/// From any list that holds no more than it may, one step of a peer's choice leads to another such list. So no number of frames,
/// whatever their numbers, makes it grow, and the last number of all is a number like the others.
#[kani::proof]
#[kani::unwind(4)]
fn pending_bound() {
    const COUNT: usize = 2;
    // A length that is known spares the solver most of its work, so each has its turn.
    for before in 0..=COUNT {
        if kani::any() {
            continue;
        }
        let mut pending = Pending::<(), COUNT>::any(before);
        kani::assume(pending.holds_its_bounds());
        let seq: u64 = kani::any();
        if kani::any() {
            let new = pending.insert(seq, kani::any(), ());
            let (after, _) = pending.held();
            assert!(after <= before + 1);
            kani::cover!(
                seq == u64::MAX && after == before + 1,
                "the last number waits"
            );
            kani::cover!(
                new && before == COUNT && after == COUNT,
                "one of too many goes"
            );
            kani::cover!(
                new && before == 1 && after == 1,
                "what is too large alone is not kept"
            );
            kani::cover!(!new, "a repeat is not kept twice");
        } else {
            let wanted = seq.checked_add(1).filter(|next| pending.holds(*next));
            let next = pending.take_next(seq);
            assert_eq!(next.is_some(), wanted.is_some());
            kani::cover!(wanted == Some(u64::MAX), "the last number is taken");
            kani::cover!(seq == u64::MAX && pending.is_empty(), "nothing follows it");
        }
        assert!(pending.holds_its_bounds());
        return;
    }
}

// ---------------------------------------------------------------------------
// D3: log_cap (gate)
// ---------------------------------------------------------------------------

/// From any state in which the file can still be ended within its limit, everything that the writer does once the cap admits it
/// leads to another such state. So a log never passes its limit, whatever is written and however often it is flushed.
#[kani::proof]
fn log_cap() {
    let mut cap = Cap::any();
    let open: bool = kani::any();
    let most = MAX_LOG_BYTES;
    kani::assume(cap.holds_its_bounds(open, most));
    let record: u64 = kani::any();

    let open = if !open {
        if !cap.admits_chunk(record) {
            kani::cover!(record < 1_000, "there is no room for another chunk");
            return;
        }
        cap.open_chunk();
        cap.hold(record);
        kani::cover!(
            cap.chunks() == MAX_CHUNKS as u64,
            "the last chunk is opened"
        );
        true
    } else if kani::any() {
        if !cap.admits(record) {
            kani::cover!(record < 1_000, "there is no room for another record");
            return;
        }
        cap.hold(record);
        kani::cover!(record > 1 << 20, "a large record is taken");
        true
    } else {
        // The packer hands over what it held, after what ends the chunk or without it.
        let closes: bool = kani::any();
        if closes {
            let closing: u64 = kani::any();
            kani::assume(closing <= CLOSING_BYTES);
            cap.hold(closing);
        }
        let written: u64 = kani::any();
        kani::assume(written <= cap.most_written());
        cap.settle(written);
        kani::cover!(closes, "a chunk ends");
        kani::cover!(!closes, "the packer is flushed");
        !closes
    };
    assert!(cap.holds_its_bounds(open, most));
}
