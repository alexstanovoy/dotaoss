//! The door a player's order comes through, and the only one.
//!
//! [`World::admit`](crate::game::World::admit) checks an order where it stands (`World::revalidate`, which cannot change a thing) and
//! hands what the check found to `World::apply` in a `Revalidated`: the body, the unit it names, the item, the leave to scan. Nothing
//! else makes one, so nothing reaches the world unchecked. One never leaves this module, so no other code runs between the check and
//! the change; and one that is older than a change its [`Epoch`] tells of is turned away as a [`Drift`](crate::game::Drift). An order
//! that waits, in the delay line or in a unit's queue, waits as it was given and is checked again when its turn comes.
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

/// The two halves of the door by themselves, for tests that change the world between them.
#[cfg(test)]
impl crate::game::World {
    pub(crate) fn check_alone<'o>(
        &self,
        cmd: &'o crate::game::Command,
    ) -> Result<Revalidated<'o>, dotaoss_proto::RejectReason> {
        self.revalidate(cmd, false)
    }

    pub(crate) fn check_queued_alone(
        &self,
        unit: crate::game::Entity,
        owner: dotaoss_proto::SlotId,
        queued: &crate::game::Queued,
    ) -> Result<Revalidated<'static>, dotaoss_proto::RejectReason> {
        self.revalidate_queued(unit, owner, queued)
    }

    pub(crate) fn apply_alone(
        &mut self,
        order: Revalidated<'_>,
        events: &mut Vec<crate::game::Event>,
    ) -> Result<(), crate::game::Drift> {
        self.apply(order, events)
    }

    pub(crate) fn carry_out_alone(
        &mut self,
        order: Revalidated<'_>,
        events: &mut Vec<crate::game::Event>,
    ) {
        self.carry_out(order, events);
    }
}
