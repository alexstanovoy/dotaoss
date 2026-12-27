//! Throwing a hook, and what it drags back.

use crate::game::World;

use crate::engine::Entity;

impl World {
    #[inline]
    pub fn held_by_hook(&self, on: Entity) -> bool {
        if self.hook.is_empty() {
            return false;
        }
        self.hook
            .iter()
            .any(|(e, h)| self.entities.contains(e) && h.caught == Some(on))
    }
}
