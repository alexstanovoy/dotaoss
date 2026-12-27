//! The content identity of this build's wire layout, limits, and rules.

use dotaoss_proto::build_fingerprint;

/// 256-bit build identity:
/// `SHA-256("dotaoss-build/v1" || wire.txt || canonical_sources(proto, core, wire-codec))`.
///
/// Computed at build time from the shared wire and core rules (independent of
/// `dotaoss_world` simulation code, which carries its own `SIM_ID`); comments,
/// layout, documentation, pure lint attributes
/// (`allow`/`expect`/`warn`/`deny`/`forbid`), and test-only items do not affect
/// it. Sent raw in the 40-byte wire and replay preambles before any postcard
/// decoding; peers and replays must match all 32 bytes exactly.
pub const BUILD_ID: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/build_id.rs"));

/// First 64 bits of [`BUILD_ID`], little endian, for external matchmakers and
/// `dotaoss_server --wire-fingerprint`.
pub const BUILD_FINGERPRINT: u64 = build_fingerprint(BUILD_ID);

#[cfg(test)]
mod tests {
    #[test]
    fn build_fingerprint_matches_first_eight_bytes_of_build_id() {
        let first_eight: [u8; 8] = super::BUILD_ID[..8].try_into().expect("eight bytes");
        assert_eq!(super::BUILD_FINGERPRINT, u64::from_le_bytes(first_eight));
        assert_ne!(super::BUILD_ID, [0; 32]);
    }
}
