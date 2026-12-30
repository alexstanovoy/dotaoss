//! Brewmaster (`npc_dota_hero_brewmaster`): Thunder Clap, Cinder Brew, Drunken Brawler, the
//! innate Liquid Courage, and Primal Split with its Earth, Storm and Fire Brewlings.

use dotaoss_proto::AbilityId;

use crate::engine::Entity;
use crate::game::{BRAWLER_STANCES, HeroBodyRole, World};

/// Drunken Brawler's Fire stance: the stance that strikes critically.
pub const FIRE_STANCE: u8 = 2;
const _: () = assert!(
    FIRE_STANCE + 1 == BRAWLER_STANCES,
    "Fire is the last stance"
);

/// Where the Earth, Storm and Fire Brewlings step out, around Brewmaster.
pub const BREWLING_OFFSETS: [(i32, i32); 3] = [(0, 120), (-110, -60), (110, -60)];

impl World {
    /// The stance and whether it is brewed up, for a unit holding Drunken Brawler.
    pub fn brawler_stance(&self, unit: Entity) -> Option<(u8, bool)> {
        let owner = self.brawler_owner(unit);
        if self.carried_level(owner, AbilityId::DRUNKEN_BRAWLER) == 0 {
            return None;
        }
        let entry = self
            .brewmaster
            .stances
            .iter()
            .find(|entry| entry.hero == owner);
        match self.hero_body_role.get(unit).copied() {
            Some(HeroBodyRole::PrimalSplitSpirit { priority, .. }) => {
                let brewed = self
                    .brewmaster
                    .stances
                    .iter()
                    .find(|entry| entry.hero == unit)
                    .is_some_and(|entry| self.tick < entry.brewed_until);
                Some((priority, brewed))
            }
            _ => Some(entry.map_or((0, false), |entry| {
                (entry.stance, self.tick < entry.brewed_until)
            })),
        }
    }
}
