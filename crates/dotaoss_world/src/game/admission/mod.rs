//! The door a player's order comes through: what it names is resolved ([`resolve`]), and whether its seat may give it is
//! checked ([`checks`]).

mod checks;
mod resolve;
#[cfg(any(test, feature = "bench", feature = "unstable"))]
mod trusted;

pub(crate) use checks::{inventory_dependent, inventory_transaction};
#[cfg(any(test, feature = "bench", feature = "unstable"))]
pub use trusted::TrustedCommand;
