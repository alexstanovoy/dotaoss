//! Raw 40-byte build preamble exchanged before any postcard decoding.
//!
//! Every live wire connection (TCP byte stream, first WebSocket binary message, or memory pipe)
//! sends `8B b"DOTAOSS1" || 32B BUILD_ID` in both directions. Every `.drp` replay starts with
//! `8B b"DOTAOSSR" || 32B BUILD_ID` before its Zstandard stream or plain records.

use core::fmt;

/// Byte length of the raw wire or replay preamble (`8B magic || 32B BUILD_ID`).
pub const PREAMBLE_LEN: usize = 40;

/// Magic bytes for a live wire connection preamble.
pub const WIRE_PREAMBLE_MAGIC: [u8; 8] = *b"DOTAOSS1";

/// Magic bytes for a `.drp` replay preamble.
pub const REPLAY_PREAMBLE_MAGIC: [u8; 8] = *b"DOTAOSSR";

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
}
