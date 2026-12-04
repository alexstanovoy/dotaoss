//! What a unit may act on of a unit it is set on: where it stands while its side sees it, where
//! its side last saw it once it does not, and nothing else. A unit that walks after, aims at or
//! keeps a spot of something unseen reads that spot from here, never from the target's position:
//! how the target moves in the fog is not the seeker's to know.

use bota_proto::Vec2;

use crate::game::{Entity, World};

/// What a seeker knows of where its target is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Whereabouts {
    /// The seeker's side sees it where it stands now.
    Seen(Vec2),
    /// The seeker's side does not see it: this is where it last did.
    LastSeen(Vec2),
    /// Dead, or never seen: there is no spot to go to.
    Lost,
}

impl Whereabouts {
    /// The spot to make for, a seen target's or a remembered one's.
    pub fn spot(self) -> Option<Vec2> {
        match self {
            Whereabouts::Seen(at) | Whereabouts::LastSeen(at) => Some(at),
            Whereabouts::Lost => None,
        }
    }
}

impl World {
    /// What `seeker` knows of `target`'s whereabouts, given the spot its side `remembered` it
    /// at, if it did.
    ///
    /// While its side sees the target it is where the last sight pass showed it, which is where it
    /// stands unless it was blinked, teleported or carried since: that move is the fog's until the
    /// next pass.
    pub(crate) fn sighting(
        &self,
        seeker: Entity,
        target: Entity,
        remembered: Option<Vec2>,
    ) -> Whereabouts {
        if !self.alive(target) {
            return Whereabouts::Lost;
        }
        match self.pos(target) {
            Some(standing) if self.can_see_of(seeker, target) => {
                let shown = self
                    .team
                    .get(seeker)
                    .and_then(|&side| self.seen_at_last_pass(side, target));
                Whereabouts::Seen(shown.unwrap_or(standing))
            }
            _ => remembered.map_or(Whereabouts::Lost, Whereabouts::LastSeen),
        }
    }
}
