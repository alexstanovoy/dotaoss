//! What makes a unit an illusion of a hero.

use bota_core::ItemPotency;

use crate::engine::state_hash;
use crate::game::Entity;

/// What makes an entity an illusion: the hero it is an illusion of, and when
/// it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Illusion {
    /// The hero it shows as.
    pub of: Entity,
    /// Caster controlling a replica of another hero.
    pub controller: Option<Entity>,
    /// The tick it was made on.
    pub made: u32,
    /// The share of its hero's damage it deals, in basis points where
    /// 10_000 is all of it.
    pub dealt_bp: i32,
    /// The share of the damage it takes that lands on it, in basis points
    /// where 10_000 is all of it.
    pub taken_bp: i32,
    /// Potency specified by the illusion's creator, independently of its attack damage.
    pub item_potency: ItemPotency,
    /// Strong illusions (e.g. Phantasm) cannot be instantly destroyed by Hex, Mana Drain, or Dagon.
    pub strong: bool,
}

impl Illusion {
    pub fn owner(&self) -> Entity {
        self.controller.unwrap_or(self.of)
    }
}

state_hash!(Illusion {
    of,
    made,
    dealt_bp,
    taken_bp
}; 0xDA => { item_potency: ItemPotency::ILLUSION_RUNE }; 0xDB => { strong: false }; 0xDC => { controller: None });
