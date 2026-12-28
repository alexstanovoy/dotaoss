//! Alchemist (`npc_dota_hero_alchemist`) abilities: Acid Spray, Unstable Concoction & Throw,
//! Corrosive Weaponry, Berserk Potion (Shard), Chemical Rage, and Greevil's Greed (innate).

use dotaoss_proto::{AbilityId as Ab, Period, Vec2};

use crate::engine::{Entity, Specimen, StateHash};
use crate::game::{IdleState, World};

pub const MAX_BREWS: usize = 16;
pub const MAX_ACID_SPRAYS: usize = 16;

/// Active Acid Spray pulse track paired with its projected [`GroundZone`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct AcidSprayPulse {
    pub owner: Entity,
    pub center: Vec2,
    pub radius: i32,
    pub damage: i32,
    pub armor_tenths: i16,
    pub period: Period,
    pub next_tick_in: u16,
    pub remaining_ticks: u32,
}

/// Active Unstable Concoction brew state for one caster.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ConcoctionBrew {
    pub caster: Entity,
    pub level: u8,
    pub elapsed_ticks: u16,
    pub brew_time_ticks: u16,
    pub explosion_ticks: u16,
}

/// Active Chemical Rage transformation windup before the rage buff applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ChemicalRageTransform {
    pub caster: Entity,
    pub level: u8,
    pub ticks_left: u16,
}

/// Match-scoped Alchemist runtime state; emits zero bytes to `StateHash` when empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Specimen, StateHash, IdleState)]
#[state_hash(ext = 0x81)]
pub struct AlchemistState {
    pub brews: Vec<ConcoctionBrew>,
    pub acid_sprays: Vec<AcidSprayPulse>,
    pub transforms: Vec<ChemicalRageTransform>,
}

impl World {
    /// Whether `holder` (alive, carrying unbroken Greevil's Greed, with a physical inventory)
    /// can target Aghanim's Scepter for Scepter Synth.
    pub fn can_synth_scepter(&self, holder: Entity) -> bool {
        self.alive(holder)
            && self.carried_level(holder, Ab::GOBLINS_GREED) > 0
            && self.passive_active(holder, Ab::GOBLINS_GREED)
            && self.physical_inventory(holder)
    }

    /// Whether `caster` (carrying unbroken Greevil's Greed) can melt Aghanim's Scepter onto
    /// `ally` (including self). The Scepter must be a real one, and the recipient a seat's own
    /// hero, whom the upgrade is kept for: no Tempest Double or Meepo clone gives or takes one.
    pub fn can_gift_scepter(&self, caster: Entity, ally: Entity) -> bool {
        self.can_synth_scepter(caster)
            && self.alive(ally)
            && self.seat_of(ally).is_some()
            && self.team.get(ally) == self.team.get(caster)
            && (ally == caster || !self.blocks_ally_targeting(ally))
            && !self.upgrades_of(ally).scepter_blessing
    }
}
