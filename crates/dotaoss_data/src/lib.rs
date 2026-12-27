//! Authoritative imported Dota 7.42a game data tables, closed value constructors, unit-typed
//! rates, and live-measured non-KV constants.
//!
//! This crate sits strictly between `dotaoss_proto` and `dotaoss_core` in the dependency graph.
//! It carries zero simulation rules, zero world state, and zero I/O.

#![forbid(unsafe_code)]

use dotaoss_proto::build_fingerprint;

pub mod ability_draft_data;
pub mod creep_data;
pub mod engine_constants;
mod facing_policy_types;
pub mod hero_activity;
pub mod hero_hulls;
pub mod heroes;
pub mod items;
pub mod map;
pub mod map_data;
mod map_types;
pub mod measured;
mod neutral_crafting_types;
pub mod neutral_data;
pub mod neutral_item_data;
pub mod roshan_data;
pub mod rules_data;
mod typed_value;
pub mod unit_data;
mod units;
mod values;

pub use facing_policy_types::*;
pub use map_types::*;
pub use neutral_crafting_types::*;
pub use typed_value::*;
pub use units::*;
pub use values::*;

/// 256-bit content identity of `crates/dotaoss_data/**` alone:
/// `SHA-256("dotaoss-data/v1" || sorted_files(crates/dotaoss_data/{src,data,hero_codegen.rs,data_files.rs,data_source.rs,build.rs}))`.
///
/// Editing a gameplay rule in `dotaoss_core` or `dotaoss_world` does NOT change `DATA_ID`.
pub const DATA_ID: [u8; 32] = include!(concat!(env!("OUT_DIR"), "/data_id.rs"));

/// First 64 bits of [`DATA_ID`], little endian.
pub const DATA_FINGERPRINT: u64 = build_fingerprint(DATA_ID);

#[cfg(test)]
mod tests {
    #[test]
    fn data_fingerprint_matches_first_eight_bytes_of_data_id() {
        let first_eight: [u8; 8] = super::DATA_ID[..8].try_into().expect("eight bytes");
        assert_eq!(super::DATA_FINGERPRINT, u64::from_le_bytes(first_eight));
        assert_ne!(super::DATA_ID, [0; 32]);
    }
}
