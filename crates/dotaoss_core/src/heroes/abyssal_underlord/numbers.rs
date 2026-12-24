//! Numbers Underlord's script leaves to be worked out.

use super::data::ABYSSAL_UNDERLORD_DARK_PORTAL as DARK_PORTAL;
use crate::bounded_pool::{Supply, pool_room};

/// The Fiend's Gates one caster can have open: a new one closes none of the others. The cooldown is
/// halved for every reduction a hero can hold, and two Refreshers let two more casts through.
const FIENDS_GATES: Supply = Supply {
    per_cast: 1,
    lifetime_ms: DARK_PORTAL.value("duration").at(0).0 as u32,
    recast_ms: DARK_PORTAL.cooldown[2].0 / 2,
    spare_casts: 2,
};

/// Room for the gates of every hero that can open one: Underlord himself, and a Rubick and a
/// Morphling of either side.
pub const FIENDS_GATE_ROOM: usize = pool_room(16, &[FIENDS_GATES; 5]);

/// Room for the units the Pits of Malice in a match have rooted and wait for: far more than stand
/// in all the pits there can be. One more is not rooted, as no pit would know to wait for it.
pub const PIT_ROOTS_ROOM: usize = 1024;
