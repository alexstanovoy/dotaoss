//! What Invoker's spells do after their cast: blasts landing, fronts moving, walls pulsing,
//! Tornado landings, Cold Snap freezes, the Ghost Walk aura and Melting Strike.

use crate::game::{Front, World};

/// Ticks between Ghost Walk aura refreshes; its slow lingers `aura_fade_time` after each.
pub const GHOST_WALK_PULSE: u32 = 3;

impl World {
    /// The radius of a widening front at its current travel.
    pub fn front_radius(front: &Front) -> i32 {
        let total = i64::from(front.total_distance.raw.max(1));
        let traveled = i64::from((front.total_distance - front.distance_left).raw).clamp(0, total);
        let grow = i64::from(front.end_radius - front.start_radius) * traveled / total;
        front.start_radius + i32::try_from(grow).unwrap_or(0)
    }
}
