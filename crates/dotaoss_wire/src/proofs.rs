#![cfg(kani)]
//! Kani bounded model-checking proofs for `dotaoss_wire` (W1–W9, W12, W13).
//!
//! Lives under `#[cfg(test)]` with inner `#![cfg(kani)]`, so `rules_source.rs`
//! excludes it from `BUILD_ID` and standard builds/tests remain unaffected.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use dotaoss_proto::{
    CodecError, FrameReader, LEN_PREFIX, MAX_CLIENT_PAYLOAD_LEN, MAX_PAYLOAD_LEN,
    MAX_UNPACKED_PART_LEN, ServerMsg, Team, Tick,
};

use crate::frame::{Decoder, FrameError, length as frame_length, payload as frame_payload};
use crate::inbox::{Entry, EntryStore, InboxCore, InboxOverflow, InboxPayload, MAX_INBOX_BYTES};
use crate::server::{
    Allowance, AtomicBucketPermit, AtomicBuckets, BURST, Deflater, Group, Groups, HandshakePool,
    MAX_PER_IPV4, MAX_PER_IPV6_48, MAX_PER_IPV6_64, PeerGate, PlacesTable, Refused, ReservedGroups,
    Standing, UnknownStanding, groups, source,
};
use crate::unpack::inflate::{Inflater, Status, Step};
use crate::{MonoTime, Unpacker};

/// Where the statics that proofs write to start. Kani 0.68 may keep a static and a constant of the
/// same bytes as one: a write to a static that starts at zero can change what `Vec::new` takes for
/// its capacity. No constant has this value, and no two statics start alike, so that they cannot be
/// kept as one either.
const UNSHARED: usize = 0x5ca1_ab1e_0dd5_eed5;

// ---------------------------------------------------------------------------
// W1: frame_length_limit (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn frame_length_limit() {
    let prefix: [u8; LEN_PREFIX] = kani::any();
    let raw = u32::from_le_bytes(prefix) as usize;

    match frame_length::<MAX_CLIENT_PAYLOAD_LEN>(&prefix) {
        Ok(end) => {
            assert!(raw <= MAX_CLIENT_PAYLOAD_LEN);
            assert_eq!(end, LEN_PREFIX + raw);
            kani::cover!(true, "client frame length accepted");
        }
        Err(FrameError::Oversized { len }) => {
            assert!(raw > MAX_CLIENT_PAYLOAD_LEN);
            assert_eq!(len, raw);
            kani::cover!(true, "client frame length rejected");
        }
        Err(FrameError::Unframed) => unreachable!("length never returns Unframed"),
    }

    match frame_length::<MAX_PAYLOAD_LEN>(&prefix) {
        Ok(end) => {
            assert!(raw <= MAX_PAYLOAD_LEN);
            assert_eq!(end, LEN_PREFIX + raw);
        }
        Err(FrameError::Oversized { len }) => {
            assert!(raw > MAX_PAYLOAD_LEN);
            assert_eq!(len, raw);
        }
        Err(FrameError::Unframed) => unreachable!("length never returns Unframed"),
    }

    assert_eq!(
        frame_length::<0>(&prefix).is_ok(),
        raw == 0,
        "zero-limit frame accepts only zero-length payload"
    );

    let buf: [u8; 12] = kani::any();
    let n: usize = kani::any();
    kani::assume(n <= buf.len());
    match frame_payload::<MAX_CLIENT_PAYLOAD_LEN>(&buf[..n]) {
        Ok(body) => {
            assert!(n >= LEN_PREFIX);
            let declared = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
            assert!(declared <= MAX_CLIENT_PAYLOAD_LEN);
            assert_eq!(LEN_PREFIX + declared, n);
            assert_eq!(body.len(), declared);
            let idx: usize = kani::any();
            if idx < body.len() {
                assert_eq!(body[idx], buf[LEN_PREFIX + idx]);
            }
            kani::cover!(true, "frame::payload Ok reachable");
        }
        Err(FrameError::Oversized { len }) => {
            assert!(n >= LEN_PREFIX);
            assert!(len > MAX_CLIENT_PAYLOAD_LEN);
            kani::cover!(true, "frame::payload Oversized reachable");
        }
        Err(FrameError::Unframed) => {
            if n >= LEN_PREFIX {
                let declared = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
                assert!(declared <= MAX_CLIENT_PAYLOAD_LEN);
                assert_ne!(LEN_PREFIX + declared, n);
            }
            kani::cover!(true, "frame::payload Unframed reachable");
        }
    }
}

// ---------------------------------------------------------------------------
// W2: frame_decoder_chunks (ext)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(16)]
fn frame_decoder_chunks() {
    const LIMIT: usize = MAX_CLIENT_PAYLOAD_LEN;
    let wire: [u8; 24] = kani::any();
    let c1: usize = kani::any();
    let c2: usize = kani::any();
    kani::assume(c1 <= 12 && c2 <= 12);

    let mut decoder = Decoder::<LIMIT>::default();
    let mut total_fed = 0usize;
    let mut frame_start = 0usize;

    for chunk_len in [c1, c2] {
        let mut slice = &wire[total_fed..total_fed + chunk_len];
        let before = slice.len();
        match decoder.next(&mut slice) {
            Ok(Some(frame)) => {
                let consumed = before - slice.len();
                total_fed += consumed;
                assert!(frame.len() >= LEN_PREFIX);
                assert!(frame.len() <= LEN_PREFIX + LIMIT);
                let declared = u32::from_le_bytes([
                    wire[frame_start],
                    wire[frame_start + 1],
                    wire[frame_start + 2],
                    wire[frame_start + 3],
                ]) as usize;
                assert!(declared <= LIMIT);
                assert_eq!(frame.len(), LEN_PREFIX + declared);
                assert_eq!(total_fed - frame_start, frame.len());
                assert_eq!(decoder.kani_buffered_len(), 0);
                let idx: usize = kani::any();
                if idx < frame.len() {
                    assert_eq!(frame[idx], wire[frame_start + idx]);
                }
                frame_start = total_fed;
                kani::cover!(true, "Decoder::next yielded complete frame");
            }
            Ok(None) => {
                let consumed = before - slice.len();
                total_fed += consumed;
                assert!(slice.is_empty());
                assert!(decoder.kani_buffered_len() <= LEN_PREFIX + LIMIT);
                assert_eq!(decoder.kani_buffered_len(), total_fed - frame_start);
                if total_fed - frame_start >= LEN_PREFIX {
                    let declared = u32::from_le_bytes([
                        wire[frame_start],
                        wire[frame_start + 1],
                        wire[frame_start + 2],
                        wire[frame_start + 3],
                    ]) as usize;
                    assert!(declared <= LIMIT);
                    assert!(total_fed - frame_start < LEN_PREFIX + declared);
                    kani::cover!(true, "Decoder::next buffered partial frame");
                }
            }
            Err(FrameError::Oversized { len }) => {
                assert!(len > LIMIT);
                assert!(decoder.kani_buffered_len() <= LEN_PREFIX + LIMIT);
                kani::cover!(true, "Decoder::next refused oversized header");
                return;
            }
            Err(FrameError::Unframed) => unreachable!("Decoder::next never returns Unframed"),
        }
    }
}

// ---------------------------------------------------------------------------
// W3: unpacker_bomb_bound (ext, -Z stubbing)
// ---------------------------------------------------------------------------
/// Calls of the inflater's model, and all the bytes a part unpacked to by its word, counted apart
/// from the unpacker's own count.
static INFLATE_CALLS: AtomicUsize = AtomicUsize::new(UNSHARED);
static INFLATED: AtomicUsize = AtomicUsize::new(UNSHARED + 1);
static SAW_ZERO_CONSUMED_WRITE: AtomicUsize = AtomicUsize::new(UNSHARED + 2);
static SAW_EMPTY_INPUT_FULL_OUT: AtomicUsize = AtomicUsize::new(UNSHARED + 3);

#[allow(dead_code, reason = "Kani stub referenced via #[kani::stub]")]
fn stub_frame_next_message_none<T>(_reader: &mut FrameReader) -> Result<Option<T>, CodecError> {
    // Assumes FrameReader yields no complete message yet (incomplete-frame buffering path);
    // FrameReader framing bounds are checked separately by P4/P5, while `Err(_)` from
    // `next_message` propagates directly via `?` on line 1 of the loop.
    Ok(None)
}

#[allow(dead_code, reason = "Kani stub referenced via #[kani::stub]")]
fn stub_frame_next_message_msg<T: 'static>(
    _reader: &mut FrameReader,
) -> Result<Option<T>, CodecError> {
    // Models the two decoded outcomes Unpacker branches on (plain Ping vs disallowed nested
    // ServerMsg::Compressed) without expanding ServerMsg's 21-variant drop glue. Assumes
    // FrameReader::next_message does not panic; `Err(_)` propagates directly via `?`.
    let msg = if kani::any::<bool>() {
        ServerMsg::Ping
    } else {
        ServerMsg::Compressed(Vec::new())
    };
    let mut out: Option<T> = None;
    if let Some(slot) = (&mut out as &mut dyn std::any::Any).downcast_mut::<Option<ServerMsg>>() {
        std::mem::forget(std::mem::replace(slot, Some(msg)));
    }
    out.map(Some).ok_or(CodecError::Malformed)
}

#[allow(dead_code, reason = "Kani stub referenced via #[kani::stub]")]
fn stub_inflate(_inflater: &mut Inflater, input: &[u8], output: &mut [u8]) -> Step {
    // Any step `Inflater::inflate` may report: it reads and writes no more than it was given, is
    // `Full` only with the output full, and `Flushed` only with the input used up. The tests of
    // `inflate.rs` hold the decoder to the same, damaged streams included.
    let status = match kani::any::<u8>() % 3 {
        0 => Status::Full,
        1 => Status::Flushed,
        _ => Status::Broken,
    };
    let consumed: usize = kani::any();
    kani::assume(consumed <= input.len());
    let written: usize = kani::any();
    kani::assume(written <= output.len());
    if status == Status::Full {
        kani::assume(written == output.len());
    }
    if status == Status::Flushed {
        kani::assume(consumed == input.len());
    }

    let inflated = INFLATED.load(Ordering::Relaxed) + written;
    INFLATED.store(inflated, Ordering::Relaxed);
    if INFLATE_CALLS.fetch_add(1, Ordering::Relaxed) >= 1 {
        // The proof takes two steps (unwind(3)): a third one would only repeat the second, from
        // another count within the bound.
        kani::assume(status != Status::Full || inflated > MAX_UNPACKED_PART_LEN);
    }
    if consumed == 0 && written > 0 {
        SAW_ZERO_CONSUMED_WRITE.store(1, Ordering::Relaxed);
    }
    if input.is_empty() && !output.is_empty() && written == output.len() {
        SAW_EMPTY_INPUT_FULL_OUT.store(1, Ordering::Relaxed);
    }
    Step {
        consumed,
        written,
        status,
    }
}

#[kani::proof]
#[kani::unwind(3)]
#[kani::stub(Inflater::inflate, stub_inflate)]
#[kani::stub(FrameReader::next_message, stub_frame_next_message_none)]
fn unpacker_bomb_bound() {
    const STEP_LEN: usize = 2;

    // Whatever the part unpacked to so far, from nothing up to the bound itself.
    let init_unpacked: usize = kani::any();
    kani::assume(init_unpacked <= MAX_UNPACKED_PART_LEN);
    INFLATE_CALLS.store(0, Ordering::Relaxed);
    INFLATED.store(init_unpacked, Ordering::Relaxed);
    SAW_ZERO_CONSUMED_WRITE.store(0, Ordering::Relaxed);
    SAW_EMPTY_INPUT_FULL_OUT.store(0, Ordering::Relaxed);

    let mut unpacker = Unpacker::kani_from_parts(vec![0xA5u8; 1], STEP_LEN, init_unpacked);
    let outcome = unpacker.next_message();
    let unpacked = unpacker.kani_unpacked();
    assert_eq!(unpacked, INFLATED.load(Ordering::Relaxed));
    match outcome {
        Ok(Some(_)) => unreachable!("stub_frame_next_message_none never yields Some"),
        Ok(None) => {
            assert!(unpacked <= MAX_UNPACKED_PART_LEN);
            assert!(unpacked > 0);
            assert!(unpacker.kani_part_done());
            assert_eq!(unpacker.kani_buffered_len(), unpacked - init_unpacked);
            kani::cover!(true, "Unpacker drained part cleanly");
            kani::cover!(
                SAW_ZERO_CONSUMED_WRITE.load(Ordering::Relaxed) == 1,
                "Unpacker handled 0-consumed output write cleanly"
            );
            kani::cover!(
                SAW_EMPTY_INPUT_FULL_OUT.load(Ordering::Relaxed) == 1,
                "Unpacker handled empty-input full-buffer flush cleanly"
            );
        }
        Err(CodecError::Unpacked { len }) => {
            assert!(len > MAX_UNPACKED_PART_LEN);
            assert!(len <= MAX_UNPACKED_PART_LEN + STEP_LEN);
            assert_eq!(len, unpacked);
            kani::cover!(true, "Unpacker refused decompression bomb");
        }
        Err(CodecError::Malformed | CodecError::TooLarge { .. }) => {
            assert!(unpacked <= MAX_UNPACKED_PART_LEN);
            kani::cover!(true, "Unpacker rejected malformed or oversized stream");
        }
    }
}

#[kani::proof]
#[kani::unwind(2)]
#[kani::stub(Inflater::inflate, stub_inflate)]
#[kani::stub(FrameReader::next_message, stub_frame_next_message_msg)]
fn unpacker_plain_and_nested() {
    INFLATE_CALLS.store(0, Ordering::Relaxed);
    let part = vec![0xA5u8; 1];
    let init_unpacked: usize = kani::any();
    kani::assume(init_unpacked <= MAX_UNPACKED_PART_LEN);

    let mut unpacker = Unpacker::kani_from_parts(part, 2, init_unpacked);
    match unpacker.next_message() {
        Ok(Some(msg)) => {
            assert!(matches!(msg, ServerMsg::Ping));
            assert!(unpacker.kani_unpacked() <= MAX_UNPACKED_PART_LEN);
            std::mem::forget(msg);
            kani::cover!(true, "Unpacker yielded plain Ping within bound");
        }
        Err(CodecError::Malformed) => {
            assert!(unpacker.kani_unpacked() <= MAX_UNPACKED_PART_LEN);
            kani::cover!(true, "Unpacker rejected nested Compressed message");
        }
        other => {
            std::mem::forget(other);
            unreachable!("stub_frame_next_message_msg returns only Ping or Compressed");
        }
    }
}

// ---------------------------------------------------------------------------
// W4: allowance_take (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn allowance_take() {
    let raw_rate: u32 = kani::any();
    kani::assume(raw_rate >= 1);
    let per_sec = NonZeroU32::new(raw_rate).expect("raw_rate >= 1");

    // Symbolic non-decreasing timestamps in [0, 1_030s] (d0 <= 1_000s, d1..d3 <= 10s each).
    let d0: u64 = kani::any();
    let d1: u64 = kani::any();
    let d2: u64 = kani::any();
    let d3: u64 = kani::any();
    kani::assume(d0 <= 1_000_000_000_000);
    kani::assume(d1 <= 10_000_000_000 && d2 <= 10_000_000_000 && d3 <= 10_000_000_000);
    let t0 = MonoTime::ZERO.saturating_add(Duration::from_nanos(d0));
    let t1 = t0.saturating_add(Duration::from_nanos(d1));
    let t2 = t1.saturating_add(Duration::from_nanos(d2));
    let t3 = t2.saturating_add(Duration::from_nanos(d3));

    // 1. Zero-tick window bound (fresh or pre-used starting state): with no tick credits,
    //    total grants in [t0, t3] cannot exceed floor((BURST + (t3 - t0)) / spacing).
    let sent = Arc::new(AtomicU32::new(0));
    let mut allowance = Allowance::new(per_sec, Arc::clone(&sent), t0);
    let pre_takes: u8 = kani::any();
    kani::assume(pre_takes <= 2);
    let mut grants = 0u64;
    if pre_takes >= 1 && allowance.take(t0) {
        grants += 1;
    }
    if pre_takes >= 2 && allowance.take(t0) {
        grants += 1;
    }
    for t in [t0, t1, t2, t3] {
        if allowance.take(t) {
            grants += 1;
        }
    }
    let spacing = Duration::from_secs(1)
        .checked_div(raw_rate)
        .unwrap_or(Duration::ZERO);
    let window_ns = u128::from(d1) + u128::from(d2) + u128::from(d3);
    let spacing_ns = spacing.as_nanos();
    let budget_ns = BURST.as_nanos() + window_ns;
    assert!(u128::from(grants) * spacing_ns <= budget_ns);

    // At 1 msg/sec (spacing = 1s, BURST = 2s), two instantaneous calls exhaust burst and
    // subsequent calls at t0 refuse until tick credits arrive.
    let init_sent: u32 = kani::any();
    let tick_delta: u32 = kani::any();
    let sent_credit = Arc::new(AtomicU32::new(init_sent));
    let mut credited = Allowance::new(
        NonZeroU32::new(1).expect("nonzero"),
        Arc::clone(&sent_credit),
        t0,
    );
    assert!(credited.take(t0));
    assert!(credited.take(t0));
    assert!(!credited.take(t0));
    // Delivering tick_delta > 0 (including across u32::MAX wraparound) unlocks a grant at t0.
    sent_credit.store(init_sent.wrapping_add(tick_delta), Ordering::Relaxed);
    let granted_by_tick = credited.take(t0);
    assert_eq!(granted_by_tick, tick_delta > 0);

    // Extreme MonoTime saturation safety for arbitrary rate.
    let sent_extreme = Arc::new(AtomicU32::new(init_sent));
    let mut extreme = Allowance::new(per_sec, Arc::clone(&sent_extreme), t0);
    let _ = extreme.take(t0);
    sent_extreme.store(init_sent.wrapping_add(tick_delta), Ordering::Relaxed);
    let _ = extreme.take(MonoTime::ZERO.saturating_add(Duration::MAX));

    kani::cover!(grants >= 4, "4+ grants within window reachable");
    kani::cover!(grants < 4, "rate-limited refusal reachable");
    kani::cover!(
        granted_by_tick && init_sent == u32::MAX,
        "tick credit unlocked grant across u32 wraparound at exhausted burst"
    );
}

// ---------------------------------------------------------------------------
// W5: groups_shape (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn groups_shape() {
    let ip = if kani::any::<bool>() {
        IpAddr::V4(Ipv4Addr::from_bits(kani::any()))
    } else {
        let bits: u128 = if kani::any::<bool>() {
            // Explicitly force IPv4-mapped ::ffff:a.b.c.d branch reachable alongside full u128.
            0x0000_0000_0000_0000_0000_ffff_0000_0000u128 | u128::from(kani::any::<u32>())
        } else {
            kani::any()
        };
        IpAddr::V6(Ipv6Addr::from_bits(bits))
    };

    let g = groups(ip);
    assert_eq!(source(ip), g.narrow.0);
    assert!(g.contains(g.narrow.0));

    let is_v4_or_mapped = match ip {
        IpAddr::V4(_) => true,
        IpAddr::V6(v6) => v6.to_ipv4_mapped().is_some(),
    };

    if is_v4_or_mapped {
        assert!(g.wide.is_none());
        assert_eq!(g.narrow.1, MAX_PER_IPV4);
        assert_eq!(g.narrow.0.kani_bits(), 32);
        assert!(matches!(g.narrow.0.kani_prefix(), IpAddr::V4(_)));
        assert_eq!(g.keys().len(), 1);
        assert_eq!(g.iter().count(), 1);
        kani::cover!(matches!(ip, IpAddr::V4(_)), "IPv4 group shape reachable");
        kani::cover!(
            matches!(ip, IpAddr::V6(_)),
            "IPv4-mapped IPv6 collapsed to IPv4 reachable"
        );
    } else {
        let (wide_group, wide_bound) = g.wide.expect("native IPv6 must carry /48 wide group");
        assert_eq!(g.narrow.1, MAX_PER_IPV6_64);
        assert_eq!(wide_bound, MAX_PER_IPV6_48);
        assert_eq!(g.narrow.0.kani_bits(), 64);
        assert_eq!(wide_group.kani_bits(), 48);
        assert!(g.contains(wide_group));
        assert_eq!(g.keys().len(), 2);
        assert_eq!(g.iter().count(), 2);

        let IpAddr::V6(narrow_v6) = g.narrow.0.kani_prefix() else {
            unreachable!("native IPv6 narrow prefix must be V6");
        };
        let IpAddr::V6(wide_v6) = wide_group.kani_prefix() else {
            unreachable!("native IPv6 wide prefix must be V6");
        };
        let IpAddr::V6(orig_v6) = ip else {
            unreachable!("must be V6");
        };
        assert_eq!(narrow_v6.to_bits() & ((1u128 << 64) - 1), 0);
        assert_eq!(wide_v6.to_bits() & ((1u128 << 80) - 1), 0);
        assert_eq!(narrow_v6.to_bits() >> 64, orig_v6.to_bits() >> 64);
        assert_eq!(wide_v6.to_bits() >> 80, narrow_v6.to_bits() >> 80);
        kani::cover!(true, "native IPv6 dual /64 + /48 shape reachable");
    }
}

// ---------------------------------------------------------------------------
// W6: places_balance (ext)
// ---------------------------------------------------------------------------
fn bounded_groups(ip: IpAddr, narrow_bound: usize, wide_bound: usize) -> Groups {
    let base = groups(ip);
    Groups {
        narrow: (base.narrow.0, narrow_bound),
        wide: base.wide.map(|(w, _)| (w, wide_bound)),
    }
}

fn any_group_at_bound(groups: &Groups, count_of: impl Fn(&Group) -> usize) -> bool {
    let at_bound = |(group, bound): (Group, usize)| count_of(&group) >= bound;
    at_bound(groups.narrow) || groups.wide.is_some_and(at_bound)
}

fn count_held_group(held: &[Option<ReservedGroups>], group: &Group) -> usize {
    let mut count = 0usize;
    for slot in held {
        if let Some(token) = slot
            && (token.narrow() == *group || token.wide().is_some_and(|w| w == *group))
        {
            count += 1;
        }
    }
    count
}

#[kani::proof]
#[kani::unwind(6)]
fn places_balance() {
    // 3 IPs spanning IPv4, native IPv6 (/64 + /48), and a second IPv6 sharing the same /48,
    // driven with tight per-group bounds 1..=2 so the actual `count >= most` refusal fires
    // while the table still has free slots.
    let v4_ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    let v6_a = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 0, 0, 0, 0, 1));
    let v6_b = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 1, 0, 0, 0, 1));
    let narrow_bound: usize = if kani::any::<bool>() { 1 } else { 2 };
    let wide_bound: usize = 2;
    let pool = [
        bounded_groups(v4_ip, narrow_bound, wide_bound),
        bounded_groups(v6_a, narrow_bound, wide_bound),
        bounded_groups(v6_b, narrow_bound, wide_bound),
    ];
    let distinct_groups = [
        pool[0].narrow.0,
        pool[1].narrow.0,
        pool[2].narrow.0,
        pool[1].wide.expect("v6_a has /48").0,
    ];
    let group_bounds = [narrow_bound, narrow_bound, narrow_bound, wide_bound];

    let mut places = PlacesTable::<4>::default();
    let mut held: [Option<ReservedGroups>; 4] = [None, None, None, None];

    for step in 0..4 {
        if step == 0 || kani::any::<bool>() {
            let pick: usize = kani::any();
            kani::assume(pick < pool.len());
            let had_room = places.kani_entry_count() < 4;
            if let Some(token) = places.try_take_groups(pool[pick]) {
                held[step] = Some(token);
                kani::cover!(true, "Places::try_take_groups succeeded");
            } else {
                // The table has a slot for every group, so only a group at its bound refuses.
                let count_of = |group: &Group| usize::from(places.kani_count_of(group));
                assert!(any_group_at_bound(&pool[pick], count_of));
                kani::cover!(
                    had_room,
                    "Places::try_take_groups refused at per-group bound"
                );
            }
        } else {
            let rel: usize = kani::any();
            kani::assume(rel < step);
            if let Some(token) = held[rel].take() {
                places.release(token);
                kani::cover!(true, "Places::release decremented cleanly");
            }
        }

        // Exact bookkeeping invariant: every group's stored count equals the number of live
        // reservations covering that group, never exceeds its bound, and entry_count matches
        // the exact count of non-zero groups.
        let mut nonzero = 0usize;
        for idx in 0..distinct_groups.len() {
            let g = distinct_groups[idx];
            let expected = count_held_group(&held, &g);
            let actual = usize::from(places.kani_count_of(&g));
            assert_eq!(actual, expected);
            assert!(actual <= group_bounds[idx]);
            if expected > 0 {
                nonzero += 1;
            }
        }
        assert_eq!(places.kani_entry_count(), nonzero);
    }

    // Releasing every held reservation restores every count and entry_count to 0.
    for slot in &mut held {
        if let Some(token) = slot.take() {
            places.release(token);
        }
    }
    assert_eq!(places.kani_entry_count(), 0);

    // Table-capacity refusal: a 1-slot table cannot admit a 2-group IPv6 address.
    let mut tiny = PlacesTable::<1>::default();
    assert!(tiny.try_take_groups(pool[1]).is_none());
    assert_eq!(tiny.kani_entry_count(), 0);
}

// ---------------------------------------------------------------------------
// W7: handshake_table (ext)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(6)]
fn handshake_table() {
    // Drive HandshakePool::<2, 4> through reserve_groups. A second handshake from one IPv4 address
    // or /64 meets the narrow bound while active_count < 2. The two /64s share a /48 where v6_b
    // tolerates no other handshake, so with v6_a there it meets the wide bound alone; v6_a
    // tolerates one, so it can come third at active_count == 2 and evict.
    let v4_ip = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
    let v6_a = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 0, 0, 0, 0, 1));
    let v6_b = IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 1, 1, 0, 0, 0, 1));
    let pool = [
        bounded_groups(v4_ip, 1, 1),
        bounded_groups(v6_a, 1, 2),
        bounded_groups(v6_b, 1, 1),
    ];
    let shared_48 = pool[1].wide.expect("v6_a has /48").0;
    assert!(pool[2].contains(shared_48));
    let distinct_groups = [
        pool[0].narrow.0,
        pool[1].narrow.0,
        pool[2].narrow.0,
        shared_48,
    ];
    let group_bounds = [1usize, 1usize, 1usize, 2usize];

    let mut table = HandshakePool::<2, 4>::default();
    let mut ids: [Option<u64>; 4] = [None; 4];

    for step in 0..4 {
        if step == 0 || kani::any::<bool>() {
            let pick: usize = kani::any();
            kani::assume(pick < pool.len());
            let before_active = table.kani_active_count();
            let narrow_free = table.kani_group_count(&pool[pick].narrow.0) == 0;
            let refusal_due = any_group_at_bound(&pool[pick], |group| {
                usize::from(table.kani_group_count(group))
            });
            if let Some(id) = table.kani_reserve_groups(pool[pick]) {
                assert!(!refusal_due);
                ids[step] = Some(id);
                kani::cover!(before_active < 2, "reserve_groups succeeded into free slot");
                kani::cover!(
                    before_active == 2,
                    "reserve_groups succeeded via full-table eviction"
                );
            } else {
                assert!(refusal_due);
                kani::cover!(
                    before_active < 2,
                    "reserve_groups refused at per-group bound"
                );
                kani::cover!(narrow_free, "reserve_groups refused at the /48 bound alone");
            }
        } else {
            let rel: usize = kani::any();
            kani::assume(rel < step);
            if let Some(id) = ids[rel].take() {
                table.kani_release(id);
                assert!(!table.kani_contains_id(id));
                kani::cover!(true, "HandshakePool::release removed entry");
            }
        }

        // Exact bookkeeping invariant: by_group counts equal active entries in each group,
        // never exceed the group's configured bound, and zero stale rows remain in by_group.
        let mut nonzero = 0usize;
        for idx in 0..distinct_groups.len() {
            let g = distinct_groups[idx];
            let actual = usize::from(table.kani_group_count(&g));
            let active = table.kani_active_group_count(&g);
            assert_eq!(actual, active);
            assert!(actual <= group_bounds[idx]);
            if active > 0 {
                nonzero += 1;
            }
        }
        assert_eq!(table.kani_by_group_entry_count(), nonzero);
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn handshake_eviction_order() {
    // Eviction priority: with 2 entries from group A (older id0, newer id1) and 1 from
    // group B (id2), evict_for(newcomer C) MUST evict id0 (busiest other group, oldest id),
    // never newer id1 or less-busy id2; and evict_for(A) refuses self-eviction when only A holds.
    let mut evict_tbl = HandshakePool::<3, 4>::default();
    let a: u8 = kani::any();
    let b: u8 = kani::any();
    let c: u8 = kani::any();
    kani::assume(a != b && b != c && a != c);
    let ip_a = IpAddr::V4(Ipv4Addr::new(192, 0, 2, a));
    let ip_b = IpAddr::V4(Ipv4Addr::new(192, 0, 2, b));
    let ip_c = IpAddr::V4(Ipv4Addr::new(192, 0, 2, c));
    let id_a0 = evict_tbl.kani_reserve(ip_a).expect("a0");
    let id_a1 = evict_tbl.kani_reserve(ip_a).expect("a1");
    let id_b0 = evict_tbl.kani_reserve(ip_b).expect("b0");

    if kani::any::<bool>() {
        assert!(evict_tbl.kani_evict_for(source(ip_c)));
        assert!(
            !evict_tbl.kani_contains_id(id_a0),
            "oldest of busiest group evicted"
        );
        assert!(
            evict_tbl.kani_contains_id(id_a1),
            "newer entry of A preserved"
        );
        assert!(
            evict_tbl.kani_contains_id(id_b0),
            "less-busy group B preserved"
        );
        assert_eq!(evict_tbl.kani_group_count(&source(ip_a)), 1);
        assert_eq!(evict_tbl.kani_active_count(), 2);
        kani::cover!(true, "evict_for chose oldest entry of busiest other group");
    } else {
        evict_tbl.kani_release(id_b0);
        assert!(!evict_tbl.kani_evict_for(source(ip_a)));
        assert_eq!(evict_tbl.kani_active_count(), 2);
        assert!(evict_tbl.kani_contains_id(id_a0));
        assert!(evict_tbl.kani_contains_id(id_a1));
        kani::cover!(true, "evict_for refused self-eviction");
    }
}

// ---------------------------------------------------------------------------
// W8: standing_fail_closed (gate)
// ---------------------------------------------------------------------------
#[allow(dead_code, reason = "Kani stub referenced via #[kani::stub]")]
fn stub_log_unknown_standing(_invalid: u8) {}

#[kani::proof]
#[kani::stub(crate::server::log_unknown_standing, stub_log_unknown_standing)]
fn standing_fail_closed() {
    let raw: u8 = kani::any();
    match Standing::try_from(raw) {
        Ok(standing) => {
            assert!(raw <= 2);
            assert_eq!(standing as u8, raw);
            assert_eq!(Standing::kani_from_u8(raw), standing);
            kani::cover!(standing == Standing::Seated, "Seated round-trips");
        }
        Err(UnknownStanding(got)) => {
            assert!(raw > 2);
            assert_eq!(got, raw);
            assert_eq!(Standing::kani_from_u8(raw), Standing::Handshake);
            kani::cover!(true, "unknown discriminant fails closed to Handshake");
        }
    }
}

// ---------------------------------------------------------------------------
// W9: inbound_counters (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(5)]
#[kani::stub(crate::server::log_unknown_standing, stub_log_unknown_standing)]
fn inbound_counters() {
    // Drives the production PeerGate state machine (try_reserve, greet, seat, close,
    // release_peer, Standing::from_u8, reserve, checked_decrement) with tight const caps
    // (UNSEATED=1, SEATED=1, PER_PEER=2) so every cap refusal genuinely triggers in <= 4 ops.
    const UNSEATED_CAP: usize = 1;
    const SEATED_CAP: usize = 1;
    const PER_PEER_CAP: usize = 2;

    let buckets = AtomicBuckets::<UNSEATED_CAP, SEATED_CAP>::new();
    let peers = [
        PeerGate::<&AtomicBuckets<UNSEATED_CAP, SEATED_CAP>, PER_PEER_CAP>::new(&buckets),
        PeerGate::<&AtomicBuckets<UNSEATED_CAP, SEATED_CAP>, PER_PEER_CAP>::new(&buckets),
    ];
    let mut held: [Option<(
        usize,
        Standing,
        Option<AtomicBucketPermit<'_, UNSEATED_CAP, SEATED_CAP>>,
    )>; 4] = [None, None, None, None];
    let mut handshake_spent = [false; 2];

    for step in 0..4 {
        let peer: usize = if kani::any::<bool>() { 0 } else { 1 };
        let standing_before = peers[peer].standing();
        let closed_before = peers[peer].is_closed();
        match kani::any::<u8>() % 5 {
            0 => {
                // Greeting promotes a handshake and never demotes a seat.
                let greeted = peers[peer].greet();
                assert_eq!(greeted, standing_before == Standing::Handshake);
                let standing = if greeted {
                    Standing::Unseated
                } else {
                    standing_before
                };
                assert_eq!(peers[peer].standing(), standing);
                kani::cover!(standing_before == Standing::Seated, "seated peer greeted");
            }
            1 => {
                peers[peer].seat();
                assert_eq!(peers[peer].standing(), Standing::Seated);
            }
            2 => {
                assert_eq!(peers[peer].close(), !closed_before);
                assert!(peers[peer].is_closed());
            }
            3 => {
                match peers[peer].try_reserve() {
                    Ok((charged, permit)) => {
                        assert!(!closed_before, "a closed peer reserves nothing");
                        assert_eq!(charged, standing_before);
                        handshake_spent[peer] |= charged == Standing::Handshake;
                        held[step] = Some((peer, charged, permit));
                        kani::cover!(charged == Standing::Handshake, "handshake slot reserved");
                        kani::cover!(charged == Standing::Unseated, "unseated slot reserved");
                        kani::cover!(charged == Standing::Seated, "seated slot reserved");
                    }
                    Err(Refused::PeerBacklog) => {
                        assert_eq!(peers[peer].kani_queued(), PER_PEER_CAP);
                        kani::cover!(true, "PeerBacklog refusal at PER_PEER_CAP reachable");
                    }
                    Err(Refused::TimedOut) => {
                        // Only a spent handshake slot or a full bucket makes an open peer wait.
                        assert!(match standing_before {
                            Standing::Handshake => handshake_spent[peer],
                            Standing::Unseated => buckets.unseated() == UNSEATED_CAP,
                            Standing::Seated => buckets.seated() == SEATED_CAP,
                        });
                        kani::cover!(
                            standing_before == Standing::Handshake,
                            "second Handshake message refused"
                        );
                        kani::cover!(
                            standing_before == Standing::Unseated
                                && buckets.unseated() == UNSEATED_CAP,
                            "Unseated bucket cap refusal reachable"
                        );
                        kani::cover!(
                            standing_before == Standing::Seated && buckets.seated() == SEATED_CAP,
                            "Seated bucket cap refusal reachable"
                        );
                    }
                    Err(Refused::Closed) => {
                        assert!(closed_before);
                        kani::cover!(true, "Closed refusal reachable");
                    }
                }
            }
            _ => {
                let rel: usize = kani::any();
                kani::assume(rel < step);
                if let Some((p, _charged, permit)) = held[rel].take() {
                    drop(permit);
                    peers[p].release_peer();
                    kani::cover!(true, "reservation released without underflow");
                }
            }
        }

        // Exact bookkeeping invariant: every counter matches the exact count of held
        // reservations and never exceeds its configured cap.
        let mut active_p0 = 0usize;
        let mut active_p1 = 0usize;
        let mut active_unseated = 0usize;
        let mut active_seated = 0usize;
        for slot in &held {
            if let Some((p, charged, _)) = slot {
                if *p == 0 {
                    active_p0 += 1;
                } else {
                    active_p1 += 1;
                }
                match charged {
                    Standing::Handshake => {}
                    Standing::Unseated => active_unseated += 1,
                    Standing::Seated => active_seated += 1,
                }
            }
        }
        assert_eq!(peers[0].kani_queued(), active_p0);
        assert_eq!(peers[1].kani_queued(), active_p1);
        assert_eq!(buckets.unseated(), active_unseated);
        assert_eq!(buckets.seated(), active_seated);
        assert!(active_p0 <= PER_PEER_CAP);
        assert!(active_p1 <= PER_PEER_CAP);
        assert!(active_unseated <= UNSEATED_CAP);
        assert!(active_seated <= SEATED_CAP);
    }

    // Drain every remaining reservation: must return all counters to 0 with zero underflow.
    for slot in &mut held {
        if let Some((p, _charged, permit)) = slot.take() {
            drop(permit);
            peers[p].release_peer();
        }
    }
    assert_eq!(buckets.unseated(), 0);
    assert_eq!(buckets.seated(), 0);
    assert_eq!(peers[0].kani_queued(), 0);
    assert_eq!(peers[1].kani_queued(), 0);
}

// ---------------------------------------------------------------------------
// W12: deflate_part_bounds (ext, -Z stubbing)
// ---------------------------------------------------------------------------
/// The frames the packer's model was given, and whether it made a part that is too large.
static PACKED_FRAMES: AtomicUsize = AtomicUsize::new(UNSHARED + 4);
static SAW_OVERSIZED_PART: AtomicUsize = AtomicUsize::new(UNSHARED + 5);

/// What `Packer::pack` may give for a frame: a part of a few bytes or one too large to be framed,
/// whatever they are. It cannot fail, and takes one whole frame at a time.
pub(crate) fn packer_model(frame: &[u8]) -> Vec<u8> {
    let prefix = frame
        .first_chunk::<LEN_PREFIX>()
        .expect("the packer is given whole frames");
    let end = frame_length::<MAX_PAYLOAD_LEN>(prefix).expect("the packer is given bounded frames");
    assert_eq!(end, frame.len(), "the packer is given one frame at a time");
    PACKED_FRAMES.fetch_add(1, Ordering::Relaxed);

    if kani::any::<bool>() {
        SAW_OVERSIZED_PART.store(1, Ordering::Relaxed);
        return vec![0; MAX_PAYLOAD_LEN];
    }
    let bytes: [u8; MODEL_PART_LEN] = kani::any();
    let mut part = bytes.to_vec();
    part.truncate(kani::any());
    part
}

/// The longest part the packer's model makes that fits a frame.
const MODEL_PART_LEN: usize = 4;

#[allow(dead_code, reason = "Kani stub referenced via #[kani::stub]")]
fn stub_encode_frame<T: 'static>(msg: &T, out: &mut Vec<u8>) -> Result<(), CodecError> {
    // Models postcard::to_allocvec + length prefix for ServerMsg::Compressed(&[u8]) with
    // payload <= 4 bytes in a single extend_from_slice, avoiding multiple Vec realloc paths
    // inside Deflater::pack. Assumes encode_frame's wire layout for ServerMsg::Compressed
    // (1-byte tag 0x0D + 1-byte varint length for len <= 4 + payload bytes).
    let Some(ServerMsg::Compressed(bytes)) =
        (msg as &dyn std::any::Any).downcast_ref::<ServerMsg>()
    else {
        return Err(CodecError::Malformed);
    };
    let payload_len = bytes.len().saturating_add(2);
    if payload_len > MAX_PAYLOAD_LEN {
        return Err(CodecError::TooLarge { len: payload_len });
    }
    assert!(bytes.len() <= MODEL_PART_LEN);
    let len_u32 =
        u32::try_from(payload_len).map_err(|_| CodecError::TooLarge { len: payload_len })?;
    let mut frame = [0u8; LEN_PREFIX + 2 + MODEL_PART_LEN];
    let len_bytes = len_u32.to_le_bytes();
    frame[0] = len_bytes[0];
    frame[1] = len_bytes[1];
    frame[2] = len_bytes[2];
    frame[3] = len_bytes[3];
    frame[4] = 0x0D;
    frame[5] = bytes.len() as u8;
    let total = LEN_PREFIX + payload_len;
    frame[6..total].copy_from_slice(bytes);
    out.extend_from_slice(&frame[..total]);
    Ok(())
}

#[kani::proof]
#[kani::unwind(4)]
#[kani::stub(
    crate::server::deflate::pack::Packer::pack,
    crate::server::deflate::stub_pack
)]
#[kani::stub(dotaoss_proto::encode_frame, stub_encode_frame)]
fn deflate_part_bounds() {
    PACKED_FRAMES.store(0, Ordering::Relaxed);
    SAW_OVERSIZED_PART.store(0, Ordering::Relaxed);
    let mut deflater = Deflater::new();

    // Build 0, 1, or 2 Ping frames (0/5/10 B) or an arbitrary slice up to 4 B (at most 1 frame).
    let mut plain = [0u8; 10];
    let plain_len: usize;
    let valid_framing = kani::any::<bool>();
    if valid_framing {
        let count: u8 = kani::any();
        kani::assume(count <= 2);
        let ping_frame = [0x01u8, 0x00, 0x00, 0x00, 0x09];
        plain_len = usize::from(count) * ping_frame.len();
        if count >= 1 {
            plain[..5].copy_from_slice(&ping_frame);
        }
        if count == 2 {
            plain[5..10].copy_from_slice(&ping_frame);
        }
    } else {
        let raw: [u8; 4] = kani::any();
        plain_len = kani::any();
        kani::assume(plain_len <= raw.len());
        plain[..plain_len].copy_from_slice(&raw[..plain_len]);
    }
    // Four arbitrary bytes are a frame only as the prefix of an empty payload.
    let empty_payload = plain_len == LEN_PREFIX && plain[0] | plain[1] | plain[2] | plain[3] == 0;
    let framed = valid_framing || plain_len == 0 || empty_payload;

    match deflater.pack(&plain[..plain_len]) {
        Some(packed) => {
            // Every emitted frame in `packed` must be well-framed and <= LEN_PREFIX + MAX_PAYLOAD_LEN.
            let mut cursor = packed.as_slice();
            let mut parts = 0usize;
            while !cursor.is_empty() {
                let prefix = cursor
                    .first_chunk::<LEN_PREFIX>()
                    .expect("packed output must be frame-aligned");
                let end = frame_length::<MAX_PAYLOAD_LEN>(prefix)
                    .expect("each packed Compressed frame must respect MAX_PAYLOAD_LEN");
                assert!(end <= cursor.len());
                assert!(end - LEN_PREFIX <= MAX_PAYLOAD_LEN);
                cursor = &cursor[end..];
                parts += 1;
            }
            assert!(framed);
            assert_eq!(SAW_OVERSIZED_PART.load(Ordering::Relaxed), 0);
            assert_eq!(parts, PACKED_FRAMES.load(Ordering::Relaxed));
            if valid_framing {
                assert_eq!(parts * 5, plain_len);
            }
            if plain_len == 0 {
                assert_eq!(parts, 0);
            }
            kani::cover!(parts >= 1, "Deflater::pack emitted >= 1 compressed part");
            kani::cover!(parts == 2, "Deflater::pack emitted 2 compressed parts");
        }
        None => {
            if framed {
                assert_eq!(SAW_OVERSIZED_PART.load(Ordering::Relaxed), 1);
            }
            kani::cover!(!framed, "Deflater::pack rejected unframed input");
            kani::cover!(
                valid_framing,
                "Deflater::pack rejected an oversized part of framed input"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// W13: inbox_push_bounds (ext)
// ---------------------------------------------------------------------------
static SKIPPED_COSTS: [AtomicUsize; 4] = [
    AtomicUsize::new(UNSHARED),
    AtomicUsize::new(UNSHARED),
    AtomicUsize::new(UNSHARED),
    AtomicUsize::new(UNSHARED),
];

#[derive(Clone, Copy, Default)]
struct KaniSkipped {
    items: [u32; 2],
    len: usize,
}

impl KaniSkipped {
    const fn empty() -> Self {
        Self {
            items: [0; 2],
            len: 0,
        }
    }

    fn as_slice(&self) -> &[u32] {
        &self.items[..self.len]
    }

    fn push(&mut self, value: u32) {
        match self.len {
            0 => {
                self.items[0] = value;
                self.len = 1;
            }
            1 => {
                self.items[1] = value;
                self.len = 2;
            }
            _ => panic!("KaniSkipped mock capacity exceeded"),
        }
    }

    fn drain_prefix(&mut self, count: usize) {
        // Production drops what there is when asked for more, and says that it never is.
        assert!(count <= self.len);
        match count {
            0 => {}
            1 => {
                self.items = [self.items[1], 0];
                self.len = self.len.saturating_sub(1);
            }
            _ => {
                self.items = [0; 2];
                self.len = 0;
            }
        }
    }

    fn extend(&mut self, extra: Self) {
        if extra.len >= 1 {
            self.push(extra.items[0]);
        }
        if extra.len >= 2 {
            self.push(extra.items[1]);
        }
    }
}

enum KaniInboxMsg {
    Ping {
        weight: usize,
    },
    Tick {
        weight: usize,
        tick: Tick,
        viewer: Option<Team>,
        pause: bool,
        has_events: bool,
        skipped: KaniSkipped,
    },
}

impl InboxPayload for KaniInboxMsg {
    type Skipped = u32;
    type SkippedBuf = KaniSkipped;
    type Events = ();

    fn weight(&self) -> usize {
        match *self {
            Self::Ping { weight } | Self::Tick { weight, .. } => weight,
        }
    }

    fn skipped_item_cost(skipped: &Self::Skipped) -> usize {
        SKIPPED_COSTS[(*skipped as usize) & 3].load(Ordering::Relaxed)
    }

    fn tick_meta(&self) -> Option<(Tick, Option<Team>, bool, bool)> {
        match *self {
            Self::Ping { .. } => None,
            Self::Tick {
                tick,
                viewer,
                pause,
                has_events,
                ..
            } => Some((tick, viewer, pause, !has_events)),
        }
    }

    fn skipped_slice(&self) -> &[Self::Skipped] {
        match self {
            Self::Ping { .. } => &[],
            Self::Tick { skipped, .. } => skipped.as_slice(),
        }
    }

    fn take_skipped(&mut self) -> Self::SkippedBuf {
        match self {
            Self::Ping { .. } => KaniSkipped::empty(),
            Self::Tick { skipped, .. } => std::mem::replace(skipped, KaniSkipped::empty()),
        }
    }

    fn set_skipped(&mut self, next: Self::SkippedBuf) {
        if let Self::Tick { skipped, .. } = self {
            *skipped = next;
        }
    }

    fn drain_skipped(&mut self, count: usize) {
        if let Self::Tick { skipped, .. } = self {
            skipped.drain_prefix(count);
        }
    }

    fn into_tick_parts(self) -> Option<(Tick, Self::SkippedBuf, Self::Events)> {
        match self {
            Self::Ping { .. } => None,
            Self::Tick { tick, skipped, .. } => Some((tick, skipped, ())),
        }
    }

    fn make_skipped(tick: Tick, _events: Self::Events) -> Self::Skipped {
        tick.index()
    }

    fn buf_slice(buf: &Self::SkippedBuf) -> &[Self::Skipped] {
        buf.as_slice()
    }

    fn buf_push(buf: &mut Self::SkippedBuf, item: Self::Skipped) {
        buf.push(item);
    }

    fn buf_drain_prefix(buf: &mut Self::SkippedBuf, count: usize) {
        buf.drain_prefix(count);
    }

    fn buf_extend(buf: &mut Self::SkippedBuf, extra: Self::SkippedBuf) {
        buf.extend(extra);
    }
}

fn init_skipped_costs() {
    let c0: usize = kani::any();
    let c1: usize = kani::any();
    let c2: usize = kani::any();
    let c3: usize = kani::any();
    kani::assume((32..=MAX_INBOX_BYTES).contains(&c0));
    kani::assume((32..=MAX_INBOX_BYTES).contains(&c1));
    kani::assume((32..=MAX_INBOX_BYTES).contains(&c2));
    kani::assume((32..=MAX_INBOX_BYTES).contains(&c3));
    SKIPPED_COSTS[0].store(c0, Ordering::Relaxed);
    SKIPPED_COSTS[1].store(c1, Ordering::Relaxed);
    SKIPPED_COSTS[2].store(c2, Ordering::Relaxed);
    SKIPPED_COSTS[3].store(c3, Ordering::Relaxed);
}

struct KaniFlatEntries {
    items: [Entry<KaniInboxMsg>; 3],
    len: usize,
}

impl Default for KaniFlatEntries {
    fn default() -> Self {
        let empty = || Entry::kani_dummy(KaniInboxMsg::Ping { weight: 0 });
        Self {
            items: [empty(), empty(), empty()],
            len: 0,
        }
    }
}

impl EntryStore<KaniInboxMsg> for KaniFlatEntries {
    fn len(&self) -> usize {
        self.len
    }

    fn as_slice(&self) -> &[Entry<KaniInboxMsg>] {
        &self.items[..self.len]
    }

    fn as_mut_slice(&mut self) -> &mut [Entry<KaniInboxMsg>] {
        &mut self.items[..self.len]
    }

    fn push(&mut self, entry: Entry<KaniInboxMsg>) {
        match self.len {
            0 => {
                self.items[0] = entry;
                self.len = 1;
            }
            1 => {
                self.items[1] = entry;
                self.len = 2;
            }
            2 => {
                self.items[2] = entry;
                self.len = 3;
            }
            _ => panic!("KaniFlatEntries mock capacity exceeded"),
        }
    }

    fn remove(&mut self, index: usize) -> Option<Entry<KaniInboxMsg>> {
        if index >= self.len {
            return None;
        }
        let dummy = Entry::kani_dummy(KaniInboxMsg::Ping { weight: 0 });
        let out = std::mem::replace(&mut self.items[index], dummy);
        match index {
            0 => {
                self.items.swap(0, 1);
                self.items.swap(1, 2);
            }
            1 => {
                self.items.swap(1, 2);
            }
            _ => {}
        }
        self.len = self.len.saturating_sub(1);
        Some(out)
    }

    fn drain_messages(&mut self) -> Vec<KaniInboxMsg> {
        self.len = 0;
        Vec::new()
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn inbox_push_bounds() {
    init_skipped_costs();

    // Instantiate InboxCore at tight const limits (MAX_ENTRIES=2, FOLD_AT=2, MAX_SKIPPED=1)
    // so entry-cap refusal, folding, skipped-tick trimming, and byte-cap refusal all trigger.
    const MAX_ENTRIES: usize = 2;
    const FOLD_AT: usize = 2;
    const MAX_SKIPPED: usize = 1;
    let mut inbox =
        InboxCore::<KaniInboxMsg, KaniFlatEntries, MAX_ENTRIES, FOLD_AT, MAX_SKIPPED>::default();

    // Push 1: initial tick (sets first_tick, never folded away).
    let w0: usize = kani::any();
    kani::assume((1..=MAX_INBOX_BYTES / 4).contains(&w0));
    assert!(
        inbox
            .push(KaniInboxMsg::Tick {
                weight: w0,
                tick: Tick::new(1),
                viewer: None,
                pause: false,
                has_events: false,
                skipped: KaniSkipped::empty(),
            })
            .is_ok()
    );
    assert!(inbox.kani_len() <= MAX_ENTRIES && inbox.kani_held() <= MAX_INBOX_BYTES);

    // Push 2: second tick reaches FOLD_AT == MAX_ENTRIES == 2.
    let w1: usize = kani::any();
    kani::assume((1..=MAX_INBOX_BYTES / 4).contains(&w1));
    assert!(
        inbox
            .push(KaniInboxMsg::Tick {
                weight: w1,
                tick: Tick::new(2),
                viewer: None,
                pause: kani::any(),
                has_events: kani::any(),
                skipped: KaniSkipped::empty(),
            })
            .is_ok()
    );
    assert!(inbox.kani_len() <= MAX_ENTRIES && inbox.kani_held() <= MAX_INBOX_BYTES);

    // Push 3: symbolic choice between non-foldable Ping (hits MAX_ENTRIES=2 entry cap!),
    // same-tick pause Tick(2), or advancing Tick(3) (folds Tick(2) -> skipped.len() == 1).
    let w2: usize = kani::any();
    kani::assume((1..=MAX_INBOX_BYTES + 256).contains(&w2));
    let kind: u8 = kani::any();
    let msg2 = match kind % 3 {
        0 => KaniInboxMsg::Ping { weight: w2 },
        1 => KaniInboxMsg::Tick {
            weight: w2,
            tick: Tick::new(2),
            viewer: None,
            pause: true,
            has_events: false,
            skipped: KaniSkipped::empty(),
        },
        _ => KaniInboxMsg::Tick {
            weight: w2,
            tick: Tick::new(3),
            viewer: None,
            pause: false,
            has_events: false,
            skipped: KaniSkipped::empty(),
        },
    };
    let held_before_p3 = inbox.kani_held();
    let p3_ok = match inbox.push(msg2) {
        Ok(()) => {
            assert_ne!(kind % 3, 0, "Ping at MAX_ENTRIES must be refused");
            kani::cover!(
                inbox.kani_max_skipped_len() == MAX_SKIPPED,
                "Inbox::push folded previous tick into skipped_ticks"
            );
            true
        }
        Err(InboxOverflow) => {
            kani::cover!(
                kind % 3 == 0 && held_before_p3.saturating_add(w2) <= MAX_INBOX_BYTES,
                "Inbox::push refused at MAX_ENTRIES count cap"
            );
            kani::cover!(
                kind % 3 == 2 && w2 > MAX_INBOX_BYTES,
                "Inbox::push refused byte overflow on tick push"
            );
            false
        }
    };
    assert!(inbox.kani_len() <= MAX_ENTRIES);
    assert!(inbox.kani_held() <= MAX_INBOX_BYTES);
    assert_eq!(inbox.kani_held(), inbox.kani_sum_sizes());
    assert!(inbox.kani_carried_matches_skipped());
    assert!(inbox.kani_max_skipped_len() <= MAX_SKIPPED);

    // Push 4: when Tick(3) folded Tick(2), pushing Tick(4) temporarily accumulates 2 skipped
    // ticks and must trim back to MAX_SKIPPED == 1 without underflow.
    if p3_ok && kind % 3 == 2 && inbox.kani_max_skipped_len() == MAX_SKIPPED {
        let w3: usize = kani::any();
        kani::assume((1..=MAX_INBOX_BYTES / 4).contains(&w3));
        if inbox
            .push(KaniInboxMsg::Tick {
                weight: w3,
                tick: Tick::new(4),
                viewer: None,
                pause: false,
                has_events: false,
                skipped: KaniSkipped::empty(),
            })
            .is_ok()
        {
            assert!(inbox.kani_max_skipped_len() <= MAX_SKIPPED);
            kani::cover!(
                inbox.kani_max_skipped_len() == MAX_SKIPPED,
                "Inbox::push trimmed folded ticks at MAX_SKIPPED cap"
            );
        }
        assert!(inbox.kani_len() <= MAX_ENTRIES);
        assert!(inbox.kani_held() <= MAX_INBOX_BYTES);
        assert_eq!(inbox.kani_held(), inbox.kani_sum_sizes());
        assert!(inbox.kani_carried_matches_skipped());
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn inbox_shed_bounds() {
    init_skipped_costs();

    // MAX_ENTRIES=3, FOLD_AT=2, MAX_SKIPPED=1: Tick(1)+Tick(2) hits FOLD_AT=2, Tick(3) folds
    // Tick(2) producing carried > 0 at len=2, and Ping exercises shed_skipped & byte overflow.
    const MAX_ENTRIES: usize = 3;
    const FOLD_AT: usize = 2;
    const MAX_SKIPPED: usize = 1;
    let mut inbox =
        InboxCore::<KaniInboxMsg, KaniFlatEntries, MAX_ENTRIES, FOLD_AT, MAX_SKIPPED>::default();

    let w0: usize = kani::any();
    let w1: usize = kani::any();
    let w2: usize = kani::any();
    let w3: usize = kani::any();
    kani::assume((1..=MAX_INBOX_BYTES / 2).contains(&w0));
    kani::assume((MAX_INBOX_BYTES / 2..=MAX_INBOX_BYTES - w0).contains(&w1));
    kani::assume((1..=MAX_INBOX_BYTES - w0).contains(&w2));
    kani::assume((1..=MAX_INBOX_BYTES + 256).contains(&w3));

    assert!(
        inbox
            .push(KaniInboxMsg::Tick {
                weight: w0,
                tick: Tick::new(1),
                viewer: None,
                pause: false,
                has_events: false,
                skipped: KaniSkipped::empty(),
            })
            .is_ok()
    );
    assert!(
        inbox
            .push(KaniInboxMsg::Tick {
                weight: w1,
                tick: Tick::new(2),
                viewer: None,
                pause: false,
                has_events: false,
                skipped: KaniSkipped::empty(),
            })
            .is_ok()
    );
    let _ = inbox.push(KaniInboxMsg::Tick {
        weight: w2,
        tick: Tick::new(3),
        viewer: None,
        pause: false,
        has_events: false,
        skipped: KaniSkipped::empty(),
    });
    assert!(inbox.kani_held() <= MAX_INBOX_BYTES);

    let held_before_ping = inbox.kani_held();
    match inbox.push(KaniInboxMsg::Ping { weight: w3 }) {
        Ok(()) => kani::cover!(
            held_before_ping.saturating_add(w3) > MAX_INBOX_BYTES,
            "Inbox::push accepted Ping after shedding carried bytes"
        ),
        Err(InboxOverflow) => kani::cover!(true, "Inbox::push refused overflowing Ping"),
    }
    assert!(inbox.kani_len() <= MAX_ENTRIES);
    assert!(inbox.kani_held() <= MAX_INBOX_BYTES);
    assert_eq!(inbox.kani_held(), inbox.kani_sum_sizes());
    assert!(inbox.kani_carried_matches_skipped());
    assert!(inbox.kani_max_skipped_len() <= MAX_SKIPPED);
}
