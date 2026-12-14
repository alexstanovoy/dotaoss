//! Sockets, framing and per-connection threads.

mod admission_deadlines;
mod allowance;
mod conn;
mod deflate;
mod inbound;
mod listeners;
mod outbox;
mod pending;
mod source;
mod stream;
#[cfg(feature = "tokio")]
mod ws;

use admission_deadlines::AdmissionDeadline;
pub use admission_deadlines::AdmissionDeadlines;
pub use allowance::*;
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
#[cfg(feature = "tokio")]
pub use ws::*;

#[cfg(test)]
mod inbound_tests;
#[cfg(test)]
#[cfg(feature = "tokio")]
mod pending_tests;
#[cfg(test)]
mod tests;

/// Maximum wait for a connected peer's greeting.
pub const HELLO_DEADLINE: std::time::Duration = std::time::Duration::from_secs(10);
