//! The match metadata file.
//!
//! Seat identities are optional public roster facts, never observer identities. Permanent
//! departures retain their server acceptance tick even when the match has no final result;
//! a reconnectable disconnection is not a departure. Old files omit both facts.
//!
//! Schema 2 stores building location (`lane`, `tier`, `ranged`) inline on [`MetaRecord::Structure`]
//! and unifies draft metadata into [`MetaRecord::DraftOpened`], [`MetaRecord::DraftStep`], and
//! [`MetaRecord::DraftPhase`].

mod profiles;
mod read;
mod record;
mod recorder;
mod write;

pub use profiles::{
    MAX_MATCHMAKER_BYTES, MAX_PROFILE_SEATS, Profiles, public_matchmaker, shareable_matchmaker,
    shareable_matchmaker_identity, with_profiles,
};
pub use read::{Meta, MetaError, decode};
pub use record::*;
pub use recorder::Recorder;
pub use write::Writer;
