//! The damage a view tells of a unit's attacks, worked out as the live server does.
//!
//! An entity holds the base damage and, beside it, the bonus Dota shows. Lane creeps hold no bonus
//! at all, so theirs is what their modifiers give, and some bonuses that come and go with a few
//! attacks are in nobody's. An illusion shows its hero's damage and deals the base alone.

/// The greatest change of damage counted, far past any in the game: a corrupt replay may tell more.
const MOST_GAIN_PCT: i64 = 10_000;

/// A gain of attack damage: whole points, and a share of the base damage in basis points.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DamageGain {
    pub points: i32,
    pub base_bp: i32,
}

impl DamageGain {
    pub(crate) fn add(&mut self, points: i32, base_bp: i32) {
        self.points = self.points.saturating_add(points);
        self.base_bp = self.base_bp.saturating_add(base_bp);
    }

    /// What it comes to on so much base damage.
    fn on(self, base: i64) -> i64 {
        i64::from(self.points) + share(base, self.base_bp.into())
    }
}

/// What the modifiers on a unit change about its attack damage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DamageChange {
    /// Every bonus there is.
    pub whole: DamageGain,
    /// Those of them that no entity tells.
    pub untold: DamageGain,
    /// The change of all that a hit deals, in percent.
    pub outgoing_pct: i32,
}

/// The attack damage of a unit as a view tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AttackDamage {
    pub shown: i32,
    pub least: i32,
    pub most: i32,
}

impl AttackDamage {
    /// Of a unit whose base damage runs from `least` to `most`, with the bonus its entity tells.
    pub(crate) fn of(
        (least, most): (i32, i32),
        told_bonus: Option<i32>,
        change: DamageChange,
        is_illusion: bool,
    ) -> Self {
        let [least, most] = [least, most].map(i64::from);
        let outgoing_pct = i64::from(change.outgoing_pct).clamp(-100, MOST_GAIN_PCT);
        let average = least + (most - least) / 2;
        let kept = |damage: i64| damage.saturating_mul(100 + outgoing_pct) / 100;
        let cut = share(average, outgoing_pct * 100);
        if let Some(told) = told_bonus {
            let bonus = i64::from(told).saturating_add(change.untold.on(average));
            let shown = average.saturating_add(bonus);
            let base_bp = i64::from(change.whole.base_bp);
            let flat = bonus
                .saturating_sub(cut)
                .saturating_sub(share(average, base_bp));
            let hit = |roll: i64| {
                if is_illusion {
                    kept(roll)
                } else {
                    kept(
                        roll.saturating_add(share(roll, base_bp))
                            .saturating_add(flat),
                    )
                }
            };
            return Self::between(shown, hit(least), hit(most));
        }
        let hit = |roll: i64| kept(roll.saturating_add(change.whole.on(roll)));
        let shown = average
            .saturating_add(change.whole.on(average))
            .saturating_add(cut);
        Self::between(shown, hit(least), hit(most))
    }

    /// Of the greatest roll of a base cut below nothing comes the least hit.
    fn between(shown: i64, first: i64, last: i64) -> Self {
        let whole = |damage: i64| i32::try_from(damage.max(0)).unwrap_or(i32::MAX);
        Self {
            shown: whole(shown),
            least: whole(first.min(last)),
            most: whole(first.max(last)),
        }
    }
}

fn share(base: i64, basis_points: i64) -> i64 {
    let most = MOST_GAIN_PCT * 100;
    base * basis_points.clamp(-most, most) / i64::from(dotaoss_core::rules::NOMINAL_BP)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROLL: (i32, i32) = (90, 110);

    fn told(bonus: Option<i32>, change: DamageChange, is_illusion: bool) -> [i32; 3] {
        let damage = AttackDamage::of(ROLL, bonus, change, is_illusion);
        [damage.shown, damage.least, damage.most]
    }

    #[test]
    fn a_hero_hits_with_the_bonus_its_entity_tells() {
        assert_eq!(
            told(Some(40), DamageChange::default(), false),
            [140, 130, 150]
        );
    }

    #[test]
    fn a_bonus_no_entity_tells_is_counted_on_top() {
        let change = DamageChange {
            untold: DamageGain {
                points: 30,
                base_bp: 1_000,
            },
            ..DamageChange::default()
        };
        assert_eq!(told(Some(40), change, false), [180, 170, 190]);
    }

    #[test]
    fn a_creep_whose_entity_tells_no_bonus_gets_what_its_modifiers_give() {
        let change = DamageChange {
            whole: DamageGain {
                points: 5,
                base_bp: -4_000,
            },
            ..DamageChange::default()
        };
        assert_eq!(told(None, change, false), [65, 59, 71]);
    }

    #[test]
    fn a_cut_of_all_that_is_dealt_takes_from_every_hit_and_shows_on_the_base_alone() {
        let change = DamageChange {
            whole: DamageGain {
                points: 40,
                base_bp: 0,
            },
            outgoing_pct: -30,
            ..DamageChange::default()
        };
        assert_eq!(told(None, change, false), [110, 91, 105]);
        // An entity that tells its bonus tells it with the cut on the average base damage,
        // while each hit scales the base roll plus flat bonus by the outgoing percentage.
        assert_eq!(told(Some(10), change, false), [110, 91, 105]);
    }

    #[test]
    fn a_base_damage_percent_scales_each_roll_individually_when_bonus_is_told() {
        let change = DamageChange {
            whole: DamageGain {
                points: 0,
                base_bp: 19_000,
            },
            ..DamageChange::default()
        };
        let damage = AttackDamage::of((60, 100), Some(152), change, false);
        assert_eq!([damage.shown, damage.least, damage.most], [232, 174, 290]);
    }

    #[test]
    fn an_illusion_shows_its_heros_damage_and_deals_the_base_alone() {
        assert_eq!(
            told(Some(40), DamageChange::default(), true),
            [140, 90, 110]
        );
    }

    #[test]
    fn a_corrupt_entitys_damage_is_told_within_bounds() {
        let gain = DamageGain {
            points: i32::MAX,
            base_bp: i32::MAX,
        };
        let change = DamageChange {
            whole: gain,
            untold: gain,
            outgoing_pct: i32::MAX,
        };
        for bonus in [None, Some(i32::MAX), Some(i32::MIN)] {
            let damage = AttackDamage::of((0, i32::MAX), bonus, change, false);
            assert!(damage.least <= damage.most);
        }
    }
}
