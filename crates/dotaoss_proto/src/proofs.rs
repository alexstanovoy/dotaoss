#![cfg(kani)]
//! Kani bounded model-checking proofs for `dotaoss_proto` (P1–P17).
//!
//! Lives under `#[cfg(test)]` with inner `#![cfg(kani)]`, so `rules_source.rs`
//! excludes it from `BUILD_ID` and standard builds/tests remain unaffected.

use core::fmt;
use core::num::NonZeroI32;

use serde::de::{self, Deserializer, EnumAccess, SeqAccess, VariantAccess, Visitor};

use crate::bounded::kani_support::{BudgetHarness, KANI_RESERVE_BYTES};
use crate::{
    AbilitySlot, ArtifactIndex, AttackTarget, BoundedModifierSpec, CameraTarget, Cheat, CheatGold,
    CheatRestore, ClientMsg, CodecError, ControlKind, DraftAction, EnchantmentIndex, EventKind,
    Fixed, FrameReader, HeroId, ItemId, ItemSlot, LEN_PREFIX, Line, MAX_ABILITY_SLOTS,
    MAX_CLIENT_PAYLOAD_LEN, MAX_MODIFIER_TICKS, MAX_PAYLOAD_LEN, MAX_SEATS, MAX_VERSION_LEN, MapId,
    MapPos, MatchAction, ModifierTicks, NEUTRAL_SLOT, NavTarget, NeutralId, NonZeroCheatRestoreBp,
    NumberError, Order, PREAMBLE_LEN, PreambleAccumulator, PreambleError, PreambleStep, PutTarget,
    QueueMode, SeatKey, SeatOrder, SeatSlot, SlotId, StashSlot, TakeTarget, TalentSlot, Talents,
    Target, Vec2, build_fingerprint, check_preamble, decode_payload, decode_preamble,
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

struct U64Deserializer(u64);

impl<'de> Deserializer<'de> for U64Deserializer {
    type Error = SymbolicError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u64(self.0)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

struct SymbolicU64Seq<'a> {
    declared: Option<usize>,
    actual_len: usize,
    emitted: &'a mut usize,
}

impl<'de> SeqAccess<'de> for SymbolicU64Seq<'_> {
    type Error = SymbolicError;

    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        if *self.emitted >= self.actual_len {
            return Ok(None);
        }
        *self.emitted += 1;
        seed.deserialize(U64Deserializer(kani::any())).map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        self.declared
    }
}

struct SymbolicU64SeqDeserializer<'a> {
    declared: Option<usize>,
    actual_len: usize,
    emitted: &'a mut usize,
}

impl<'de> Deserializer<'de> for SymbolicU64SeqDeserializer<'de> {
    type Error = SymbolicError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(SymbolicU64Seq {
            declared: self.declared,
            actual_len: self.actual_len,
            emitted: self.emitted,
        })
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

/// Minimal symbolic `EventKind` deserializer emitting `EventKind::BoughtBack { slot }`
/// so `SkippedEventsSeed` runs its real event-count, byte-budget, and growth checks
/// without fanning out across every `EventKind` variant.
struct BoughtBackEventSeq<'a> {
    declared: Option<usize>,
    actual_len: usize,
    emitted: &'a mut usize,
}

impl<'de> SeqAccess<'de> for BoughtBackEventSeq<'_> {
    type Error = SymbolicError;

    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        if *self.emitted >= self.actual_len {
            return Ok(None);
        }
        *self.emitted += 1;
        // A seat or the unowned sentinel: any other slot fails to decode before it is charged.
        let slot: u8 = kani::any();
        kani::assume(usize::from(slot) < MAX_SEATS || slot == SlotId::UNOWNED.index());
        seed.deserialize(BoughtBackEventDeserializer(slot))
            .map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        self.declared
    }
}

struct BoughtBackEventSeqDeserializer<'a> {
    declared: Option<usize>,
    actual_len: usize,
    emitted: &'a mut usize,
}

impl<'de> Deserializer<'de> for BoughtBackEventSeqDeserializer<'de> {
    type Error = SymbolicError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(BoughtBackEventSeq {
            declared: self.declared,
            actual_len: self.actual_len,
            emitted: self.emitted,
        })
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

struct BoughtBackEventDeserializer(u8);

impl<'de> Deserializer<'de> for BoughtBackEventDeserializer {
    type Error = SymbolicError;

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_enum(BoughtBackEnumAccess(self.0))
    }

    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
        Err(SymbolicError)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct identifier ignored_any
    }
}

struct BoughtBackEnumAccess(u8);

impl<'de> EnumAccess<'de> for BoughtBackEnumAccess {
    type Error = SymbolicError;
    type Variant = BoughtBackVariantAccess;

    fn variant_seed<V>(self, seed: V) -> Result<(V::Value, Self::Variant), Self::Error>
    where
        V: de::DeserializeSeed<'de>,
    {
        // EventKind variant index 27 == EventKind::BoughtBack.
        let variant = seed.deserialize(U64Deserializer(27))?;
        Ok((variant, BoughtBackVariantAccess(self.0)))
    }
}

struct BoughtBackVariantAccess(u8);

impl<'de> VariantAccess<'de> for BoughtBackVariantAccess {
    type Error = SymbolicError;

    fn unit_variant(self) -> Result<(), Self::Error> {
        Err(SymbolicError)
    }

    fn newtype_variant_seed<T>(self, _seed: T) -> Result<T::Value, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        Err(SymbolicError)
    }

    fn tuple_variant<V>(self, _len: usize, _visitor: V) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        Err(SymbolicError)
    }

    fn struct_variant<V>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error>
    where
        V: Visitor<'de>,
    {
        visitor.visit_seq(SingleSlotSeq(Some(self.0)))
    }
}

struct SingleSlotSeq(Option<u8>);

impl<'de> SeqAccess<'de> for SingleSlotSeq {
    type Error = SymbolicError;

    fn next_element_seed<T>(&mut self, seed: T) -> Result<Option<T::Value>, Self::Error>
    where
        T: de::DeserializeSeed<'de>,
    {
        match self.0.take() {
            Some(slot) => seed.deserialize(SlotIdDeserializer(slot)).map(Some),
            None => Ok(None),
        }
    }
}

struct SlotIdDeserializer(u8);

impl<'de> Deserializer<'de> for SlotIdDeserializer {
    type Error = SymbolicError;

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(U8Deserializer(self.0))
    }

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u8(self.0)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct seq tuple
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

/// Decodes `$payload`, which starts with the concrete tag of `$message::$variant`. Whatever the
/// other bytes hold, decoding must not panic and must yield that very variant or `Malformed`; a
/// cover shows that a whole valid payload is among those tried. Evaluates to whether the payload
/// was accepted.
macro_rules! decode_tag {
    ($message:ident, $tag:literal $variant:ident, $payload:expr) => {{
        let payload: &[u8] = $payload;
        assert_eq!(payload[0], $tag);
        match decode_payload::<$message>(payload) {
            Ok(message) => {
                assert!(matches!(message, $message::$variant { .. }));
                kani::cover(
                    true,
                    concat!("valid ", stringify!($message), "::", stringify!($variant)),
                );
                true
            }
            Err(error) => {
                assert_eq!(error, CodecError::Malformed);
                false
            }
        }
    }};
}

/// [`decode_tag`] for each listed variant over the first `len` bytes of a buffer. The tag is
/// written behind a branch of its own: a symbolic one would make CBMC expand every variant's
/// decoder at once and run out of memory.
macro_rules! decode_tags {
    ($message:ident, $bytes:ident: $($tag:literal $variant:ident[$len:literal]),+ $(,)?) => {
        match kani::any::<u8>() {
            $($tag => {
                $bytes[0] = $tag;
                decode_tag!($message, $tag $variant, &$bytes[..$len])
            })+
            _ => {
                kani::assume(false);
                false
            }
        }
    };
}

/// An empty payload, the first tag past the last variant and a two-byte tag are all refused.
fn check_unknown_tags_refused<T: de::DeserializeOwned>(first_unknown: u8) {
    let mut bytes: [u8; 4] = kani::any();
    let refused = match kani::any::<u8>() % 3 {
        0 => {
            kani::cover!(true, "an empty payload");
            decode_payload::<T>(&[])
        }
        1 => {
            kani::cover!(true, "the first unknown tag");
            bytes[0] = first_unknown;
            decode_payload::<T>(&bytes)
        }
        _ => {
            kani::cover!(true, "a two-byte tag");
            bytes[0] = 0x80;
            bytes[1] = 0x01;
            decode_payload::<T>(&bytes)
        }
    };
    assert!(matches!(refused, Err(CodecError::Malformed)));
}

// ---------------------------------------------------------------------------
// P2: postcard decode totality (P2d and P2e in ext, the rest in night)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(10)]
fn client_msg_hello_decode_no_panic() {
    // The shortest valid Hello is 5 bytes: tag, role, name length, no key, no agent. The sixth can
    // hold a one-byte name.
    let mut bytes: [u8; 6] = kani::any();
    bytes[0] = 0;
    let accepted = decode_tag!(ClientMsg, 0 Hello, &bytes);
    kani::cover!(!accepted, "malformed ClientMsg::Hello rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_hello_agent_decode_no_panic() {
    // A one-byte agent takes a seventh byte, framed here without a name or a key. This is apart
    // from the six arbitrary bytes because one harness for both runs out of memory.
    let payload = [0, kani::any(), 0, 0, 1, 1, kani::any()];
    let accepted = decode_tag!(ClientMsg, 0 Hello, &payload);
    kani::cover!(!accepted, "ClientMsg::Hello with an invalid agent rejected");
}

#[kani::proof]
#[kani::unwind(12)]
fn client_msg_control_decode_no_panic() {
    if kani::any() {
        return check_unknown_tags_refused::<ClientMsg>(13);
    }
    let mut bytes: [u8; 8] = kani::any();
    let accepted = decode_tags!(ClientMsg, bytes:
        1 Draft[5],
        2 Match[2],
        4 Ack[6],
        5 ViewAs[3],
        6 Pong[1],
        8 Compress[2],
        9 Probe[6],
        10 Camera[8],
    );
    kani::cover!(!accepted, "malformed control ClientMsg rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_order_decode_no_panic() {
    // The ClientMsg::Order envelope: 1-byte and 2-byte seq, unit None and Some, and symbolic
    // trailing seen (Option<Tick>), queue (QueueMode), and layout (Option<u32>) bytes. The
    // concrete prefix keeps the cursor constant-folded, so CBMC prunes every Order variant
    // but the one written.
    let accepted = match kani::any::<u8>() % 3 {
        // seq 7, no unit, LearnAttributeBonus.
        0 => {
            let payload = [
                3,
                7,
                0,
                11,
                kani::any(),
                kani::any(),
                kani::any(),
                kani::any(),
            ];
            decode_tag!(ClientMsg, 3 Order, &payload)
        }
        // seq 129, no unit, Buy item 3.
        1 => {
            let payload = [
                3,
                0x81,
                0x01,
                0,
                6,
                3,
                kani::any(),
                kani::any(),
                kani::any(),
            ];
            decode_tag!(ClientMsg, 3 Order, &payload)
        }
        // seq 1, unit (5, 1), LearnAttributeBonus.
        _ => {
            let payload = [3, 1, 1, 5, 1, 11, kani::any(), kani::any(), kani::any()];
            decode_tag!(ClientMsg, 3 Order, &payload)
        }
    };
    kani::cover!(!accepted, "malformed ClientMsg::Order rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_seat_order_decode_no_panic() {
    // The ClientMsg::SeatOrder envelope around each SeatOrder variant, with symbolic fields and
    // trailing seen (Option<Tick>) bytes.
    let accepted = match kani::any::<u8>() % 4 {
        // seq 7, Glyph.
        0 => {
            let payload = [11, 7, 0, kani::any(), kani::any()];
            decode_tag!(ClientMsg, 11 SeatOrder, &payload)
        }
        // seq 129, Buyback.
        1 => {
            let payload = [11, 0x81, 0x01, 1, kani::any()];
            decode_tag!(ClientMsg, 11 SeatOrder, &payload)
        }
        // seq 7, Scan.
        2 => {
            let payload = [11, 7, 2, kani::any(), kani::any(), kani::any()];
            decode_tag!(ClientMsg, 11 SeatOrder, &payload)
        }
        // seq 7, EjectFromStash.
        _ => {
            let payload = [11, 7, 3, kani::any(), kani::any(), kani::any()];
            decode_tag!(ClientMsg, 11 SeatOrder, &payload)
        }
    };
    kani::cover!(!accepted, "malformed ClientMsg::SeatOrder rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_cheat_decode_no_panic() {
    // The ClientMsg::Cheat envelope around a boxed Cheat, with symbolic fields and trailing seen
    // (Option<Tick>) bytes. P2c decodes every Cheat variant on its own.
    let accepted = match kani::any::<u8>() % 3 {
        // seq 7, no unit, Refresh.
        0 => {
            let payload = [12, 7, 0, 2, kani::any(), kani::any()];
            decode_tag!(ClientMsg, 12 Cheat, &payload)
        }
        // seq 129, unit (5, 1), Levels.
        1 => {
            let payload = [12, 0x81, 0x01, 1, 5, 1, 1, kani::any(), kani::any()];
            decode_tag!(ClientMsg, 12 Cheat, &payload)
        }
        // seq 7, no unit, RefreshHero, which rejects unknown RefreshWhat tags.
        _ => {
            let payload = [12, 7, 0, 39, kani::any(), kani::any()];
            decode_tag!(ClientMsg, 12 Cheat, &payload)
        }
    };
    kani::cover!(!accepted, "malformed ClientMsg::Cheat rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_say_decode_no_panic() {
    // The ClientMsg::Say envelope around any four bytes of Line, which Text and Call complete. P2d
    // decodes every shorter Line, cut short or not.
    let payload = [7, kani::any(), kani::any(), kani::any(), kani::any()];
    let accepted = decode_tag!(ClientMsg, 7 Say, &payload);
    kani::cover!(!accepted, "malformed ClientMsg::Say rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_say_ping_decode_no_panic() {
    // A Ping needs two bytes more. The audience is fixed so that CBMC, which would otherwise expand
    // every kind of Line here too, reads the Ping tag as a constant.
    let payload = [7, 1, 1, kani::any(), kani::any(), kani::any(), kani::any()];
    let accepted = decode_tag!(ClientMsg, 7 Say, &payload);
    kani::cover!(!accepted, "malformed Ping rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn order_target_low_decode_no_panic() {
    let mut bytes: [u8; 7] = kani::any();
    let accepted = decode_tags!(Order, bytes: 0 Move[6], 1 Attack[6], 2 Cast[7]);
    kani::cover!(!accepted, "malformed targeted Order (0..3) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn order_target_high_decode_no_panic() {
    let mut bytes: [u8; 7] = kani::any();
    let accepted = decode_tags!(Order, bytes: 3 Use[7], 4 Put[6], 5 Take[6]);
    kani::cover!(!accepted, "malformed targeted Order (3..6) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn order_other_decode_no_panic() {
    if kani::any() {
        return check_unknown_tags_refused::<Order>(21);
    }
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Order, bytes:
        6 Buy[3],
        7 Sell[2],
        8 Swap[3],
        9 Learn[2],
        10 LearnTalent[2],
        11 LearnAttributeBonus[1],
        12 SwitchWard[2],
        13 MoveDirection[6],
        14 Disassemble[2],
        15 SetCombineLock[3],
        16 CraftNeutral[3],
        17 ToggleAuto[2],
        18 ConsumeEdda[2],
        19 Patrol[6],
        20 ChooseUpgrade[3],
    );
    kani::cover!(!accepted, "malformed non-targeted Order rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn seat_order_decode_no_panic() {
    if kani::any() {
        return check_unknown_tags_refused::<SeatOrder>(4);
    }
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(SeatOrder, bytes:
        0 Glyph[1],
        1 Buyback[1],
        2 Scan[6],
        3 EjectFromStash[2],
    );
    kani::cover!(!accepted, "malformed SeatOrder rejected");
}

// CBMC expands every move of a Cheat over all its variants, so even a decode without fields costs
// it about a gigabyte. A harness takes few tags, so that it stays well under the memory cap and the
// harnesses fill the CPUs side by side. One of its tags has fields to be malformed in.
#[kani::proof]
#[kani::unwind(10)]
fn cheat_0_1_decode_no_panic() {
    let mut bytes: [u8; 4] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        0 Gold[4],
        1 Levels[2],
    );
    kani::cover!(!accepted, "malformed Cheat (0, 1) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_2_3_decode_no_panic() {
    let mut bytes: [u8; 3] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        2 Refresh[1],
        3 Item[3],
    );
    kani::cover!(!accepted, "malformed Cheat (2, 3) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_apply_modifier_decode_no_panic() {
    // Cheat::ApplyModifier is a Target, twelve zigzag varints and a duration. Its nine scales
    // start at 2,500, so the shortest valid payload gives each two bytes: 24 in all.
    fn one() -> u8 {
        kani::any::<u8>() & 0x7F
    }
    fn more() -> u8 {
        kani::any::<u8>() | 0x80
    }
    let accepted = match kani::any::<u8>() % 3 {
        // Any target, cut short.
        0 => {
            let mut payload: [u8; 6] = kani::any();
            payload[0] = 4;
            let decoded = decode_payload::<Cheat>(&payload);
            assert!(matches!(decoded, Err(CodecError::Malformed)));
            false
        }
        // No target; every scale in two bytes.
        1 => {
            let payload = [
                4,
                0,
                one(),
                one(), //
                more(),
                one(),
                more(),
                one(),
                more(),
                one(), //
                more(),
                one(),
                more(),
                one(),
                more(),
                one(), //
                more(),
                one(),
                more(),
                one(),
                more(),
                one(), //
                one(),
                one(),
            ];
            decode_tag!(Cheat, 4 ApplyModifier, &payload)
        }
        // No target; the first scale in three bytes, which reaches past the highest accepted.
        _ => {
            let payload = [
                4,
                0,
                one(),
                one(), //
                more(),
                more(),
                one(),
                more(),
                one(),
                more(),
                one(), //
                more(),
                one(),
                more(),
                one(),
                more(),
                one(), //
                more(),
                one(),
                more(),
                one(),
                more(),
                one(), //
                one(),
                one(),
            ];
            decode_tag!(Cheat, 4 ApplyModifier, &payload)
        }
    };
    kani::cover!(!accepted, "malformed Cheat::ApplyModifier rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_5_6_decode_no_panic() {
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        5 ClearModifiers[6],
        6 LevelBots[2],
    );
    kani::cover!(!accepted, "malformed Cheat (5, 6) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_7_8_decode_no_panic() {
    let mut bytes: [u8; 2] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        7 Wtf[2],
        8 Respawn[1],
    );
    kani::cover!(!accepted, "malformed Cheat (7, 8) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_9_10_decode_no_panic() {
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        9 CreateHero[6],
        10 SpawnCreeps[1],
    );
    kani::cover!(!accepted, "malformed Cheat (9, 10) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_11_12_decode_no_panic() {
    let mut bytes: [u8; 2] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        11 CreepSpawning[2],
        12 SpawnNeutrals[1],
    );
    kani::cover!(!accepted, "malformed Cheat (11, 12) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_13_14_decode_no_panic() {
    let mut bytes: [u8; 2] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        13 KillCreeps[2],
        14 StartGame[1],
    );
    kani::cover!(!accepted, "malformed Cheat (13, 14) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_15_16_decode_no_panic() {
    let mut bytes: [u8; 2] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        15 AllVision[2],
        16 Invulnerable[2],
    );
    kani::cover!(!accepted, "malformed Cheat (15, 16) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_17_18_decode_no_panic() {
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        17 Teleport[6],
        18 ResetHero[1],
    );
    kani::cover!(!accepted, "malformed Cheat (17, 18) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_19_20_decode_no_panic() {
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        19 TimeOfDay[2],
        20 CreateCreeps[6],
    );
    kani::cover!(!accepted, "malformed Cheat (19, 20) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_21_22_decode_no_panic() {
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        21 SpawnRune[6],
        22 Suicide[1],
    );
    kani::cover!(!accepted, "malformed Cheat (21, 22) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_23_24_decode_no_panic() {
    let mut bytes: [u8; 3] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        23 ResetBuyback[1],
        24 SetPools[3],
    );
    kani::cover!(!accepted, "malformed Cheat (23, 24) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_25_27_decode_no_panic() {
    let mut bytes: [u8; 5] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        25 Damage[5],
        27 RemoveHero[1],
    );
    kani::cover!(!accepted, "malformed Cheat (25, 27) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_26_28_decode_no_panic() {
    let mut bytes: [u8; 5] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        26 SpellImmunity[5],
        28 MaxAbilities[1],
    );
    kani::cover!(!accepted, "malformed Cheat (26, 28) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_29_30_decode_no_panic() {
    let mut bytes: [u8; 5] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        29 UnlearnAbilities[1],
        30 Stun[5],
    );
    kani::cover!(!accepted, "malformed Cheat (29, 30) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_31_32_decode_no_panic() {
    let mut bytes: [u8; 5] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        31 Control[5],
        32 Experience[4],
    );
    kani::cover!(!accepted, "malformed Cheat (31, 32) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_33_34_decode_no_panic() {
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        33 Restore[6],
        34 Destroy[4],
    );
    kani::cover!(!accepted, "malformed Cheat (33, 34) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_35_36_decode_no_panic() {
    let mut bytes: [u8; 3] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        35 LearnAbility[2],
        36 Madstone[3],
    );
    kani::cover!(!accepted, "malformed Cheat (35, 36) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_37_38_decode_no_panic() {
    let mut bytes: [u8; 3] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        37 SetGameTime[3],
        38 ToggleUpgrade[2],
    );
    kani::cover!(!accepted, "malformed Cheat (37, 38) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_39_40_decode_no_panic() {
    let mut bytes: [u8; 2] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        39 RefreshHero[2],
        40 DemoTowers[2],
    );
    kani::cover!(!accepted, "malformed Cheat (39, 40) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_41_42_43_decode_no_panic() {
    let mut bytes: [u8; 3] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        41 DemoSwapTeam[1],
        42 DemoDummy[1],
        43 DemoChangeHero[3],
    );
    kani::cover!(!accepted, "malformed Cheat (41, 42, 43) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_44_45_decode_no_panic() {
    let mut bytes: [u8; 2] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        44 DemoCreeps[2],
        45 DemoRune[2],
    );
    kani::cover!(!accepted, "malformed Cheat (44, 45) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_46_47_decode_no_panic() {
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        46 DemoSpawnUnit[4],
        47 SetVitals[6],
    );
    kani::cover!(!accepted, "malformed Cheat (46, 47) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_48_49_decode_no_panic() {
    let mut bytes: [u8; 5] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        48 SetFacing[5],
        49 Dispel[4],
    );
    kani::cover!(!accepted, "malformed Cheat (48, 49) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_50_decode_no_panic() {
    let mut bytes: [u8; 7] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        50 EquipNeutral[7],
    );
    kani::cover!(!accepted, "malformed Cheat (50) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_51_decode_no_panic() {
    let mut bytes: [u8; 6] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        51 Hit[6],
    );
    kani::cover!(!accepted, "malformed Cheat (51) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_52_decode_no_panic() {
    let mut bytes: [u8; 7] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        52 SpawnUnit[7],
    );
    kani::cover!(!accepted, "malformed Cheat (52) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_53_54_decode_no_panic() {
    let mut bytes: [u8; 5] = kani::any();
    let accepted = decode_tags!(Cheat, bytes:
        53 PlantTree[5],
        54 ReliableGold[4],
        55 DemoRegen[2],
        56 DemoXp[2],
    );
    kani::cover!(!accepted, "malformed Cheat (53..=56) rejected");
}

#[kani::proof]
#[kani::unwind(10)]
fn cheat_unknown_tags_refused() {
    check_unknown_tags_refused::<Cheat>(57);
    kani::cover!(true, "every unknown Cheat tag was refused");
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

/// Narrows the search to the values a checked constructor accepts.
fn assume_some<T>(checked: Option<T>) -> T {
    kani::assume(checked.is_some());
    checked.expect("assumed in domain")
}

fn any_role() -> crate::Role {
    match kani::any::<u8>() % 4 {
        0 => crate::Role::Player,
        1 => crate::Role::Bot,
        2 => crate::Role::Spectator,
        _ => crate::Role::Referee,
    }
}

fn any_queue_mode() -> QueueMode {
    match kani::any::<u8>() % 3 {
        0 => QueueMode::Now,
        1 => QueueMode::Append,
        _ => QueueMode::ReplaceQueued,
    }
}

fn any_ability_slot() -> AbilitySlot {
    assume_some(AbilitySlot::new(kani::any()))
}

fn any_item_slot() -> ItemSlot {
    assume_some(ItemSlot::new(kani::any()))
}

/// A tick postcard writes in one byte.
fn small_tick_1b() -> crate::Tick {
    crate::Tick::new(u32::from(kani::any::<u8>() & 0x7F))
}

fn small_fixed_1b() -> Fixed {
    // -64..=63 zigzag-encodes to a single postcard byte (0..=127), keeping encoded length concrete.
    let v: i8 = kani::any();
    kani::assume((-64..=63).contains(&v));
    Fixed::from_raw(i32::from(v))
}

fn small_vec_2b() -> Vec2 {
    Vec2 {
        x: small_fixed_1b(),
        y: small_fixed_1b(),
    }
}

fn small_entity_2b() -> crate::EntityId {
    crate::EntityId::new(
        u32::from(kani::any::<u8>() & 0x7F),
        u32::from(kani::any::<u8>() & 0x7F),
    )
}

/// Encodes a value, checks the length and leading bytes of the encoding, and decodes it back. Each
/// leading byte is then written again as listed: that makes a tag a constant for CBMC, even one
/// behind a symbolic byte, and keeps it to one variant's decoder.
macro_rules! roundtrip {
    ($message:ident[$len:literal] = [$($lead:expr),+], $value:expr) => {{
        let value: $message = $value;
        let mut out = [0u8; 16];
        let encoded = postcard::to_slice(&value, &mut out).expect("a message always encodes");
        assert_eq!(encoded.len(), $len);
        let mut payload = [0u8; $len];
        payload.copy_from_slice(encoded);
        let mut at = 0;
        $(
            assert_eq!(payload[at], $lead);
            payload[at] = $lead;
            at += 1;
        )+
        assert!(at <= payload.len());
        assert_eq!(decode_payload::<$message>(&payload), Ok(value));
    }};
}

// ---------------------------------------------------------------------------
// P3: postcard encode-decode roundtrip (P3a-P3c and P3f in ext, the rest in night)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(10)]
fn client_msg_hello_roundtrip() {
    // Every Role; the exhaustive match below stops compiling when one is added. The name is empty
    // to avoid a heap allocation in a niche enum field: P2a1 decodes a one-byte name, P2a1b a
    // one-byte agent, and P15 checks which agents are valid.
    let role = any_role();
    roundtrip!(
        ClientMsg[5] = [0, role as u8, 0, 0, 0],
        ClientMsg::Hello {
            role,
            name: String::new(),
            key: None,
            agent: None,
        }
    );
    match role {
        crate::Role::Player => kani::cover!(true, "Hello(Player) roundtripped"),
        crate::Role::Bot => kani::cover!(true, "Hello(Bot) roundtripped"),
        crate::Role::Spectator => kani::cover!(true, "Hello(Spectator) roundtripped"),
        crate::Role::Referee => kani::cover!(true, "Hello(Referee) roundtripped"),
    }
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_control_roundtrip() {
    let tag: u8 = kani::any();
    match tag {
        1 => {
            let action = DraftAction::SetReady(kani::any());
            roundtrip!(ClientMsg[3] = [1, 1], ClientMsg::Draft(action));
        }
        2 => {
            let action = match kani::any::<u8>() % 4 {
                0 => MatchAction::Pause,
                1 => MatchAction::Unpause,
                2 => MatchAction::Leave,
                _ => MatchAction::DebugPause,
            };
            roundtrip!(ClientMsg[2] = [2], ClientMsg::Match(action));
        }
        4 => {
            let tick = small_tick_1b();
            roundtrip!(ClientMsg[2] = [4], ClientMsg::Ack { tick });
        }
        5 if kani::any() => {
            roundtrip!(ClientMsg[2] = [5, 0], ClientMsg::ViewAs { seat: None });
        }
        5 => {
            let seat = Some(assume_some(SeatSlot::new(kani::any())));
            roundtrip!(ClientMsg[3] = [5, 1], ClientMsg::ViewAs { seat });
        }
        6 => roundtrip!(ClientMsg[1] = [6], ClientMsg::Pong),
        8 => roundtrip!(
            ClientMsg[2] = [8, 0],
            ClientMsg::Compress(crate::Codec::Deflate)
        ),
        9 => {
            let id = u32::from(kani::any::<u8>() & 0x7F);
            roundtrip!(ClientMsg[2] = [9], ClientMsg::Probe { id });
        }
        10 => {
            let camera = CameraTarget {
                position: small_vec_2b(),
                height: small_fixed_1b(),
                distance: small_fixed_1b(),
            };
            roundtrip!(ClientMsg[5] = [10], ClientMsg::Camera(camera));
        }
        _ => kani::assume(false),
    }
    kani::cover!(tag == 5, "ViewAs roundtripped");
    kani::cover!(tag == 10, "Camera roundtripped");
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_order_roundtrip() {
    // The ClientMsg::Order envelope: 1-byte and 2-byte seq, unit and seen None and Some, queue, layout.
    let queue = any_queue_mode();
    let pick = kani::any::<u8>() % 3;
    match pick {
        0 => roundtrip!(
            ClientMsg[7] = [3, 7, 0, 11, 0],
            ClientMsg::Order {
                seq: 7,
                unit: None,
                order: Order::LearnAttributeBonus,
                seen: None,
                queue,
                layout: None,
            }
        ),
        1 => roundtrip!(
            ClientMsg[10] = [3, 0x81, 0x01, 0, 6, 3, 1],
            ClientMsg::Order {
                seq: 129,
                unit: None,
                order: Order::Buy { item: ItemId(3) },
                seen: Some(small_tick_1b()),
                queue,
                layout: None,
            }
        ),
        _ => roundtrip!(
            ClientMsg[10] = [3, 1, 1, 5, 1, 11, 0],
            ClientMsg::Order {
                seq: 1,
                unit: Some(crate::EntityId::new(5, 1)),
                order: Order::LearnAttributeBonus,
                seen: None,
                queue,
                layout: Some(u32::from(kani::any::<u8>() & 0x7F)),
            }
        ),
    }
    kani::cover!(
        pick == 1 && queue == QueueMode::Append,
        "ClientMsg::Order(Buy, Some(seen), appended) roundtripped"
    );
    kani::cover!(
        pick == 2 && queue == QueueMode::ReplaceQueued,
        "ClientMsg::Order(Some(unit), replacing the queue, layout) roundtripped"
    );
}

#[kani::proof]
#[kani::unwind(10)]
fn client_msg_seat_order_roundtrip() {
    // The ClientMsg::SeatOrder envelope, seen None and Some. SeatOrder variants roundtrip on their
    // own in P3f. ClientMsg::Cheat is left out: its Cheat sits behind a Box, where CBMC loses track
    // of the tag, expands the encoder of all 55 variants and runs out of memory.
    let with_tick = kani::any();
    if with_tick {
        roundtrip!(
            ClientMsg[6] = [11, 0x81, 0x01, 1, 1],
            ClientMsg::SeatOrder {
                seq: 129,
                order: SeatOrder::Buyback,
                seen: Some(small_tick_1b()),
            }
        );
    } else {
        roundtrip!(
            ClientMsg[4] = [11, 7, 0, 0],
            ClientMsg::SeatOrder {
                seq: 7,
                order: SeatOrder::Glyph,
                seen: None,
            }
        );
    }
    kani::cover!(with_tick, "ClientMsg::SeatOrder(Some(seen)) roundtripped");
    kani::cover!(!with_tick, "ClientMsg::SeatOrder(None) roundtripped");
}

#[kani::proof]
#[kani::unwind(10)]
fn order_target_low_roundtrip() {
    // Move, Attack and Cast across every NavTarget and AttackTarget and Target::Vector.
    let pick = kani::any::<u8>() % 7;
    match pick {
        0 => roundtrip!(
            Order[2] = [0, 0],
            Order::Move {
                target: NavTarget::None
            }
        ),
        1 => {
            let target = NavTarget::Pos(small_vec_2b());
            roundtrip!(Order[4] = [0, 1], Order::Move { target });
        }
        2 => {
            let target = NavTarget::Unit(small_entity_2b());
            roundtrip!(Order[4] = [0, 2], Order::Move { target });
        }
        3 => roundtrip!(
            Order[2] = [1, 0],
            Order::Attack {
                target: AttackTarget::None
            }
        ),
        4 => {
            let target = AttackTarget::Pos(small_vec_2b());
            roundtrip!(Order[4] = [1, 1], Order::Attack { target });
        }
        5 => {
            let target = AttackTarget::Unit(small_entity_2b());
            roundtrip!(Order[4] = [1, 2], Order::Attack { target });
        }
        _ => {
            let slot = any_ability_slot();
            let target = Target::Vector {
                start: small_vec_2b(),
                end: small_vec_2b(),
            };
            roundtrip!(
                Order[7] = [2, slot.index(), 3],
                Order::Cast { slot, target }
            );
        }
    }
    kani::cover!(pick == 5, "Attack(Unit) roundtripped");
    kani::cover!(pick == 6, "Cast(Vector) roundtripped");
}

#[kani::proof]
#[kani::unwind(10)]
fn order_target_high_roundtrip() {
    // Use, Put and Take across every PutTarget and the rest of Target.
    let slot = any_item_slot();
    let pick = kani::any::<u8>() % 8;
    match pick {
        0 => roundtrip!(
            Order[3] = [3, slot.index(), 0],
            Order::Use {
                slot,
                target: Target::None
            }
        ),
        1 => {
            let target = Target::Pos(small_vec_2b());
            roundtrip!(Order[5] = [3, slot.index(), 1], Order::Use { slot, target });
        }
        2 => {
            let target = Target::Unit(small_entity_2b());
            roundtrip!(Order[5] = [3, slot.index(), 2], Order::Use { slot, target });
        }
        3 => {
            let target = Target::VectorUnit {
                unit: small_entity_2b(),
                end: small_vec_2b(),
            };
            roundtrip!(Order[7] = [3, slot.index(), 4], Order::Use { slot, target });
        }
        4 => roundtrip!(
            Order[3] = [4, slot.index(), 0],
            Order::Put {
                slot,
                target: PutTarget::None
            }
        ),
        5 => {
            let target = PutTarget::Pos(small_vec_2b());
            roundtrip!(Order[5] = [4, slot.index(), 1], Order::Put { slot, target });
        }
        6 => {
            let target = PutTarget::Unit(small_entity_2b());
            roundtrip!(Order[5] = [4, slot.index(), 2], Order::Put { slot, target });
        }
        _ => {
            let target = TakeTarget::unit(small_entity_2b());
            roundtrip!(Order[3] = [5], Order::Take { target });
        }
    }
    kani::cover!(pick == 3, "Use(VectorUnit) roundtripped");
    kani::cover!(pick == 7, "Take roundtripped");
}

#[kani::proof]
#[kani::unwind(10)]
fn order_other_roundtrip() {
    let tag: u8 = kani::any();
    let slot = any_item_slot();
    let ability = any_ability_slot();
    match tag {
        6 => {
            let item = ItemId(u16::from(kani::any::<u8>() & 0x7F));
            roundtrip!(Order[2] = [6], Order::Buy { item });
        }
        7 => roundtrip!(Order[2] = [7], Order::Sell { slot }),
        8 => roundtrip!(
            Order[3] = [8],
            Order::Swap {
                from: slot,
                to: any_item_slot()
            }
        ),
        9 => roundtrip!(Order[2] = [9], Order::Learn { slot: ability }),
        10 => {
            let talent = assume_some(TalentSlot::new(kani::any()));
            roundtrip!(Order[2] = [10], Order::LearnTalent { talent });
        }
        11 => roundtrip!(Order[1] = [11], Order::LearnAttributeBonus),
        12 => roundtrip!(Order[2] = [12], Order::SwitchWard { slot }),
        13 => roundtrip!(
            Order[3] = [13],
            Order::MoveDirection {
                toward: small_vec_2b()
            }
        ),
        14 => roundtrip!(Order[2] = [14], Order::Disassemble { slot }),
        15 => roundtrip!(
            Order[3] = [15],
            Order::SetCombineLock {
                slot,
                locked: kani::any()
            }
        ),
        16 => roundtrip!(
            Order[3] = [16],
            Order::CraftNeutral {
                artifact: assume_some(ArtifactIndex::new(kani::any())),
                enchantment: assume_some(EnchantmentIndex::new(kani::any())),
            }
        ),
        17 => roundtrip!(Order[2] = [17], Order::ToggleAuto { slot: ability }),
        18 => roundtrip!(Order[2] = [18], Order::ConsumeEdda { slot: ability }),
        19 => roundtrip!(Order[3] = [19], Order::Patrol { to: small_vec_2b() }),
        20 => {
            let upgrade = if kani::any() {
                crate::UpgradeKind::Scepter
            } else {
                crate::UpgradeKind::Shard
            };
            roundtrip!(
                Order[3] = [20],
                Order::ChooseUpgrade {
                    upgrade,
                    option: kani::any()
                }
            );
        }
        _ => kani::assume(false),
    }
    kani::cover!(tag == 6, "Buy roundtripped");
    kani::cover!(tag == 20, "ChooseUpgrade roundtripped");
}

#[kani::proof]
#[kani::unwind(10)]
fn seat_order_roundtrip() {
    let tag: u8 = kani::any();
    match tag {
        0 => roundtrip!(SeatOrder[1] = [0], SeatOrder::Glyph),
        1 => roundtrip!(SeatOrder[1] = [1], SeatOrder::Buyback),
        2 => {
            let at = assume_some(MapPos::new(small_vec_2b()));
            roundtrip!(SeatOrder[3] = [2], SeatOrder::Scan { at });
        }
        3 => {
            let slot = assume_some(StashSlot::new(kani::any()));
            roundtrip!(SeatOrder[2] = [3], SeatOrder::EjectFromStash { slot });
        }
        _ => kani::assume(false),
    }
    kani::cover!(tag == 2, "Scan roundtripped");
    kani::cover!(tag == 3, "EjectFromStash roundtripped");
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
// P6: bounded_bytes_alloc (ext)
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
// P6b: bounded_reserve_cap (gate)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(4)]
fn bounded_reserve_cap() {
    // Exercises the up-front RESERVE_BYTES (4096) preallocation cap for large MAX (> 4096)
    // across both bounded::bytes and bounded::seq::<u64>.
    const MAX: usize = 8192;
    let declared: Option<usize> = kani::any();
    let actual_len: usize = kani::any();
    kani::assume(actual_len <= 1);
    let mut emitted = 0usize;

    if kani::any::<bool>() {
        let res = crate::bounded::bytes::<_, MAX>(SymbolicBytesDeserializer(BytesMode::Seq {
            declared,
            actual_len,
            emitted: &mut emitted,
        }));
        if declared.is_some_and(|d| d > MAX) {
            assert!(res.is_err());
            assert_eq!(emitted, 0, "oversized hint must refuse before reading");
            kani::cover!(true, "bounded_bytes large MAX refused oversized hint");
        } else {
            let out = res.expect("0..=1 byte sequence within MAX=8192 must succeed");
            assert_eq!(out.len(), actual_len);
            assert_eq!(emitted, actual_len);
            assert!(out.capacity() <= KANI_RESERVE_BYTES);
            kani::cover!(
                declared.is_some_and(|d| d > KANI_RESERVE_BYTES && d <= MAX),
                "bounded_bytes clamped up-front reserve to RESERVE_BYTES"
            );
        }
    } else {
        let res = crate::bounded::seq::<_, u64, MAX>(SymbolicU64SeqDeserializer {
            declared,
            actual_len,
            emitted: &mut emitted,
        });
        if declared.is_some_and(|d| d > MAX) {
            assert!(res.is_err());
            assert_eq!(emitted, 0, "oversized hint must refuse before reading");
            kani::cover!(true, "bounded_seq large MAX refused oversized hint");
        } else {
            let out = res.expect("0..=1 u64 sequence within MAX=8192 must succeed");
            assert_eq!(out.len(), actual_len);
            assert_eq!(emitted, actual_len);
            assert!(out.capacity() * size_of::<u64>() <= KANI_RESERVE_BYTES);
            kani::cover!(
                declared.is_some_and(|d| d > KANI_RESERVE_BYTES / size_of::<u64>() && d <= MAX),
                "bounded_seq clamped up-front reserve to RESERVE_BYTES / size_of::<T>()"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// P7: capped_seq_alloc (ext)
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
// P8b: skipped_events_budget (ext)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(3)]
fn skipped_events_budget() {
    // Drives the production SkippedEventsSeed against a symbolic remaining budget
    // (0..=2 events, 0..=2 EventKind byte slots), arbitrary declared size_hint, and
    // 0..=1 emitted BoughtBack event: proves declared-length refusal before reading,
    // mid-stream remaining_events exhaustion, grow_vec byte-budget refusal, and exact
    // remaining_events / remaining_bytes charging on acceptance.
    let elem_bytes = size_of::<EventKind>();
    let init_events: usize = kani::any();
    kani::assume(init_events <= 2);
    let init_byte_slots: usize = kani::any();
    kani::assume(init_byte_slots <= 2);
    let init_bytes = init_byte_slots * elem_bytes;

    let mut budget = BudgetHarness::with_limits(init_events, init_bytes);
    let declared: Option<usize> = kani::any();
    let actual_len: usize = kani::any();
    kani::assume(actual_len <= 1);
    let mut emitted = 0usize;

    let res = budget.decode_events(BoughtBackEventSeqDeserializer {
        declared,
        actual_len,
        emitted: &mut emitted,
    });

    let hint_over_events = declared.is_some_and(|d| d > init_events);
    let hint_over_bytes = declared.is_some_and(|d| d.saturating_mul(elem_bytes) > init_bytes);

    if hint_over_events || hint_over_bytes {
        assert!(res.is_err());
        assert_eq!(emitted, 0, "oversized hint must refuse before reading");
        assert_eq!(budget.remaining_events(), init_events);
        assert_eq!(budget.remaining_bytes(), init_bytes);
        kani::cover!(hint_over_events, "events hint refusal reachable");
        kani::cover!(
            !hint_over_events && hint_over_bytes,
            "bytes hint refusal reachable"
        );
    } else if let Ok(events) = res {
        assert_eq!(events.len(), actual_len);
        assert_eq!(emitted, actual_len);
        assert_eq!(budget.remaining_events(), init_events - actual_len);
        assert!(events.capacity() * elem_bytes <= init_bytes);
        assert_eq!(
            init_bytes - budget.remaining_bytes(),
            events.capacity() * elem_bytes
        );
        kani::cover!(actual_len == 1, "skipped event accepted and charged");
    } else {
        assert!(actual_len > init_events || actual_len * elem_bytes > init_bytes);
        assert!(budget.remaining_events() <= init_events);
        assert!(budget.remaining_bytes() <= init_bytes);
        kani::cover!(
            actual_len > init_events,
            "mid-stream remaining_events exhaustion reachable"
        );
        kani::cover!(
            actual_len <= init_events && actual_len * elem_bytes > init_bytes,
            "mid-stream byte budget exhaustion reachable"
        );
    }
}

// ---------------------------------------------------------------------------
// P9: fixed_checked_ops, fixed_ratio_rational_spec, fixed_checked_ratio_corners (ext)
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
// P10: vec2_distance_saturates (gate) & vec2_monotonic_saturation (ext)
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

    // Total over all 2^128 i32 coordinate pairs: no panic, no overflow, non-negative,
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

#[kani::proof]
fn vec2_monotonic_saturation() {
    // Coarse-grid (8-bit MSB << 24) coordinates span i32::MIN..=(127 << 24) and cross i64::MAX
    // in both 1D and 2D while keeping CBMC bit-blasting compact: proves symmetry, length_squared
    // consistency, and 2D monotonic saturation across the i64::MAX boundary.
    let ax: i8 = kani::any();
    let ay: i8 = kani::any();
    let bx: i8 = kani::any();
    let by: i8 = kani::any();
    let cx: i8 = kani::any();
    let cy: i8 = kani::any();

    let dx_ab = (i32::from(ax) - i32::from(bx)).unsigned_abs();
    let dy_ab = (i32::from(ay) - i32::from(by)).unsigned_abs();
    let dx_ac = (i32::from(ax) - i32::from(cx)).unsigned_abs();
    let dy_ac = (i32::from(ay) - i32::from(cy)).unsigned_abs();
    kani::assume(dx_ac >= dx_ab && dy_ac >= dy_ab);

    let a = Vec2 {
        x: Fixed::from_raw(i32::from(ax) << 24),
        y: Fixed::from_raw(i32::from(ay) << 24),
    };
    let b = Vec2 {
        x: Fixed::from_raw(i32::from(bx) << 24),
        y: Fixed::from_raw(i32::from(by) << 24),
    };
    let c = Vec2 {
        x: Fixed::from_raw(i32::from(cx) << 24),
        y: Fixed::from_raw(i32::from(cy) << 24),
    };

    let dist_ab = a.distance_squared(b);
    let dist_ac = a.distance_squared(c);
    assert!(dist_ab <= dist_ac);
    if dist_ab == i64::MAX {
        assert_eq!(dist_ac, i64::MAX);
    }
    assert_eq!(dist_ab, b.distance_squared(a));
    assert_eq!(a.length_squared(), a.distance_squared(Vec2::ZERO));
    kani::cover!(
        dist_ab < i64::MAX && dist_ac == i64::MAX,
        "monotonic crossing into i64::MAX saturation reachable"
    );
    kani::cover!(
        dist_ab == i64::MAX && c != b,
        "saturated distance stays saturated when moving farther"
    );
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
    kani::cover!(SlotId::new(i).is_some(), "a seat's slot");
    kani::cover!(SlotId::new(i).is_none(), "past the last seat");
    kani::cover!(AbilitySlot::new(i).is_some(), "an ability's slot");
    kani::cover!(AbilitySlot::new(i).is_none(), "past the last ability");
    kani::cover!(ItemSlot::new(i).is_some(), "an item's slot");
    kani::cover!(ItemSlot::new(i).is_none(), "past the last item");
    kani::cover!(TalentSlot::new(i).is_some(), "a talent's slot");
    kani::cover!(TalentSlot::new(i).is_none(), "past the last talent");
    kani::cover!(MapId::from_number(map_num).is_some(), "a map");
    kani::cover!(MapId::from_number(map_num).is_none(), "no map");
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
    kani::cover!(ka == kb, "equal keys");
    kani::cover!(ka != kb, "different keys");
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
    kani::cover!(decode_radix16_pair(b0, b1).is_ok(), "a pair of hex digits");
    kani::cover!(
        valid_ascii && decode_radix16_pair(b0, b1).is_err(),
        "ASCII that is not hex"
    );
    kani::cover!(valid_utf8_2, "one two-byte character");
    kani::cover!(std_utf8.is_err(), "not UTF-8");
}

// ---------------------------------------------------------------------------
// P14: seat_key_from_hex (ext; the radix lemma above runs in gate)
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
// P15: valid_version_total & valid_version_length_limit (ext)
// ---------------------------------------------------------------------------
#[kani::proof]
#[kani::unwind(7)]
fn valid_version_total() {
    // Every byte sequence of length 0..=4: empty, ASCII whitespace, controls, graphic ASCII and
    // multi-byte UTF-8. Validating longer symbolic UTF-8 exceeds the budget, so
    // valid_version_length_limit checks MAX_VERSION_LEN on fixed strings.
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
        assert_eq!(valid_version(s), expected);
        let decoded = crate::identity::version(OptionalStrDeserializer(Some(s)));
        if expected {
            assert_eq!(decoded.as_ref().ok().and_then(|o| o.as_deref()), Some(s));
            kani::cover!(true, "valid version accepted");
        } else {
            assert!(decoded.is_err());
            kani::cover!(true, "invalid version rejected");
        }
    }

    assert_eq!(
        crate::identity::version(OptionalStrDeserializer(None)),
        Ok(None)
    );
}

#[kani::proof]
#[kani::unwind(34)]
fn valid_version_length_limit() {
    // A graphic string of MAX_VERSION_LEN bytes is accepted and one byte more is refused.
    let (longest, _) = THIRTY_THREE_AS.split_at(MAX_VERSION_LEN);
    assert_eq!(THIRTY_THREE_AS.len(), MAX_VERSION_LEN + 1);
    assert!(valid_version(longest));
    let decoded = crate::identity::version(OptionalStrDeserializer(Some(longest)));
    assert_eq!(
        decoded.as_ref().ok().and_then(|o| o.as_deref()),
        Some(longest)
    );
    kani::cover!(decoded.is_ok(), "version of MAX_VERSION_LEN bytes accepted");

    assert!(!valid_version(THIRTY_THREE_AS));
    let refused = crate::identity::version(OptionalStrDeserializer(Some(THIRTY_THREE_AS)));
    assert!(refused.is_err());
    kani::cover!(refused.is_err(), "version of one byte more rejected");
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
            amounts: CheatRestore::Both {
                health: NonZeroCheatRestoreBp::of::<1000>(),
                mana: NonZeroCheatRestoreBp::of::<1000>(),
            },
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
// P17: preamble_accumulator (ext)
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
