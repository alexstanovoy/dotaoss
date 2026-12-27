use crate::engine::{Entity, Fnv, Specimen, StateHash};

/// The errand a courier is on.
///
/// An errand outlives the tick it was given in: the courier keeps at it until
/// it is done or it is told something else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
#[specimen(low = None, high = ToOwner)]
pub enum Errand {
    /// Nothing in particular. It stands or walks as it was last told.
    #[default]
    None,
    /// Carrying what it holds to its owner.
    ToOwner,
    /// Carrying eligible shareable or target-owned items to an allied hero.
    ToAlly(Entity),
    /// Going to the stash to take what waits there.
    ToStash,
    /// Going to the stash to put back what it holds.
    PutBack,
    /// Going home and staying there.
    GoingHome,
    /// Delivering after Special Delivery, with the courier staying on partial handoff.
    Whistled,
}

impl StateHash for Errand {
    fn state_hash(&self, fnv: &mut Fnv) {
        match *self {
            Errand::None => fnv.u8(0),
            Errand::ToOwner => fnv.u8(1),
            Errand::ToStash => fnv.u8(2),
            Errand::PutBack => fnv.u8(3),
            Errand::GoingHome => fnv.u8(4),
            Errand::Whistled => fnv.u8(5),
            Errand::ToAlly(ally) => {
                fnv.u8(6);
                ally.state_hash(fnv);
            }
        }
    }
}
