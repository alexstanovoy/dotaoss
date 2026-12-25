//! The door a player's order comes through, and the only one.
//!
//! An order is checked where it stands ([`World::revalidate`](crate::game::World::revalidate), which cannot change a thing) and what
//! the check found is carried to [`World::apply`](crate::game::World::apply) in a [`Revalidated`]: the body, the unit it names, the
//! item, the leave to scan. Nothing else makes one, so nothing reaches the world unchecked; and one checked before the world changed
//! is turned away as a [`Drift`](crate::game::Drift), so nothing reaches a world its check never saw. An order that waits, in the
//! delay line or in a unit's queue, waits as it was given and is checked again when its turn comes.
//!
//! - `token`: what the check hands on.
//! - `resolve`: what an order names, found in the world.
//! - `checks`: whether a seat may give it.
//! - `apply`: carrying it out.

mod apply;
mod checks;
mod resolve;
mod token;
#[cfg(any(test, feature = "bench", feature = "unstable"))]
mod trusted;

pub(crate) use checks::{inventory_dependent, inventory_transaction};
pub(crate) use token::{AbilityRef, Epoch, ItemRef, Purchase, Sale, VisibleTarget};
#[cfg(test)]
pub(crate) use token::{OwnedBody, Revalidated};
#[cfg(any(test, feature = "bench", feature = "unstable"))]
pub use trusted::TrustedCommand;
