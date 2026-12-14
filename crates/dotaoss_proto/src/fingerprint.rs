//! Formatting helpers for 64-bit build fingerprints (`BUILD_FINGERPRINT`).

/// A fingerprint as 16 hex digits, the way `dotaoss_server --wire-fingerprint`
/// prints it.
pub fn fingerprint_to_hex(fingerprint: u64) -> String {
    format!("{fingerprint:016x}")
}

/// A fingerprint from its hex digits.
pub fn fingerprint_from_hex(hex: &str) -> Option<u64> {
    u64::from_str_radix(hex, 16).ok()
}
