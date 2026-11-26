use crate::engine::{Specimen, StateHash};

/// The time an entity has left in the world; it is taken out when this runs
/// out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Expiry {
    /// Ticks before it goes.
    pub ticks_left: u32,
}
