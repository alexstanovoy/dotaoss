//! Who can see what.

use dotaoss_proto::{Fixed, Team, Vec2};

use crate::engine::{Specimen, StateHash};

/// Which sides see an entity right now, one bit a side. Worked out afresh by
/// [`visibility_system`](crate::game::visibility_system); a value put in by
/// hand is gone the next time it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, StateHash, Specimen)]
pub struct Visibility(pub u8);

impl Visibility {
    /// Seen by nobody.
    pub const NONE: Visibility = Visibility(0);

    pub const fn bit(team: Team) -> u8 {
        1 << (team as u8)
    }

    pub fn by(self, team: Team) -> bool {
        self.0 & Visibility::bit(team) != 0
    }

    /// Records that a side sees the entity. Naming one twice changes nothing.
    pub fn add(&mut self, team: Team) {
        self.0 |= Visibility::bit(team);
    }

    pub fn clear(&mut self) {
        self.0 = 0;
    }

    /// The bits themselves, for the world fingerprint.
    pub fn bits(self) -> u8 {
        self.0
    }
}

/// Sight an entity showed one side by striking at it: a small circle around
/// where it stood, lasting a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct ExposureCell {
    /// Where the striker stood when it struck.
    pub at: Vec2,
    /// The last tick the circle shows.
    pub until: u32,
    /// Whether it sees past height and trees: a strike made while the last
    /// one still showed.
    pub flying: bool,
}

/// What an entity has shown each side by striking at it, indexed by the
/// side shown. At most one circle a side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Specimen)]
pub struct Exposure(pub [Option<ExposureCell>; 4]);

impl StateHash for Exposure {
    fn state_hash(&self, fnv: &mut crate::engine::Fnv) {
        for cell in &self.0[..3] {
            cell.state_hash(fnv);
        }
        if let Some(cell) = self.0[3] {
            fnv.u8(0xD7);
            cell.state_hash(fnv);
        }
    }
}

/// Sight a side is given around a spot for a while, by nothing that stands
/// there: Dota's FOW viewer (`AddFOWViewer`), unobstructed when `flying`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, StateHash, Specimen)]
pub struct FowViewer {
    /// The side that sees.
    pub side: Team,
    /// The spot it sees around.
    pub at: Vec2,
    /// How far it sees, in world units.
    pub radius: i32,
    /// The last tick it shows.
    pub until: u32,
    /// Whether sight passes over height and trees (flying vision vs ground vision).
    pub flying: bool,
    /// How far True Sight reaches around `at` (`Fixed::ZERO` for ordinary FOW viewers).
    #[state_hash(ext = 0xB7, default = Fixed::ZERO)]
    pub true_sight_radius: Fixed,
}
