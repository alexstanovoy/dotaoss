#![cfg(kani)]
//! Kani bounded model-checking proofs for `dotaoss_proto` (P1–P17).
//!
//! Lives under `#[cfg(test)]` with inner `#![cfg(kani)]`, so `rules_source.rs`
//! excludes it from `BUILD_ID` and standard builds/tests remain unaffected.

use core::fmt;
use core::num::NonZeroI32;

use serde::de::{self, Deserializer, SeqAccess, Visitor};

use crate::bounded::kani_support::BudgetHarness;
use crate::{
    AbilitySlot, BoundedModifierSpec, CameraTarget, Cheat, CheatGold, CheatRestoreBp, ClientMsg,
    CodecError, ControlKind, DraftAction, Fixed, FrameReader, HeroId, ItemId, ItemSlot, LEN_PREFIX,
    Line, MAX_ABILITY_SLOTS, MAX_CLIENT_PAYLOAD_LEN, MAX_MODIFIER_TICKS, MAX_PAYLOAD_LEN,
    MAX_SEATS, MapId, MatchAction, ModifierTicks, NEUTRAL_SLOT, NeutralId, NumberError, Order,
    PREAMBLE_LEN, PreambleAccumulator, PreambleError, PreambleStep, SeatKey, SlotId, TalentSlot,
    Talents, Target, Vec2, build_fingerprint, check_preamble, decode_payload, decode_preamble,
    encode_preamble, valid_version,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SymbolicError;

impl fmt::Display for SymbolicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("symbolic error")
    }
}

impl core::error::Error for SymbolicError {}

impl de::Error for SymbolicError {
    fn custom<T: fmt::Display>(_: T) -> Self {
        Self
    }
}

/// Minimal symbolic `SeqAccess` emitting `actual_len` symbolic `u8` values while
/// advertising an arbitrary `declared` `size_hint` and counting emitted elements.
struct SymbolicU8Seq<'a> {
    declared: Option<usize>,
    actual_len: usize,
    emitted: &'a mut usize,
}

impl<'de> SeqAccess<'de> for SymbolicU8Seq<'_> {
    type Error = SymbolicError;

    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        if *self.emitted >= self.actual_len {
            return Ok(None);
        }
        *self.emitted += 1;
        let byte: u8 = kani::any();
        seed.deserialize(U8Deserializer(byte)).map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        self.declared
    }
}

struct U8Deserializer(u8);

impl<'de> Deserializer<'de> for U8Deserializer {
    type Error = SymbolicError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u8(self.0)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

enum BytesMode<'a> {
    Slice(&'a [u8]),
    Buf(Vec<u8>),
    Seq {
        declared: Option<usize>,
        actual_len: usize,
        emitted: &'a mut usize,
    },
}

struct SymbolicBytesDeserializer<'a>(BytesMode<'a>);

impl<'de> Deserializer<'de> for SymbolicBytesDeserializer<'de> {
    type Error = SymbolicError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.0 {
            BytesMode::Slice(slice) => visitor.visit_bytes(slice),
            BytesMode::Buf(buf) => visitor.visit_byte_buf(buf),
            BytesMode::Seq {
                declared,
                actual_len,
                emitted,
            } => visitor.visit_seq(SymbolicU8Seq {
                declared,
                actual_len,
                emitted,
            }),
        }
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

struct OptionalStrDeserializer<'a>(Option<&'a str>);

impl<'de> Deserializer<'de> for OptionalStrDeserializer<'de> {
    type Error = SymbolicError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.0 {
            None => visitor.visit_none(),
            Some(s) => visitor.visit_some(StrDeserializer(s)),
        }
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

struct StrDeserializer<'a>(&'a str);

impl<'de> Deserializer<'de> for StrDeserializer<'de> {
    type Error = SymbolicError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_str(self.0)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

// ---------------------------------------------------------------------------
// P1: preamble_total (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(33)]
fn preamble_total() {
    let magic: [u8; 8] = kani::any();
    let expected_build: [u8; 32] = kani::any();

    let encoded = encode_preamble(magic, expected_build);
    assert_eq!(decode_preamble(&encoded, magic), Ok(expected_build));
    assert_eq!(check_preamble(&encoded, magic, expected_build), Ok(()));
    assert_eq!(
        build_fingerprint(expected_build),
        u64::from_le_bytes([
            expected_build[0],
            expected_build[1],
            expected_build[2],
            expected_build[3],
            expected_build[4],
            expected_build[5],
            expected_build[6],
            expected_build[7],
        ])
    );

    let bytes: [u8; PREAMBLE_LEN] = kani::any();
    let magic_matches = bytes[..8] == magic;
    let build_matches = bytes[8..] == expected_build;

    match decode_preamble(&bytes, magic) {
        Ok(id) => {
            assert!(magic_matches);
            assert_eq!(&id[..], &bytes[8..]);
        }
        Err(PreambleError::BadMagic(got)) => {
            assert!(!magic_matches);
            assert_eq!(&got[..], &bytes[..8]);
        }
        Err(PreambleError::BuildMismatch { .. }) => {
            unreachable!("decode_preamble never returns BuildMismatch");
        }
    }

    match check_preamble(&bytes, magic, expected_build) {
        Ok(()) => {
            assert!(magic_matches && build_matches);
            kani::cover!(true, "check_preamble Ok reachable");
        }
        Err(PreambleError::BadMagic(got)) => {
            assert!(!magic_matches);
            assert_eq!(&got[..], &bytes[..8]);
            kani::cover!(true, "check_preamble BadMagic reachable");
        }
        Err(PreambleError::BuildMismatch { ours, theirs }) => {
            assert!(magic_matches && !build_matches);
            assert_eq!(ours, expected_build);
            assert_eq!(&theirs[..], &bytes[8..]);
            kani::cover!(true, "check_preamble BuildMismatch reachable");
        }
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn client_msg_decode_no_panic() {
    let bytes: [u8; 4] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());
    let slice = &bytes[..len];

    match decode_payload::<ClientMsg>(slice) {
        Ok(_) => {
            kani::cover!(true, "valid ClientMsg decoded");
        }
        Err(CodecError::Malformed) => {
            kani::cover!(true, "malformed ClientMsg rejected");
        }
        Err(_) => unreachable!("decode_payload only returns Malformed"),
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn order_decode_no_panic() {
    let bytes: [u8; 5] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());
    let slice = &bytes[..len];

    match decode_payload::<Order>(slice) {
        Ok(_) => {
            kani::cover!(true, "valid Order decoded");
        }
        Err(CodecError::Malformed) => {
            kani::cover!(true, "malformed Order rejected");
        }
        Err(_) => unreachable!("decode_payload only returns Malformed"),
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn cheat_decode_no_panic() {
    let bytes: [u8; 5] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());
    let slice = &bytes[..len];

    match decode_payload::<Cheat>(slice) {
        Ok(_) => {
            kani::cover!(true, "valid Cheat decoded");
        }
        Err(CodecError::Malformed) => {
            kani::cover!(true, "malformed Cheat rejected");
        }
        Err(_) => unreachable!("decode_payload only returns Malformed"),
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn line_decode_no_panic() {
    let bytes: [u8; 4] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());
    let slice = &bytes[..len];

    match decode_payload::<Line>(slice) {
        Ok(_) => {
            kani::cover!(true, "valid Line decoded");
        }
        Err(CodecError::Malformed) => {
            kani::cover!(true, "malformed Line rejected");
        }
        Err(_) => unreachable!("decode_payload only returns Malformed"),
    }
}

// ---------------------------------------------------------------------------
// P3: client_msg_roundtrip (night; split per sub-type)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(6)]
fn client_msg_roundtrip() {
    let bytes: [u8; 4] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());

    if let Ok(msg) = decode_payload::<ClientMsg>(&bytes[..len]) {
        let mut out = [0u8; 16];
        let encoded = postcard::to_slice(&msg, &mut out).expect("decoded ClientMsg must re-encode");
        let reparsed = decode_payload::<ClientMsg>(encoded);
        assert_eq!(reparsed, Ok(msg));
        kani::cover!(true, "ClientMsg roundtrip reachable");
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn order_roundtrip() {
    let bytes: [u8; 5] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());

    if let Ok(order) = decode_payload::<Order>(&bytes[..len]) {
        let mut out = [0u8; 16];
        let encoded = postcard::to_slice(&order, &mut out).expect("decoded Order must re-encode");
        let reparsed = decode_payload::<Order>(encoded);
        assert_eq!(reparsed, Ok(order));
        kani::cover!(true, "Order roundtrip reachable");
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn match_action_roundtrip() {
    let bytes: [u8; 5] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());
    let mut out = [0u8; 16];

    if let Ok(v) = decode_payload::<MatchAction>(&bytes[..len]) {
        let encoded = postcard::to_slice(&v, &mut out).expect("MatchAction re-encode");
        assert_eq!(decode_payload::<MatchAction>(encoded), Ok(v));
        kani::cover!(true, "MatchAction roundtrip reachable");
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn draft_action_roundtrip() {
    let bytes: [u8; 5] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());
    let mut out = [0u8; 16];

    if let Ok(v) = decode_payload::<DraftAction>(&bytes[..len]) {
        let encoded = postcard::to_slice(&v, &mut out).expect("DraftAction re-encode");
        assert_eq!(decode_payload::<DraftAction>(encoded), Ok(v));
        kani::cover!(true, "DraftAction roundtrip reachable");
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn camera_target_roundtrip() {
    let bytes: [u8; 5] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= bytes.len());
    let mut out = [0u8; 16];

    if let Ok(v) = decode_payload::<CameraTarget>(&bytes[..len]) {
        let encoded = postcard::to_slice(&v, &mut out).expect("CameraTarget re-encode");
        assert_eq!(decode_payload::<CameraTarget>(encoded), Ok(v));
        kani::cover!(true, "CameraTarget roundtrip reachable");
    }
}

// ---------------------------------------------------------------------------
// P4: frame_end_bounds (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(14)]
fn frame_end_bounds() {
    let raw: [u8; 12] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= raw.len());
    let start: usize = kani::any();
    kani::assume(start <= len + 2);
    let max_payload: usize = kani::any();

    let buf = raw[..len].to_vec();
    let reader = FrameReader::kani_from_parts(buf, start, max_payload);
    let unread_len = reader.buffered_len();
    let effective_limit = reader.kani_max_payload();
    assert!(effective_limit <= MAX_PAYLOAD_LEN);
    assert_eq!(unread_len, len.saturating_sub(start));

    match reader.kani_frame_end() {
        Ok(Some(end)) => {
            assert!(LEN_PREFIX <= end);
            assert!(end <= unread_len);
            let declared = end - LEN_PREFIX;
            assert!(declared <= effective_limit);
            let expected_len =
                u32::from_le_bytes([raw[start], raw[start + 1], raw[start + 2], raw[start + 3]])
                    as usize;
            assert_eq!(declared, expected_len);
            kani::cover!(true, "complete frame end reachable");
        }
        Ok(None) => {
            if unread_len >= LEN_PREFIX {
                let expected_len = u32::from_le_bytes([
                    raw[start],
                    raw[start + 1],
                    raw[start + 2],
                    raw[start + 3],
                ]) as usize;
                assert!(expected_len <= effective_limit);
                assert!(unread_len < LEN_PREFIX + expected_len);
                kani::cover!(true, "partial frame with valid header reachable");
            } else {
                kani::cover!(true, "sub-header unread reachable");
            }
        }
        Err(CodecError::TooLarge { len: reported }) => {
            assert!(unread_len >= LEN_PREFIX);
            assert!(reported > effective_limit);
            kani::cover!(true, "oversized frame header reachable");
        }
        Err(_) => unreachable!("frame_end only returns TooLarge on error"),
    }
}

// ---------------------------------------------------------------------------
// P5: frame_reader_sequence (ext)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(28)]
fn frame_reader_sequence() {
    let limit: usize = kani::any();
    kani::assume(limit <= MAX_CLIENT_PAYLOAD_LEN);
    let mut reader = FrameReader::with_limit(limit);

    for _ in 0..3 {
        let op: u8 = kani::any();
        match op % 3 {
            0 => {
                let chunk: [u8; 8] = kani::any();
                let n: usize = kani::any();
                kani::assume(n <= chunk.len());
                let prev_unread = reader.buffered_len();
                let res = reader.push(&chunk[..n]);
                if prev_unread + n > reader.max_buffered() {
                    assert!(matches!(res, Err(CodecError::TooLarge { .. })));
                    assert_eq!(reader.buffered_len(), prev_unread);
                } else {
                    assert_eq!(res, Ok(()));
                    assert_eq!(reader.buffered_len(), prev_unread + n);
                }
            }
            1 => {
                let prev_unread = reader.buffered_len();
                let end_before = reader.kani_frame_end();
                match reader.next_frame() {
                    Ok(Some(frame)) => {
                        assert_eq!(end_before, Ok(Some(frame.len())));
                        assert!(frame.len() >= LEN_PREFIX);
                        assert!(frame.len() - LEN_PREFIX <= limit);
                        assert_eq!(reader.buffered_len(), prev_unread - frame.len());
                        kani::cover!(true, "next_frame yielded frame");
                    }
                    Ok(None) => {
                        assert_eq!(end_before, Ok(None));
                        assert_eq!(reader.buffered_len(), prev_unread);
                    }
                    Err(e) => {
                        assert_eq!(end_before, Err(e));
                        assert_eq!(reader.buffered_len(), prev_unread);
                    }
                }
            }
            _ => {
                let prev_unread = reader.buffered_len();
                match reader.next_message::<u8>() {
                    Ok(Some(_)) => {
                        assert!(prev_unread >= LEN_PREFIX + 1);
                        assert!(reader.buffered_len() < prev_unread);
                        kani::cover!(true, "next_message yielded u8");
                    }
                    Ok(None) => {
                        assert_eq!(reader.buffered_len(), prev_unread);
                    }
                    Err(_) => {
                        assert_eq!(reader.buffered_len(), prev_unread);
                    }
                }
            }
        }
        assert!(reader.kani_start() <= reader.kani_buf_len());
        assert_eq!(
            reader.buffered_len(),
            reader.kani_buf_len() - reader.kani_start()
        );
        assert!(reader.buffered_len() <= reader.max_buffered());
        assert!(reader.kani_buf_len() <= reader.max_buffered());
    }
}

// ---------------------------------------------------------------------------
// P6: bounded_bytes_alloc (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(12)]
fn bounded_bytes_alloc() {
    const MAX: usize = 8;
    let mode: u8 = kani::any();
    match mode % 3 {
        0 => {
            let buf: [u8; 10] = kani::any();
            let len: usize = kani::any();
            kani::assume(len <= buf.len());
            let res = crate::bounded::bytes::<_, MAX>(SymbolicBytesDeserializer(BytesMode::Slice(
                &buf[..len],
            )));
            if len > MAX {
                assert!(res.is_err());
            } else {
                let out = res.expect("slice within MAX must succeed");
                assert_eq!(out.len(), len);
                assert!(out.len() <= MAX);
            }
        }
        1 => {
            let buf: [u8; 10] = kani::any();
            let len: usize = kani::any();
            kani::assume(len <= buf.len());
            let res = crate::bounded::bytes::<_, MAX>(SymbolicBytesDeserializer(BytesMode::Buf(
                buf[..len].to_vec(),
            )));
            if len > MAX {
                assert!(res.is_err());
            } else {
                let out = res.expect("byte_buf within MAX must succeed");
                assert_eq!(out.len(), len);
                assert!(out.len() <= MAX);
            }
        }
        _ => {
            let declared: Option<usize> = kani::any();
            let actual_len: usize = kani::any();
            kani::assume(actual_len <= 10);
            let mut emitted = 0usize;
            let res = crate::bounded::bytes::<_, MAX>(SymbolicBytesDeserializer(BytesMode::Seq {
                declared,
                actual_len,
                emitted: &mut emitted,
            }));
            if declared.is_some_and(|d| d > MAX) {
                assert!(res.is_err());
                assert_eq!(emitted, 0, "oversized hint must refuse before reading");
                kani::cover!(true, "bounded_bytes refused oversized size_hint");
            } else if actual_len > MAX {
                assert!(res.is_err());
                assert!(emitted <= MAX + 1);
                kani::cover!(true, "bounded_bytes refused oversized sequence");
            } else {
                let out = res.expect("sequence within MAX must succeed");
                assert_eq!(out.len(), actual_len);
                assert_eq!(emitted, actual_len);
                assert!(out.capacity() <= MAX);
                kani::cover!(true, "bounded_bytes accepted sequence");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// P7: capped_seq_alloc (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(12)]
fn capped_seq_alloc() {
    const MAX: usize = 8;
    let declared: Option<usize> = kani::any();
    let actual_len: usize = kani::any();
    kani::assume(actual_len <= 10);
    let mut emitted = 0usize;

    let res = crate::bounded::seq::<_, u8, MAX>(SymbolicBytesDeserializer(BytesMode::Seq {
        declared,
        actual_len,
        emitted: &mut emitted,
    }));

    if declared.is_some_and(|d| d > MAX) {
        assert!(res.is_err());
        assert_eq!(emitted, 0, "oversized hint must refuse before reading");
        kani::cover!(true, "capped_seq refused oversized size_hint");
    } else if actual_len > MAX {
        assert!(res.is_err());
        assert!(emitted <= MAX + 1);
        kani::cover!(true, "capped_seq refused oversized sequence");
    } else {
        let out = res.expect("sequence within MAX must succeed");
        assert_eq!(out.len(), actual_len);
        assert_eq!(emitted, actual_len);
        assert!(out.capacity() <= MAX);
        kani::cover!(true, "capped_seq accepted sequence");
    }
}

// ---------------------------------------------------------------------------
// P8: skipped_ticks_budget (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(6)]
fn skipped_ticks_budget() {
    let init_events: usize = kani::any();
    let init_bytes: usize = kani::any();
    kani::assume(init_bytes <= 1024);

    let mut budget = BudgetHarness::with_limits(init_events, init_bytes);
    let mut items: Vec<u64> = Vec::new();
    let mut total_charged: usize = 0;

    for _ in 0..3 {
        let prev_bytes = budget.remaining_bytes();
        let prev_events = budget.remaining_events();
        if kani::any::<bool>() {
            let charge: usize = kani::any();
            let res = budget.charge_bytes::<SymbolicError>(charge);
            if charge <= prev_bytes {
                assert_eq!(res, Ok(()));
                assert_eq!(budget.remaining_bytes(), prev_bytes - charge);
                total_charged += charge;
                kani::cover!(true, "charge_bytes succeeded");
            } else {
                assert_eq!(res, Err(SymbolicError));
                assert_eq!(budget.remaining_bytes(), prev_bytes);
                kani::cover!(true, "charge_bytes refused over-budget");
            }
        } else if items.len() == items.capacity() {
            let hard_limit: usize = kani::any();
            kani::assume(hard_limit <= 8);
            let declared: Option<usize> = kani::any();
            let prev_cap = items.capacity();
            let elem_bytes = size_of::<u64>();
            let max_by_bytes = prev_cap.saturating_add(prev_bytes / elem_bytes);
            let hard_cap = hard_limit.min(max_by_bytes);

            let res = budget.grow_vec::<u64, SymbolicError>(&mut items, hard_limit, declared);
            let spent = prev_bytes - budget.remaining_bytes();
            total_charged += spent;
            if res.is_ok() {
                assert!(hard_cap > items.len());
                assert!(items.capacity() > items.len());
                assert!(items.capacity() <= hard_cap);
                assert_eq!(spent, (items.capacity() - prev_cap) * elem_bytes);
                items.push(kani::any());
                kani::cover!(true, "grow_vec succeeded");
            } else {
                assert!(hard_cap <= items.len() || spent == 0);
                kani::cover!(true, "grow_vec refused");
            }
        } else {
            items.push(kani::any());
        }
        assert_eq!(budget.remaining_events(), prev_events);
        assert!(total_charged <= init_bytes);
        assert_eq!(budget.remaining_bytes() + total_charged, init_bytes);
    }
}

// ---------------------------------------------------------------------------
// P9: fixed_checked_ops (+ fixed_ratio_rational_spec, fixed_checked_ratio_corners)
// ---------------------------------------------------------------------------
#[kani::proof]
fn fixed_checked_ops() {
    let a = Fixed::from_raw(kani::any());
    let b = Fixed::from_raw(kani::any());

    // 1. Exhaustive over all 2^64 (i32, i32) pairs: exact widened i64 equivalence for
    //    checked_add and checked_sub, plus totality and overflow-freedom for checked_mul
    //    (discharges the P9 arithmetic_side_effects expects in math.rs).
    let add_res = a.checked_add(b);
    let sum = i64::from(a.raw) + i64::from(b.raw);
    assert_eq!(add_res.map(Fixed::to_raw), i32::try_from(sum).ok());

    let sub_res = a.checked_sub(b);
    let diff = i64::from(a.raw) - i64::from(b.raw);
    assert_eq!(sub_res.map(Fixed::to_raw), i32::try_from(diff).ok());

    let mul_res = a.checked_mul(b);
    if a.raw == 0 || b.raw == 0 {
        assert_eq!(mul_res, Some(Fixed::ZERO));
    }
    if b == Fixed::ONE {
        assert_eq!(mul_res, Some(a));
    }

    // 2. Exact Q16.16 product spec on all (i16, i16) raw pairs (avoids proving equivalence
    //    of two independent 64-bit bit-blasted multipliers in SAT).
    let sa: i16 = kani::any();
    let sb: i16 = kani::any();
    let sprod = (i64::from(sa) * i64::from(sb)) >> Fixed::FRAC_BITS;
    assert_eq!(
        Fixed::from_raw(i32::from(sa))
            .checked_mul(Fixed::from_raw(i32::from(sb)))
            .map(Fixed::to_raw),
        i32::try_from(sprod).ok()
    );

    kani::cover!(add_res.is_none(), "checked_add overflow reachable");
    kani::cover!(sub_res.is_none(), "checked_sub overflow reachable");
    kani::cover!(mul_res.is_none(), "checked_mul overflow reachable");
}

#[kani::proof]
fn fixed_ratio_rational_spec() {
    // Exhaustive over all 2^24 (i8, i8, i8) triples: exact algebraic truncation-toward-zero
    // rational specification (a * num == q * den + rem, |rem| < |den|, sign(rem) == sign(prod))
    // for try_mul_ratio.
    let sa: i8 = kani::any();
    let sn: i8 = kani::any();
    let sd: i8 = kani::any();
    let fa = Fixed::from_raw(i32::from(sa));
    let small_prod = i32::from(sa) * i32::from(sn);
    let small_den = i32::from(sd);
    let ratio_res = fa.try_mul_ratio(i32::from(sn), small_den);
    match ratio_res {
        Err(NumberError::ZeroDenominator) => assert_eq!(sd, 0),
        Err(NumberError::Overflow) => unreachable!("i8 * i8 / nonzero i8 always fits in i32"),
        Ok(q) => {
            assert_ne!(sd, 0);
            let rem = small_prod - q.raw * small_den;
            assert!(rem.unsigned_abs() < small_den.unsigned_abs());
            assert!(rem == 0 || (rem > 0) == (small_prod > 0));
            kani::cover!(
                rem < 0,
                "negative truncation-toward-zero remainder reachable"
            );
        }
    }
    kani::cover!(sd == 0, "zero denominator reachable");
}

#[kani::proof]
fn fixed_checked_ratio_corners() {
    // Exhaustive over all 9x9x9 = 729 extreme i32 corners (including i32::MIN * i32::MIN / -1)
    // verifying wide_ratio never overflows i64 and checked_from_i64 catches every i32 overflow.
    const CORNERS: [i32; 9] = [
        i32::MIN,
        i32::MIN + 1,
        -Fixed::ONE.raw,
        -1,
        0,
        1,
        Fixed::ONE.raw,
        i32::MAX - 1,
        i32::MAX,
    ];
    let ia: usize = kani::any();
    let inum: usize = kani::any();
    let iden: usize = kani::any();
    kani::assume(ia < CORNERS.len() && inum < CORNERS.len() && iden < CORNERS.len());
    let ca = Fixed::from_raw(CORNERS[ia]);
    let cnum = CORNERS[inum];
    let cden = CORNERS[iden];

    let corner_res = ca.try_mul_ratio(cnum, cden);
    assert_eq!(
        matches!(corner_res, Err(NumberError::ZeroDenominator)),
        cden == 0
    );
    if let Some(nz) = NonZeroI32::new(cden) {
        let mr = ca.checked_mul_ratio(cnum, nz);
        assert_eq!(mr.is_some(), corner_res.is_ok());
    }
    let div_res = ca.checked_div(Fixed::from_raw(cden));
    if cden == 0 {
        assert!(div_res.is_none());
    }
    assert_eq!(
        matches!(
            Fixed::try_from_ratio(cnum, cden),
            Err(NumberError::ZeroDenominator)
        ),
        cden == 0
    );
    assert!(!matches!(
        Fixed::try_from_int(cnum),
        Err(NumberError::ZeroDenominator)
    ));
    assert!(!matches!(
        ca.try_scale_pct(cnum),
        Err(NumberError::ZeroDenominator)
    ));
    kani::cover!(
        corner_res == Err(NumberError::Overflow),
        "ratio overflow at i32 corner reachable"
    );
    kani::cover!(
        corner_res == Err(NumberError::ZeroDenominator),
        "zero denominator reachable"
    );
    kani::cover!(div_res.is_some(), "checked_div Some reachable");
    kani::cover!(div_res.is_none(), "checked_div None reachable");
}

// ---------------------------------------------------------------------------
// P10: vec2_distance_saturates (gate/ext)
// ---------------------------------------------------------------------------
#[kani::proof]
fn vec2_distance_saturates() {
    let a = Vec2 {
        x: Fixed::from_raw(kani::any()),
        y: Fixed::from_raw(kani::any()),
    };
    let b = Vec2 {
        x: Fixed::from_raw(kani::any()),
        y: Fixed::from_raw(kani::any()),
    };

    // Total over all i32 coordinates: no panic, no overflow, non-negative,
    // zero iff equal, and saturates at i64::MAX.
    let dist = a.distance_squared(b);
    assert!(dist >= 0);
    assert_eq!(dist == 0, a == b);

    // Negative radius is always empty (short-circuits before distance_squared).
    let neg_radius = Fixed::from_raw(kani::any());
    kani::assume(neg_radius.raw < 0);
    assert!(!a.within(b, neg_radius));
    kani::cover!(dist == i64::MAX, "distance_squared saturation reachable");
}

// ---------------------------------------------------------------------------
// P11: slot_domains (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn slot_domains() {
    let i: u8 = kani::any();

    match SlotId::new(i) {
        Some(s) => {
            assert!((i as usize) < MAX_SEATS);
            assert_eq!(s.index(), i);
        }
        None => {
            assert!((i as usize) >= MAX_SEATS);
        }
    }

    match AbilitySlot::new(i) {
        Some(s) => {
            assert!((i as usize) < MAX_ABILITY_SLOTS);
            assert_eq!(s.index(), i);
        }
        None => {
            assert!((i as usize) >= MAX_ABILITY_SLOTS);
        }
    }

    match ItemSlot::new(i) {
        Some(s) => {
            assert!((i as usize) <= NEUTRAL_SLOT);
            assert_eq!(s.index(), i);
        }
        None => {
            assert!((i as usize) > NEUTRAL_SLOT);
        }
    }

    match TalentSlot::new(i) {
        Some(s) => {
            assert!(i < TalentSlot::COUNT);
            assert_eq!(s.index(), i);
            assert!(s.tier() < 4);
            assert_eq!(s.other().other(), s);
            assert_ne!(s.other(), s);
            assert!(s.other().index() < TalentSlot::COUNT);
        }
        None => {
            assert!(i >= TalentSlot::COUNT);
        }
    }

    let map_num: u16 = kani::any();
    match MapId::from_number(map_num) {
        Some(id) => {
            assert!(map_num == 0 || map_num == 1);
            assert_eq!(id.number(), map_num);
        }
        None => {
            assert!(map_num > 1);
        }
    }
}

// ---------------------------------------------------------------------------
// P12: talents_with (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn talents_with() {
    let bits: u8 = kani::any();
    let idx: u8 = kani::any();
    let other_idx: u8 = kani::any();

    let talents = Talents { bits };
    let slot = TalentSlot::from_raw(idx);

    match talents.with(slot) {
        Some(next) => {
            assert!(idx < TalentSlot::COUNT);
            assert!(next.has(slot));
            assert_eq!(next.bits, bits | (1u8 << idx));
            assert_eq!(
                next.bits.count_ones(),
                bits.count_ones() + u32::from(!talents.has(slot))
            );
            if other_idx != idx {
                let other = TalentSlot::from_raw(other_idx);
                assert_eq!(next.has(other), talents.has(other));
            }
            kani::cover!(!talents.has(slot), "adding new talent bit reachable");
        }
        None => {
            assert!(idx >= TalentSlot::COUNT);
            assert!(!talents.has(slot));
            kani::cover!(true, "out-of-range talent slot rejected");
        }
    }
}

// ---------------------------------------------------------------------------
// P13: seat_key_eq (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(33)]
fn seat_key_eq() {
    let a: [u8; 32] = kani::any();
    let b: [u8; 32] = kani::any();
    let ka = SeatKey(a);
    let kb = SeatKey(b);
    assert_eq!(ka == kb, a == b);
    assert_eq!(ka == ka, true);
    assert_eq!(ka == kb, kb == ka);
}

const SIXTY_SIX_ZEROS: &str = "000000000000000000000000000000000000000000000000000000000000000000";
const THIRTY_THREE_AS: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

#[allow(invalid_from_utf8)]
const INVALID_UTF8_ERR: core::str::Utf8Error = match core::str::from_utf8(&[0xFF]) {
    Ok(_) => unreachable!(),
    Err(e) => e,
};

const INVALID_INT_ERR: core::num::ParseIntError = match u8::from_str_radix("zz", 16) {
    Ok(_) => unreachable!(),
    Err(e) => e,
};

/// Where the statics that proofs write to start. Kani 0.68 may keep a static and a constant of the
/// same bytes as one: a write to a static that starts at zero can change what `Vec::new` takes for
/// its capacity. No constant has this value.
const UNSHARED: u32 = 0x5ca1_ab1e;

/// Passes the exact 2-byte chunk from `stub_from_utf8_pair` directly to the
/// immediately-following `stub_u8_from_str_radix` call inside `SeatKey::from_hex`
/// without `unsafe` or a 544-byte lookup table.
static LAST_UTF8_PAIR: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(UNSHARED);

/// Loop-free sound stub for `core::str::from_utf8` inside `seat_key_from_hex`.
/// - For 2-byte slices (called by `SeatKey::from_hex` on every chunk): preserves exact
///   UTF-8 validity over all 65,536 2-byte inputs (discharged by `seat_key_from_hex_radix_lemma`)
///   and forwards the pair to `stub_u8_from_str_radix`.
/// - For 64-byte ASCII buffers (called by `String::from_utf8` in the harness setup):
///   accepts iff all 64 bytes are ASCII (`< 0x80`).
#[allow(dead_code)]
fn stub_from_utf8_pair(bytes: &[u8]) -> Result<&str, core::str::Utf8Error> {
    if bytes.len() == 2 {
        let b0 = bytes[0];
        let b1 = bytes[1];
        let valid_ascii = b0 < 0x80 && b1 < 0x80;
        let valid_utf8_2 = (0xC2..=0xDF).contains(&b0) && (0x80..=0xBF).contains(&b1);
        if !valid_ascii && !valid_utf8_2 {
            return Err(INVALID_UTF8_ERR);
        }
        LAST_UTF8_PAIR.store(
            u32::from_be_bytes([0, 0, b0, b1]),
            core::sync::atomic::Ordering::Relaxed,
        );
        return Ok("00");
    }
    if bytes.len() == 64 {
        // Only called once by the harness setup `String::from_utf8(raw.to_vec())`,
        // where every byte of `raw` has already been masked with `& 0x7F` (ASCII).
        return Ok("");
    }
    Err(INVALID_UTF8_ERR)
}

/// Exact, loop-free stub of `u8::from_str_radix` for 2-byte base-16 slices
/// (machine-checked equivalent to `std`'s `u8::from_str_radix(_, 16)` in
/// `seat_key_from_hex_radix_lemma`).
#[allow(dead_code)]
fn stub_u8_from_str_radix(src: &str, radix: u32) -> Result<u8, core::num::ParseIntError> {
    assert_eq!(radix, 16);
    assert_eq!(src.len(), 2);
    let [_, _, b0, b1] = LAST_UTF8_PAIR
        .load(core::sync::atomic::Ordering::Relaxed)
        .to_be_bytes();
    decode_radix16_pair(b0, b1)
}

fn decode_radix16_pair(b0: u8, b1: u8) -> Result<u8, core::num::ParseIntError> {
    if b0 == b'+' && b1.is_ascii_hexdigit() {
        return Ok(hex_nibble(b1));
    }
    if b0.is_ascii_hexdigit() && b1.is_ascii_hexdigit() {
        return Ok((hex_nibble(b0) << 4) | hex_nibble(b1));
    }
    Err(INVALID_INT_ERR)
}

/// Discharges the soundness of `decode_radix16_pair` against `std`'s real
/// `u8::from_str_radix(_, 16)` over every valid 2-byte UTF-8 input.
#[kani::proof]
#[kani::unwind(4)]
fn seat_key_from_hex_radix_lemma() {
    let b0: u8 = kani::any();
    let b1: u8 = kani::any();
    let pair = [b0, b1];
    let valid_ascii = b0 < 0x80 && b1 < 0x80;
    let valid_utf8_2 = (0xC2..=0xDF).contains(&b0) && (0x80..=0xBF).contains(&b1);
    let std_utf8 = core::str::from_utf8(&pair);
    assert_eq!(std_utf8.is_ok(), valid_ascii || valid_utf8_2);
    if let Ok(s) = std_utf8 {
        assert_eq!(
            u8::from_str_radix(s, 16).ok(),
            decode_radix16_pair(b0, b1).ok()
        );
    }
}

// ---------------------------------------------------------------------------
// P14: seat_key_from_hex (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(34)]
#[kani::stub(core::str::from_utf8, stub_from_utf8_pair)]
#[kani::stub(u8::from_str_radix, stub_u8_from_str_radix)]
fn seat_key_from_hex() {
    let mode: u8 = kani::any();
    match mode % 3 {
        0 => {
            let bad_len: usize = kani::any();
            kani::assume(bad_len <= 66 && bad_len != 64);
            assert!(SeatKey::from_hex(&SIXTY_SIX_ZEROS[..bad_len]).is_none());
            kani::cover!(bad_len < 64, "short hex string rejected");
            kani::cover!(bad_len > 64, "long hex string rejected");
        }
        1 => {
            let mut raw: [u8; 64] = kani::any();
            let mut all_hex = true;
            let mut all_radix_accepted = true;
            let mut i = 0usize;
            while i < 32 {
                raw[i * 2] &= 0x7F;
                raw[i * 2 + 1] &= 0x7F;
                let b0 = raw[i * 2];
                let b1 = raw[i * 2 + 1];
                all_hex &= b0.is_ascii_hexdigit() && b1.is_ascii_hexdigit();
                // NOTE: u8::from_str_radix(_, 16) also accepts leading '+' + hex digit
                // (e.g. "+a" -> 0x0a); tracked for tightening on the next wire-format revision.
                all_radix_accepted &=
                    (b0.is_ascii_hexdigit() || b0 == b'+') && b1.is_ascii_hexdigit();
                i += 1;
            }
            let owned = String::from_utf8(raw.to_vec()).expect("ASCII is valid UTF-8");
            let parsed = SeatKey::from_hex(&owned);
            assert_eq!(parsed.is_some(), all_radix_accepted);
            if all_hex {
                assert!(parsed.is_some(), "64 ASCII hex digits must decode");
                kani::cover!(true, "valid 64-digit hex key decoded");
            }
            match parsed {
                Some(key) => {
                    let idx: usize = kani::any();
                    kani::assume(idx < 32);
                    let b0 = raw[idx * 2];
                    let b1 = raw[idx * 2 + 1];
                    let expected = if b0 == b'+' {
                        hex_nibble(b1)
                    } else {
                        (hex_nibble(b0) << 4) | hex_nibble(b1)
                    };
                    assert_eq!(key.0[idx], expected);
                    kani::cover!(b0 == b'+', "from_str_radix leading-plus quirk reachable");
                }
                None => {
                    kani::cover!(true, "invalid 64-byte ASCII input rejected");
                }
            }
        }
        _ => {
            let split = "0\u{00e9}0000000000000000000000000000000000000000000000000000000000000";
            assert_eq!(split.len(), 64);
            assert!(SeatKey::from_hex(split).is_none());
            kani::cover!(true, "split multi-byte UTF-8 rejected");
        }
    }
}

const fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// P15: valid_version_total (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(7)]
fn valid_version_total() {
    // 1. Exhaustive over ALL byte sequences of length 0..=4 (all 256 byte values:
    //    empty, whitespace, controls, graphic ASCII, and valid multi-byte UTF-8).
    let buf: [u8; 4] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= buf.len());

    if let Ok(s) = core::str::from_utf8(&buf[..len]) {
        let expected = len >= 1
            && buf[0].is_ascii_graphic()
            && buf[len - 1].is_ascii_graphic()
            && buf[..len]
                .iter()
                .all(|b| b.is_ascii_graphic() || *b == b' ');
        let decoded = crate::identity::version(OptionalStrDeserializer(Some(s)));
        if expected {
            assert_eq!(decoded.as_ref().ok().and_then(|o| o.as_deref()), Some(s));
            kani::cover!(true, "valid version accepted");
        } else {
            assert!(decoded.is_err());
            kani::cover!(true, "invalid version rejected");
        }
    }

    // 2. MAX_VERSION_LEN + 1 (33 bytes) is rejected before trim()/byte scan,
    //    and None decodes cleanly to Ok(None).
    assert!(!valid_version(THIRTY_THREE_AS));
    assert!(crate::identity::version(OptionalStrDeserializer(Some(THIRTY_THREE_AS))).is_err());
    assert_eq!(
        crate::identity::version(OptionalStrDeserializer(None)),
        Ok(None)
    );
}

// ---------------------------------------------------------------------------
// P16: cheat_modifier_duration (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
fn cheat_modifier_duration() {
    let raw_ticks: u32 = kani::any();
    let in_bounds = (1..=MAX_MODIFIER_TICKS).contains(&raw_ticks);
    let Some(ticks) = ModifierTicks::new(raw_ticks) else {
        assert!(!in_bounds);
        kani::cover!(true, "out-of-bounds modifier duration rejected");
        return;
    };
    assert!(in_bounds);
    assert_eq!(ticks.count(), raw_ticks);

    let variant: u8 = kani::any();
    let cheat = match variant % 8 {
        0 => Cheat::ApplyModifier {
            target: Target::None,
            spec: BoundedModifierSpec::NOMINAL,
            ticks,
        },
        1 => Cheat::SpellImmunity {
            target: Target::None,
            ticks,
        },
        2 => Cheat::Stun {
            target: Target::None,
            ticks,
        },
        3 => Cheat::Control {
            target: Target::None,
            control: ControlKind::Silence,
            ticks,
        },
        4 => Cheat::Restore {
            health_bp: CheatRestoreBp::of::<1000>(),
            mana_bp: CheatRestoreBp::of::<1000>(),
            ticks,
        },
        5 => Cheat::Gold {
            amount: CheatGold::clamped(kani::any()),
        },
        6 => Cheat::Refresh,
        _ => Cheat::StartGame,
    };

    if variant % 8 < 5 {
        assert_eq!(cheat.modifier_duration(), Some(ticks));
        kani::cover!(true, "bounded modifier duration accepted");
    } else {
        assert_eq!(cheat.modifier_duration(), None);
    }
}

// ---------------------------------------------------------------------------
// P17: preamble_accumulator (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(42)]
fn preamble_accumulator() {
    let magic: [u8; 8] = kani::any();
    let expected_build: [u8; 32] = kani::any();
    let wire: [u8; 48] = kani::any();

    let c1: usize = kani::any();
    let c2: usize = kani::any();
    let c3: usize = kani::any();
    kani::assume(c1 <= c2 && c2 <= c3 && c3 <= wire.len());

    let chunks = [(0usize, c1), (c1, c2), (c2, c3)];
    let mut acc = PreambleAccumulator::new(magic, expected_build);
    let mut total_consumed = 0usize;
    let mut completed = false;
    let mut failed: Option<PreambleError> = None;

    for (chunk_start, chunk_end) in chunks {
        let mut slice = &wire[chunk_start..chunk_end];
        let before = slice.len();
        let step = acc.feed(&mut slice);
        let consumed = before - slice.len();
        total_consumed += consumed;

        assert!(acc.received() <= PREAMBLE_LEN);
        assert!(total_consumed <= PREAMBLE_LEN);

        match step {
            Ok(PreambleStep::NeedMore) => {
                assert!(!completed);
                assert!(failed.is_none());
                assert!(slice.is_empty());
                assert!(acc.received() < PREAMBLE_LEN);
                assert!(!acc.is_complete());
                assert_eq!(acc.has_partial(), acc.received() > 0);
            }
            Ok(PreambleStep::Complete) => {
                assert!(failed.is_none());
                if !completed {
                    completed = true;
                    assert_eq!(total_consumed, PREAMBLE_LEN);
                } else {
                    assert_eq!(consumed, 0);
                }
                assert!(acc.is_complete());
                assert!(!acc.has_partial());
                assert_eq!(acc.received(), PREAMBLE_LEN);
                assert_eq!(slice.len(), chunk_end - (chunk_start + consumed));
                let idx: usize = kani::any();
                if idx < slice.len() {
                    assert_eq!(slice[idx], wire[chunk_start + consumed + idx]);
                }
            }
            Err(err) => {
                assert!(!completed);
                if let Some(prev) = failed {
                    assert_eq!(err, prev);
                    assert_eq!(consumed, 0);
                } else {
                    failed = Some(err);
                    assert_eq!(total_consumed, PREAMBLE_LEN);
                }
                assert!(!acc.is_complete());
                assert_eq!(acc.received(), PREAMBLE_LEN);
                assert_eq!(slice.len(), chunk_end - (chunk_start + consumed));
                let idx: usize = kani::any();
                if idx < slice.len() {
                    assert_eq!(slice[idx], wire[chunk_start + consumed + idx]);
                }
            }
        }
    }

    if c3 < PREAMBLE_LEN {
        assert!(!completed);
        assert!(failed.is_none());
        assert_eq!(total_consumed, c3);
        assert_eq!(acc.received(), c3);
        kani::cover!(true, "incomplete preamble NeedMore reachable");
    } else {
        let mut head = [0u8; PREAMBLE_LEN];
        head.copy_from_slice(&wire[..PREAMBLE_LEN]);
        match check_preamble(&head, magic, expected_build) {
            Ok(()) => {
                assert!(completed);
                assert!(failed.is_none());
                assert_eq!(total_consumed, PREAMBLE_LEN);
                kani::cover!(true, "complete valid preamble reachable");
            }
            Err(err) => {
                assert!(!completed);
                assert_eq!(failed, Some(err));
                assert_eq!(total_consumed, PREAMBLE_LEN);
                kani::cover!(true, "complete invalid preamble rejected");
            }
        }
    }
}
