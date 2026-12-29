//! What makes a unit an illusion of a hero.

use dotaoss_core::ItemPotency;

use crate::engine::{Specimen, StateHash};
use crate::game::Entity;

/// What makes an entity an illusion: the hero it is an illusion of, and when
/// it was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct Illusion {
    /// The hero it shows as.
    pub of: Entity,
    /// The tick it was made on.
    pub made: u32,
    /// The share of its hero's damage it deals, in basis points where
    /// 10_000 is all of it.
    pub dealt_bp: i32,
    /// The share of the damage it takes that lands on it, in basis points
    /// where 10_000 is all of it.
    pub taken_bp: i32,
    /// Potency specified by the illusion's creator, independently of its attack damage.
    #[state_hash(ext = 0xDA, default = ItemPotency::ILLUSION_RUNE)]
    pub item_potency: ItemPotency,
    /// Strong illusions (e.g. Phantasm) cannot be instantly destroyed by Hex, Mana Drain, or Dagon.
    #[state_hash(ext = 0xDB)]
    pub strong: bool,
    /// Caster controlling a replica of another hero.
    #[state_hash(ext = 0xDC)]
    pub controller: Option<Entity>,
    /// Per-source override preserving full hero day/night vision (e.g. Dark Portrait, Vengeful
    /// Spirit Scepter Vengeance illusion) instead of the 7.40+ 800/400 illusion vision cap.
    #[state_hash(ext = 0xDD)]
    pub full_vision: bool,
    /// Hero Aghanim's Scepter state captured at illusion creation for `UnitView::upgrades`
    /// disguise parity when the real hero enters fog (projection-only, never hashed).
    #[state_hash(skip = "projection-only illusion upgrade disguise")]
    pub snapshot_scepter: bool,
    /// Hero Aghanim's Shard state captured at illusion creation for `UnitView::upgrades`
    /// disguise parity when the real hero enters fog (projection-only, never hashed).
    #[state_hash(skip = "projection-only illusion upgrade disguise")]
    pub snapshot_shard: bool,
    /// Copied hero form worn by the template hero at illusion creation (e.g. a morphed Morphling)
    /// so `UnitView::template` stays consistent when the real hero enters fog (projection-only).
    #[state_hash(skip = "projection-only illusion form disguise")]
    pub snapshot_hero: Option<dotaoss_proto::HeroId>,
}

impl Illusion {
    pub fn owner(&self) -> Entity {
        self.controller.unwrap_or(self.of)
    }
}
