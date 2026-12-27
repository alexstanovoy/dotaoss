//! Raw wire preamble and `.drp` replay header exchanged before any postcard decoding.
//!
//! Every live wire connection (TCP byte stream, first WebSocket binary message, or memory pipe)
//! sends `8B b"DOTAOSS1" || 32B BUILD_ID` (`PREAMBLE_LEN = 40`) in both directions.
//! Every `.drp` replay starts with a raw 56-byte [`ReplayHeader`] (`REPLAY_HEADER_LEN = 56`):
//! `8B b"DOTAOSSR" || 2B epoch || 2B minor || 12B id_counts || 32B build_id` before its
//! Zstandard stream or plain records.

use core::fmt;

use crate::{IdSpace, registered_count};

/// Byte length of the raw wire preamble (`8B magic || 32B BUILD_ID`).
pub const PREAMBLE_LEN: usize = 40;

/// Byte length of the raw `.drp` replay header
/// (`8B magic || 2B epoch || 2B minor || 6x2B id_counts || 32B build_id`).
pub const REPLAY_HEADER_LEN: usize = 56;

/// Magic bytes for a live wire connection preamble.
pub const WIRE_PREAMBLE_MAGIC: [u8; 8] = *b"DOTAOSS1";

/// Magic bytes for a `.drp` replay header.
pub const REPLAY_PREAMBLE_MAGIC: [u8; 8] = *b"DOTAOSSR";

/// Wire format revision: frozen structs, enums that grow only at the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WireRevision {
    pub epoch: u16,
    pub minor: u16,
}

impl WireRevision {
    /// Current frozen Protocol v2 revision.
    pub const CURRENT: Self = Self { epoch: 2, minor: 0 };

    /// Frozen structs, enums that grow at the end: a reader reads its own epoch up to its own minor.
    #[must_use]
    pub const fn reads(self, written: Self) -> bool {
        self.epoch == written.epoch && self.minor >= written.minor
    }
}

/// Registered ID table sizes in each of the six dense ID spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReplayIdCounts {
    pub heroes: u16,
    pub abilities: u16,
    pub items: u16,
    pub effects: u16,
    pub neutrals: u16,
    pub units: u16,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "const assert verifies each registered_count fits u16"
)]
const fn count_u16(space: IdSpace) -> u16 {
    let n = registered_count(space);
    assert!(n <= u16::MAX as usize);
    n as u16
}

impl ReplayIdCounts {
    /// Registered ID counts for this build.
    pub const CURRENT: Self = Self {
        heroes: count_u16(IdSpace::Hero),
        abilities: count_u16(IdSpace::Ability),
        items: count_u16(IdSpace::Item),
        effects: count_u16(IdSpace::Effect),
        neutrals: count_u16(IdSpace::Neutral),
        units: count_u16(IdSpace::Unit),
    };

    /// Whether a reader with `self` ID tables knows every ID that `written` may reference.
    #[must_use]
    pub const fn reads(self, written: Self) -> bool {
        self.heroes >= written.heroes
            && self.abilities >= written.abilities
            && self.items >= written.items
            && self.effects >= written.effects
            && self.neutrals >= written.neutrals
            && self.units >= written.units
    }
}

/// Raw 56-byte `.drp` replay header decoded before reading any postcard frame.
///
/// Compatibility is gated by `revision` and `ids` alone so rule/hero edits do not break existing
/// recordings; `build_id` is retained as provenance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ReplayHeader {
    pub revision: WireRevision,
    pub ids: ReplayIdCounts,
    pub build_id: [u8; 32],
}

impl ReplayHeader {
    /// Header for a `.drp` replay written by this build with the given `build_id` provenance.
    #[must_use]
    pub const fn current(build_id: [u8; 32]) -> Self {
        Self {
            revision: WireRevision::CURRENT,
            ids: ReplayIdCounts::CURRENT,
            build_id,
        }
    }
}

/// Why a raw 56-byte `.drp` replay header was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayHeaderError {
    /// Opening 8 bytes did not match [`REPLAY_PREAMBLE_MAGIC`].
    BadMagic([u8; 8]),
    /// Replay was written with an incompatible epoch or newer minor revision.
    IncompatibleRevision {
        reader: WireRevision,
        file: WireRevision,
    },
    /// Replay was written with larger ID tables than this build recognizes.
    UnknownIds {
        reader: ReplayIdCounts,
        file: ReplayIdCounts,
    },
}

impl fmt::Display for ReplayHeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic(_) => f.write_str("unexpected replay header magic"),
            Self::IncompatibleRevision { reader, file } => write!(
                f,
                "incompatible replay wire revision: file is {}.{}, reader supports {}.0..={}.{}",
                file.epoch, file.minor, reader.epoch, reader.epoch, reader.minor
            ),
            Self::UnknownIds { reader, file } => write!(
                f,
                "replay references newer ID tables ({file:?}) than this build supports ({reader:?})"
            ),
        }
    }
}

impl std::error::Error for ReplayHeaderError {}

/// Encodes a [`ReplayHeader`] into its raw 56-byte representation.
#[must_use]
#[expect(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "const fn loop over fixed literals into [u8; 56]"
)]
pub const fn encode_replay_header(header: ReplayHeader) -> [u8; REPLAY_HEADER_LEN] {
    let mut out = [0u8; REPLAY_HEADER_LEN];
    let mut i = 0;
    while i < 8 {
        out[i] = REPLAY_PREAMBLE_MAGIC[i];
        i += 1;
    }
    let words = [
        header.revision.epoch,
        header.revision.minor,
        header.ids.heroes,
        header.ids.abilities,
        header.ids.items,
        header.ids.effects,
        header.ids.neutrals,
        header.ids.units,
    ];
    let mut w = 0;
    while w < 8 {
        let le = words[w].to_le_bytes();
        out[8 + w * 2] = le[0];
        out[8 + w * 2 + 1] = le[1];
        w += 1;
    }
    let mut j = 0;
    while j < 32 {
        out[24 + j] = header.build_id[j];
        j += 1;
    }
    out
}

/// Decodes a raw 56-byte `.drp` replay header and checks its magic bytes.
#[expect(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "const fn loop over fixed literals from [u8; 56]"
)]
pub const fn decode_replay_header(
    bytes: &[u8; REPLAY_HEADER_LEN],
) -> Result<ReplayHeader, ReplayHeaderError> {
    let mut magic = [0u8; 8];
    let mut i = 0;
    while i < 8 {
        magic[i] = bytes[i];
        i += 1;
    }
    let mut same = true;
    let mut k = 0;
    while k < 8 {
        if magic[k] != REPLAY_PREAMBLE_MAGIC[k] {
            same = false;
        }
        k += 1;
    }
    if !same {
        return Err(ReplayHeaderError::BadMagic(magic));
    }
    let mut words = [0u16; 8];
    let mut w = 0;
    while w < 8 {
        words[w] = u16::from_le_bytes([bytes[8 + w * 2], bytes[8 + w * 2 + 1]]);
        w += 1;
    }
    let mut build_id = [0u8; 32];
    let mut j = 0;
    while j < 32 {
        build_id[j] = bytes[24 + j];
        j += 1;
    }
    Ok(ReplayHeader {
        revision: WireRevision {
            epoch: words[0],
            minor: words[1],
        },
        ids: ReplayIdCounts {
            heroes: words[2],
            abilities: words[3],
            items: words[4],
            effects: words[5],
            neutrals: words[6],
            units: words[7],
        },
        build_id,
    })
}

/// Decodes and checks a `.drp` replay header against the reader's revision and ID counts.
pub const fn check_replay_header(
    bytes: &[u8; REPLAY_HEADER_LEN],
    reader_revision: WireRevision,
    reader_ids: ReplayIdCounts,
) -> Result<ReplayHeader, ReplayHeaderError> {
    let header = match decode_replay_header(bytes) {
        Ok(header) => header,
        Err(err) => return Err(err),
    };
    if !reader_revision.reads(header.revision) {
        return Err(ReplayHeaderError::IncompatibleRevision {
            reader: reader_revision,
            file: header.revision,
        });
    }
    if !reader_ids.reads(header.ids) {
        return Err(ReplayHeaderError::UnknownIds {
            reader: reader_ids,
            file: header.ids,
        });
    }
    Ok(header)
}

/// Why a raw 40-byte preamble was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreambleError {
    /// The opening 8 bytes did not match the expected magic.
    BadMagic([u8; 8]),
    /// The magic matched, but the peer or replay was built with a different `BUILD_ID`.
    BuildMismatch { ours: [u8; 32], theirs: [u8; 32] },
}

impl fmt::Display for PreambleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadMagic(_) => f.write_str("unexpected preamble magic"),
            Self::BuildMismatch { ours, theirs } => write!(
                f,
                "build mismatch: peer has {}, this build has {} (build both from matching commits)",
                build_id_short_hex(theirs),
                build_id_short_hex(ours),
            ),
        }
    }
}

impl std::error::Error for PreambleError {}

/// Formats the first 6 bytes (12 lowercase hex characters) of a 32-byte `BUILD_ID`.
#[must_use]
pub fn build_id_short_hex(id: &[u8; 32]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        id[0], id[1], id[2], id[3], id[4], id[5]
    )
}

/// Derives the 64-bit little-endian fingerprint (`BUILD_FINGERPRINT`) from `BUILD_ID`.
#[must_use]
pub const fn build_fingerprint(id: [u8; 32]) -> u64 {
    u64::from_le_bytes([id[0], id[1], id[2], id[3], id[4], id[5], id[6], id[7]])
}

/// Encodes `magic || build_id` into a raw 40-byte preamble.
#[must_use]
#[expect(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "P1: const fn loop over fixed literals 0..8 and 0..32 into [u8; 40]"
)]
pub const fn encode_preamble(magic: [u8; 8], build_id: [u8; 32]) -> [u8; PREAMBLE_LEN] {
    let mut out = [0u8; PREAMBLE_LEN];
    let mut i = 0;
    while i < 8 {
        out[i] = magic[i];
        i += 1;
    }
    let mut j = 0;
    while j < 32 {
        out[8 + j] = build_id[j];
        j += 1;
    }
    out
}

/// Decodes a raw 40-byte preamble and verifies its 8-byte magic.
#[expect(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "P1: const fn loop over fixed literals 0..8 and 0..32 into [u8; 40]"
)]
pub const fn decode_preamble(
    bytes: &[u8; PREAMBLE_LEN],
    expected_magic: [u8; 8],
) -> Result<[u8; 32], PreambleError> {
    let mut magic = [0u8; 8];
    let mut i = 0;
    while i < 8 {
        magic[i] = bytes[i];
        i += 1;
    }
    let mut same = true;
    let mut k = 0;
    while k < 8 {
        if magic[k] != expected_magic[k] {
            same = false;
        }
        k += 1;
    }
    if !same {
        return Err(PreambleError::BadMagic(magic));
    }
    let mut build_id = [0u8; 32];
    let mut j = 0;
    while j < 32 {
        build_id[j] = bytes[8 + j];
        j += 1;
    }
    Ok(build_id)
}

/// Verifies a raw 40-byte preamble against both `expected_magic` and `expected_build`.
#[expect(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    reason = "P1: const fn loop over fixed literal 0..32 into [u8; 32]"
)]
pub const fn check_preamble(
    bytes: &[u8; PREAMBLE_LEN],
    expected_magic: [u8; 8],
    expected_build: [u8; 32],
) -> Result<(), PreambleError> {
    let theirs = match decode_preamble(bytes, expected_magic) {
        Ok(id) => id,
        Err(err) => return Err(err),
    };
    let mut same = true;
    let mut i = 0;
    while i < 32 {
        if theirs[i] != expected_build[i] {
            same = false;
        }
        i += 1;
    }
    if same {
        Ok(())
    } else {
        Err(PreambleError::BuildMismatch {
            ours: expected_build,
            theirs,
        })
    }
}

/// Outcome of feeding a chunk of bytes into [`PreambleAccumulator`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreambleStep {
    /// Fewer than [`PREAMBLE_LEN`] bytes have been received so far.
    NeedMore,
    /// All [`PREAMBLE_LEN`] bytes arrived and matched the expected magic and `BUILD_ID`.
    Complete,
}

/// Sans-I/O accumulator for a raw 40-byte wire or replay preamble.
///
/// Consumes at most [`PREAMBLE_LEN`] bytes across arbitrary chunks, validates the magic and
/// `BUILD_ID` once complete, and leaves any trailing bytes untouched in the caller's slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreambleAccumulator {
    magic: [u8; 8],
    expected_build: [u8; 32],
    buf: [u8; PREAMBLE_LEN],
    len: usize,
    complete: bool,
}

impl PreambleAccumulator {
    /// Creates an empty accumulator expecting `magic` and `expected_build`.
    #[must_use]
    pub const fn new(magic: [u8; 8], expected_build: [u8; 32]) -> Self {
        Self {
            magic,
            expected_build,
            buf: [0; PREAMBLE_LEN],
            len: 0,
            complete: false,
        }
    }

    /// Whether all [`PREAMBLE_LEN`] bytes have arrived and passed validation.
    #[must_use]
    pub const fn is_complete(&self) -> bool {
        self.complete
    }

    /// Whether at least one byte was received, but the preamble is not yet complete.
    #[must_use]
    pub const fn has_partial(&self) -> bool {
        !self.complete && self.len > 0
    }

    /// Number of bytes buffered so far (`0..=PREAMBLE_LEN`).
    #[must_use]
    pub const fn received(&self) -> usize {
        self.len
    }

    /// Feeds bytes from `input`, advancing `*input` past only the consumed preamble bytes.
    ///
    /// Once validated, subsequent calls return `Ok(PreambleStep::Complete)` without consuming
    /// bytes. Once validation fails, subsequent calls fail closed with the same [`PreambleError`].
    pub fn feed(&mut self, input: &mut &[u8]) -> Result<PreambleStep, PreambleError> {
        if self.complete {
            return Ok(PreambleStep::Complete);
        }
        if self.len >= PREAMBLE_LEN {
            return check_preamble(&self.buf, self.magic, self.expected_build)
                .map(|()| PreambleStep::Complete);
        }
        let need = PREAMBLE_LEN.saturating_sub(self.len);
        let take = need.min(input.len());
        let Some((head, tail)) = input.split_at_checked(take) else {
            return Ok(PreambleStep::NeedMore);
        };
        let end = self.len.saturating_add(take);
        if let Some(dst) = self.buf.get_mut(self.len..end) {
            dst.copy_from_slice(head);
        }
        self.len = end;
        *input = tail;
        if self.len < PREAMBLE_LEN {
            return Ok(PreambleStep::NeedMore);
        }
        check_preamble(&self.buf, self.magic, self.expected_build)?;
        self.complete = true;
        Ok(PreambleStep::Complete)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preamble_roundtrips_and_reports_short_hex_on_mismatch() {
        let ours = [0xab; 32];
        let theirs = [0xcd; 32];
        let encoded = encode_preamble(WIRE_PREAMBLE_MAGIC, ours);
        assert_eq!(&encoded[..8], b"DOTAOSS1");
        assert_eq!(&encoded[8..], &ours);
        assert_eq!(decode_preamble(&encoded, WIRE_PREAMBLE_MAGIC), Ok(ours));
        assert_eq!(check_preamble(&encoded, WIRE_PREAMBLE_MAGIC, ours), Ok(()));
        let mismatch = check_preamble(&encoded, WIRE_PREAMBLE_MAGIC, theirs).unwrap_err();
        assert_eq!(
            mismatch,
            PreambleError::BuildMismatch {
                ours: theirs,
                theirs: ours,
            }
        );
        let rendered = mismatch.to_string();
        assert!(rendered.contains("abababababab"), "{rendered}");
        assert!(rendered.contains("cdcdcdcdcdcd"), "{rendered}");
        assert_eq!(
            decode_preamble(&encoded, REPLAY_PREAMBLE_MAGIC),
            Err(PreambleError::BadMagic(WIRE_PREAMBLE_MAGIC))
        );
        assert_eq!(build_fingerprint(ours), 0xabab_abab_abab_abab);
    }

    #[test]
    fn preamble_accumulator_handles_arbitrary_chunking_and_leaves_trailing_bytes() {
        let build_id = [0x42; 32];
        let mut wire = encode_preamble(WIRE_PREAMBLE_MAGIC, build_id).to_vec();
        let trailer = b"next-frame-payload";
        wire.extend_from_slice(trailer);

        for chunk_size in [1, 3, 7, 19, 39, 40, 41, 64] {
            let mut acc = PreambleAccumulator::new(WIRE_PREAMBLE_MAGIC, build_id);
            let mut leftover = Vec::new();
            let mut completed_at = None;
            let mut offset = 0usize;
            for chunk in wire.chunks(chunk_size) {
                let mut slice = chunk;
                match acc.feed(&mut slice) {
                    Ok(PreambleStep::NeedMore) => {
                        assert!(slice.is_empty());
                        assert!(acc.has_partial());
                        assert!(!acc.is_complete());
                    }
                    Ok(PreambleStep::Complete) => {
                        if completed_at.is_none() {
                            completed_at = Some(offset + chunk.len() - slice.len());
                        }
                        assert!(acc.is_complete());
                        assert!(!acc.has_partial());
                        assert_eq!(acc.received(), PREAMBLE_LEN);
                        leftover.extend_from_slice(slice);
                    }
                    Err(err) => panic!("unexpected preamble error for chunk {chunk_size}: {err}"),
                }
                offset += chunk.len();
            }
            assert_eq!(completed_at, Some(PREAMBLE_LEN), "chunk_size={chunk_size}");
            assert_eq!(leftover, trailer, "chunk_size={chunk_size}");
        }
    }

    #[test]
    fn preamble_accumulator_fails_closed_on_bad_magic_and_build_mismatch() {
        let ours = [0x11; 32];
        let theirs = [0x22; 32];

        let mismatch_wire = encode_preamble(WIRE_PREAMBLE_MAGIC, theirs);
        let mut acc = PreambleAccumulator::new(WIRE_PREAMBLE_MAGIC, ours);
        let mut slice = &mismatch_wire[..20];
        assert_eq!(acc.feed(&mut slice), Ok(PreambleStep::NeedMore));
        assert!(acc.has_partial());
        let mut rest = &mismatch_wire[20..];
        let expected_err = PreambleError::BuildMismatch { ours, theirs };
        assert_eq!(acc.feed(&mut rest), Err(expected_err));
        assert!(!acc.is_complete());
        // Calling feed again must keep failing closed without consuming new input.
        let mut extra = b"extra".as_slice();
        assert_eq!(acc.feed(&mut extra), Err(expected_err));
        assert_eq!(extra, b"extra");

        let bad_magic_wire = encode_preamble(REPLAY_PREAMBLE_MAGIC, ours);
        let mut bad_acc = PreambleAccumulator::new(WIRE_PREAMBLE_MAGIC, ours);
        let mut slice = bad_magic_wire.as_slice();
        assert_eq!(
            bad_acc.feed(&mut slice),
            Err(PreambleError::BadMagic(REPLAY_PREAMBLE_MAGIC))
        );
        assert!(!bad_acc.is_complete());
    }
}
