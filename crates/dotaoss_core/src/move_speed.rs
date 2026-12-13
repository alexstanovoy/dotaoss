//! Movement speed as Dota folds it: one pure rule over what a unit's modifiers, items and ground
//! add up to, so the live server and anything that re-derives a speed agree to the bit.
//!
//! Dota's order: the base speed (a base override replaces it) plus every flat bonus, times one
//! plus every percent change summed, plus what is added after the percentages (the river's
//! Wandering Waters, which no slow takes from), held within the lowest and highest speed (the
//! highest raised by that same terrain bonus, or lifted); then an absolute speed replaces the
//! whole, a minimum raises it and a limit holds it down.

use dotaoss_proto::{EffectId, Fixed};

use crate::rules;

/// What one effect does to its wearer's movement speed beyond the flat and percent sums of its
/// [`StatDelta`](crate::StatDelta): Dota's `MOVESPEED_ABSOLUTE`, `MOVESPEED_LIMIT` and
/// `MOVESPEED_ABSOLUTE_MIN`, in whole units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MoveRule {
    /// The speed the wearer moves at, whatever else changes it.
    pub absolute: Option<i32>,
    /// The most the wearer moves at.
    pub limit: Option<i32>,
    /// The least the wearer moves at.
    pub min: Option<i32>,
}

impl MoveRule {
    /// No rule.
    pub const NONE: Self = Self {
        absolute: None,
        limit: None,
        min: None,
    };

    /// Movement at exactly `speed`.
    pub const fn absolute(speed: i32) -> Self {
        Self {
            absolute: Some(speed),
            ..Self::NONE
        }
    }

    /// Movement at most `speed`.
    pub const fn limit(speed: i32) -> Self {
        Self {
            limit: Some(speed),
            ..Self::NONE
        }
    }

    /// Both rules at once: the lowest absolute speed, the highest minimum and the lowest limit.
    pub fn and(self, other: Self) -> Self {
        fn least(a: Option<i32>, b: Option<i32>) -> Option<i32> {
            match (a, b) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        }
        Self {
            absolute: least(self.absolute, other.absolute),
            limit: least(self.limit, other.limit),
            min: self.min.max(other.min),
        }
    }

    /// Whether the rule changes nothing.
    pub const fn is_none(self) -> bool {
        self.absolute.is_none() && self.limit.is_none() && self.min.is_none()
    }
}

/// The effects that set, raise or hold down their wearer's speed beyond the flat and percent sums
/// of their [`StatDelta`](crate::StatDelta): Dota's modifiers with `MOVESPEED_ABSOLUTE`,
/// `MOVESPEED_ABSOLUTE_MIN` or `MOVESPEED_LIMIT`, one row each. None hangs on the rank of what
/// laid it.
const EFFECT_MOVE_RULES: &[(EffectId, MoveRule)] = &[
    (
        EffectId::CHRONOSPHERE_SELFBUFF,
        MoveRule::absolute(crate::heroes::faceless_void::stats::CHRONOSPHERE_MOVE_SPEED),
    ),
    (
        EffectId::WILL_O_WISP,
        MoveRule::limit(crate::heroes::keeper_of_the_light::stats::WILL_O_WISP_MOVE_SPEED),
    ),
];

/// The rule `effect` lays on its wearer's movement speed: none for most.
pub fn effect_move_rule(effect: EffectId) -> MoveRule {
    EFFECT_MOVE_RULES
        .iter()
        .find(|(of, _)| *of == effect)
        .map_or(MoveRule::NONE, |(_, rule)| *rule)
}

/// Everything a unit's movement speed is folded from, each part in Dota's terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MoveFold {
    /// The base speed and every flat bonus on it: what the percentages multiply.
    pub flat: Fixed,
    /// Every percent change summed, in basis points.
    pub pct_bp: i32,
    /// Percent changes finer than a basis point, in percent: a fading haste.
    pub fractional_pct: Fixed,
    /// What is added after the percentages and raises the highest speed by as much: the river's
    /// Wandering Waters. No slow takes from it.
    pub post_flat: Fixed,
    /// The lowest speed a moving unit keeps.
    pub lowest: Fixed,
    /// The highest speed, before [`MoveFold::post_flat`] raises it; none for a unit whose cap
    /// is lifted.
    pub highest: Option<Fixed>,
    /// A speed set outright: what else changes the speed counts for nothing while it holds.
    pub absolute: Option<Fixed>,
    /// The least the unit moves at, whatever slows it.
    pub min: Fixed,
    /// The most the unit moves at, whatever hastes it.
    pub limit: Option<Fixed>,
}

impl MoveFold {
    /// A unit that moves at `flat` with nothing else on it.
    pub const fn of(flat: Fixed) -> Self {
        Self {
            flat,
            pct_bp: 0,
            fractional_pct: Fixed::ZERO,
            post_flat: Fixed::ZERO,
            lowest: Fixed::ZERO,
            highest: None,
            absolute: None,
            min: Fixed::ZERO,
            limit: None,
        }
    }

    /// Takes in one effect's rule, at `scale_bp` of its nominal speeds: the lowest absolute, the
    /// highest minimum and the lowest limit win.
    pub fn add_rule(&mut self, rule: MoveRule, scale_bp: i32) {
        let at = |speed: i32| scaled_bp(Fixed::from_int(speed), scale_bp);
        if let Some(speed) = rule.absolute {
            let speed = at(speed);
            self.absolute = Some(self.absolute.map_or(speed, |held| held.min(speed)));
        }
        if let Some(speed) = rule.min {
            self.min = self.min.max(at(speed));
        }
        if let Some(speed) = rule.limit {
            let speed = at(speed);
            self.limit = Some(self.limit.map_or(speed, |held| held.min(speed)));
        }
    }
}

/// The speed a unit moves at, from everything [`MoveFold`] holds. A unit with no pace of its own
/// (a building, a ward) stays still unless something sets its speed outright.
pub fn fold(parts: &MoveFold) -> Fixed {
    let speed = match parts.absolute {
        Some(speed) => speed,
        None if parts.flat <= Fixed::ZERO => parts.flat,
        None => paced(parts),
    };
    let speed = if parts.min > Fixed::ZERO {
        speed.max(parts.min)
    } else {
        speed
    };
    parts.limit.map_or(speed, |limit| speed.min(limit))
}

/// The flat speed times one plus every percent change, the terrain's bonus added after, held
/// within the lowest and highest speed.
fn paced(parts: &MoveFold) -> Fixed {
    let one = i128::from(Fixed::ONE.raw);
    // Percent changes finer than a basis point stay in the product: a fading haste's midpoint
    // lies at exactly half its duration.
    let multiplier = (i128::from(rules::NOMINAL_BP + parts.pct_bp) * one
        + i128::from(parts.fractional_pct.raw) * 100)
        .max(0);
    let raw = i128::from(parts.flat.raw) * multiplier / (i128::from(rules::NOMINAL_BP) * one)
        + i128::from(parts.post_flat.raw);
    let speed = Fixed {
        raw: raw.clamp(0, i128::from(i32::MAX)) as i32,
    };
    let speed = speed.max(parts.lowest);
    parts
        .highest
        .map_or(speed, |highest| speed.min(highest + parts.post_flat))
}

fn scaled_bp(value: Fixed, bp: i32) -> Fixed {
    let raw = i64::from(value.raw) * i64::from(bp) / i64::from(rules::NOMINAL_BP);
    Fixed {
        raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::Fixed;

    use super::{MoveFold, MoveRule, fold};

    fn walker(flat: i32) -> MoveFold {
        MoveFold {
            lowest: Fixed::from_int(100),
            highest: Some(Fixed::from_int(550)),
            ..MoveFold::of(Fixed::from_int(flat))
        }
    }

    #[test]
    fn the_terrain_bonus_is_added_after_the_percentages() {
        let parts = MoveFold {
            pct_bp: -6500,
            post_flat: Fixed::from_ratio(97, 2),
            ..walker(280)
        };
        assert_eq!(fold(&parts), Fixed::from_int(98) + Fixed::from_ratio(97, 2));
    }

    #[test]
    fn the_terrain_bonus_raises_the_highest_speed_by_itself() {
        let parts = MoveFold {
            pct_bp: 10_000,
            post_flat: Fixed::from_int(150),
            ..walker(400)
        };
        assert_eq!(fold(&parts), Fixed::from_int(700));
    }

    #[test]
    fn an_absolute_speed_replaces_every_other_part() {
        let mut parts = MoveFold {
            pct_bp: 5_000,
            ..walker(300)
        };
        parts.add_rule(MoveRule::absolute(1000), 10_000);
        assert_eq!(fold(&parts), Fixed::from_int(1000));
    }

    #[test]
    fn a_limit_holds_down_what_a_minimum_raises() {
        let parts = MoveFold {
            min: Fixed::from_int(550),
            limit: Some(Fixed::from_int(200)),
            ..walker(300)
        };
        assert_eq!(fold(&parts), Fixed::from_int(200));
    }

    #[test]
    fn a_unit_without_a_pace_stays_still() {
        assert_eq!(fold(&walker(0)), Fixed::ZERO);
    }
}
