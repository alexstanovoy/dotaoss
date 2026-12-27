//! Dark Seer (`npc_dota_hero_dark_seer`) abilities: Vacuum, Ion Shell, Surge,
//! Normal Punch (Scepter), Aggrandize (innate), and Wall of Replica.

use dotaoss_proto::AbilityId as Ab;

use crate::engine::Entity;
use crate::game::World;

/// Half-thickness of Wall of Replica collision band in world units.
pub const WALL_HALF_THICKNESS: i32 = 50;

impl World {
    /// A ready Normal Punch grants True Strike even at zero distance travelled.
    pub fn normal_punch_ready(&self, by: Entity, on: Entity) -> bool {
        if self.carried_level(by, Ab::NORMAL_PUNCH) == 0
            || !self.passive_active(by, Ab::NORMAL_PUNCH)
            || self.wears_illusion(by)
            || !self.alive(by)
            || !self.alive(on)
            || !self.is_non_illusion_hero(on)
            || !self.foes(by, on)
        {
            return false;
        }
        self.abilities.get(by).is_some_and(|book| {
            book.slots
                .iter()
                .any(|s| s.id == Ab::NORMAL_PUNCH && s.level > 0 && s.cooldown == 0)
        })
    }
}
