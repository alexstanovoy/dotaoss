//! Razor's abilities: Plasma Field, Static Link, Storm Surge, Eye of the Storm,
//! and innate Unstable Current.

use crate::engine::Entity;
use crate::game::World;

impl World {
    pub fn static_link_target(&self, caster: Entity) -> Option<Entity> {
        self.razor.active_link_target(caster)
    }
}
