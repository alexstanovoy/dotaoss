//! Room for what casters leave standing on the map: summons, wards, zones, clouds.
//!
//! Dota takes none of them away because its caster made one too many, so a pool may not either. A
//! pool gets more room than can legally fill up at once, which [`pool_room`] proves when the crate
//! is built, and one [`EntityBudget`] over all casters is what bounds the memory of a match.

use dotaoss_proto::Team;

/// What decides how many of one thing a single caster can have standing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supply {
    /// How many one cast leaves.
    pub per_cast: u32,
    /// How long one stands, in milliseconds.
    pub lifetime_ms: u32,
    /// The shortest wait between two casts, with every cooldown reduction a hero can hold.
    pub recast_ms: u32,
    /// Casts that wait for no cooldown: the charges held, the Refreshers carried.
    pub spare_casts: u32,
}

impl Supply {
    /// The most of them that stand at once: every cast whose things are still there as the next
    /// one lands, that one included.
    #[must_use]
    pub const fn standing(self) -> usize {
        assert!(
            self.recast_ms > 0,
            "a cast that never has to wait has no bound"
        );
        let casts = self.lifetime_ms.div_ceil(self.recast_ms) + self.spare_casts;
        self.per_cast as usize * casts as usize
    }
}

/// `room` places, once it is proven that everything `supplies` can put up at once leaves one free.
/// Fails the build otherwise.
#[must_use]
pub const fn pool_room(room: usize, supplies: &[Supply]) -> usize {
    let mut standing = 0;
    let mut at = 0;
    while at < supplies.len() {
        standing += supplies[at].standing();
        at += 1;
    }
    assert!(
        room > standing,
        "a pool must have more room than can legally fill up"
    );
    room
}

/// How many bodies a match holds for its casters, and how they are shared out: no side can use up
/// what the other one needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntityBudget {
    total: usize,
    per_side: usize,
}

impl EntityBudget {
    #[must_use]
    pub const fn new(total: usize, per_side: usize) -> Self {
        assert!(per_side > 0, "a side without a share can summon nothing");
        assert!(2 * per_side < total, "neutral summoners need a share too");
        Self { total, per_side }
    }

    #[must_use]
    pub const fn total(self) -> usize {
        self.total
    }

    /// What `side` may have standing. The two teams have equal shares, and everybody else the rest.
    #[must_use]
    pub const fn share(self, side: Team) -> usize {
        match side {
            Team::Radiant | Team::Dire => self.per_side,
            Team::Neutral | Team::Demo => self.total - 2 * self.per_side,
        }
    }
}

/// Every timed summon of a match.
pub const SUMMON_BUDGET: EntityBudget = EntityBudget::new(128, 60);

#[cfg(test)]
mod tests {
    use super::*;

    const BOARS: Supply = Supply {
        per_cast: 2,
        lifetime_ms: 60_000,
        recast_ms: 25_000,
        spare_casts: 1,
    };

    #[test]
    fn a_supply_counts_every_cast_still_standing_when_the_next_one_lands() {
        // Casts at 0, 25 and 50 s all stand at 50 s, and a Refresher adds one more.
        assert_eq!(BOARS.standing(), 8);
        // The first is gone the moment the second can come.
        let ward = Supply {
            per_cast: 1,
            lifetime_ms: 20_000,
            recast_ms: 20_000,
            spare_casts: 0,
        };
        assert_eq!(ward.standing(), 1);
    }

    #[test]
    fn a_pool_with_more_room_than_can_fill_up_keeps_that_room() {
        const ROOM: usize = pool_room(17, &[BOARS, BOARS]);
        assert_eq!(ROOM, 17);
    }

    #[test]
    #[should_panic(expected = "a pool must have more room than can legally fill up")]
    fn a_pool_that_can_fill_up_is_refused() {
        assert_eq!(pool_room(16, &[BOARS, BOARS]), 16);
    }

    #[test]
    fn the_shares_of_a_budget_never_exceed_it() {
        let shares =
            [Team::Radiant, Team::Dire, Team::Neutral].map(|side| SUMMON_BUDGET.share(side));
        assert_eq!(shares, [60, 60, 8]);
        assert_eq!(shares.iter().sum::<usize>(), SUMMON_BUDGET.total());
    }
}
