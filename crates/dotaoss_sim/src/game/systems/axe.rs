//! Axe's abilities: Berserker's Call, Battle Hunger, Counter Helix, Culling Blade,
//! and innate One Man Army.

use dotaoss_proto::Fixed;

use crate::engine::Entity;

pub struct HeroPositions {
    pub inline: [Option<(Entity, dotaoss_proto::Team, dotaoss_proto::Vec2)>; 16],
    pub inline_len: usize,
    pub overflow: Vec<(Entity, dotaoss_proto::Team, dotaoss_proto::Vec2)>,
}

impl HeroPositions {
    pub fn new() -> Self {
        Self {
            inline: [None; 16],
            inline_len: 0,
            overflow: Vec::new(),
        }
    }

    pub fn push(&mut self, entry: (Entity, dotaoss_proto::Team, dotaoss_proto::Vec2)) {
        if self.inline_len < self.inline.len() {
            self.inline[self.inline_len] = Some(entry);
            self.inline_len += 1;
        } else {
            self.overflow.push(entry);
        }
    }

    pub fn any_ally_within(
        &self,
        entity: Entity,
        side: dotaoss_proto::Team,
        at: dotaoss_proto::Vec2,
        radius: Fixed,
    ) -> bool {
        self.inline[..self.inline_len]
            .iter()
            .flatten()
            .chain(self.overflow.iter())
            .any(|&(other, other_side, p)| {
                other != entity && other_side == side && p.within(at, radius)
            })
    }
}

impl Default for HeroPositions {
    fn default() -> Self {
        Self::new()
    }
}
