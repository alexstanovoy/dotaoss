//! Single-runtime async `tokio` server transport over sans-I/O framing and state.

mod admission_deadlines;
mod allowance;
#[cfg(any(test, feature = "panic-audit"))]
#[doc(hidden)]
pub mod audit;
mod conn;
mod deflate;
mod inbound;
mod listeners;
mod outbox;
mod pending;
mod socket_control;
mod source;
mod stream;
mod ws;

use admission_deadlines::AdmissionDeadline;
pub use admission_deadlines::AdmissionDeadlines;
#[cfg(any(test, feature = "test-support"))]
pub use admission_deadlines::TaskObserver;
pub use allowance::*;
#[cfg(any(test, feature = "test-support", feature = "panic-audit"))]
pub use conn::state::{CloseReason, Conn as ConnState, ConnEvent};
pub use conn::*;
pub use inbound::{
    InboundBudget, MAX_QUEUED_CLIENT_MESSAGES, MAX_QUEUED_MESSAGES_PER_PEER,
    MAX_QUEUED_SEATED_MESSAGES, QueuedClientMessage,
};
pub use listeners::*;
pub(crate) use outbox::LINGER as STRANGER_CLOSE_GRACE;
pub use outbox::*;
pub use pending::MAX_PENDING_CONNECTIONS;
pub use source::*;
pub use stream::*;
pub use ws::{Tls, WsListener};

/// The parts tests and fuzz targets put together themselves, over streams of their own.
#[cfg(any(test, feature = "test-support"))]
mod parts {
    pub use crate::held_time::HeldTime;

    pub use super::pending::PendingAdmissions;
    pub use super::socket_control::{Accepted, Acceptor, SocketControl};
    pub use super::ws::{
        HANDSHAKE_DEADLINE, HandshakeTable, MAX_CLIENT_MESSAGE, MAX_HANDSHAKES,
        MAX_HANDSHAKES_PER_IPV6_48, MAX_HANDSHAKES_PER_SOURCE, handshake_groups,
    };
}
#[cfg(any(test, feature = "test-support"))]
pub use parts::*;

#[cfg(test)]
mod inbound_tests;
#[cfg(test)]
mod pending_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transport_proofs;

#[cfg(all(test, kani))]
pub(crate) use deflate::Deflater;
#[cfg(all(test, kani))]
#[allow(unused_imports, reason = "referenced by #[kani::stub] in proofs.rs")]
pub(crate) use inbound::log_unknown_standing;
#[cfg(all(test, kani))]
pub(crate) use inbound::{
    AtomicBucketPermit, AtomicBuckets, PeerGate, Refused, Standing, UnknownStanding,
};
#[cfg(all(test, kani))]
pub(crate) use ws::HandshakePool;

/// Maximum wait for a connected peer's greeting.
pub const HELLO_DEADLINE: std::time::Duration = std::time::Duration::from_secs(10);
