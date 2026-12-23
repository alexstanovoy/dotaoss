//! How far a unit's effects reach: the radii its AoE bonuses widen.

use dotaoss_core::rules;
use dotaoss_proto::Fixed;

use crate::game::{Entity, World};

impl World {
    /// The world units an AoE bonus adds to an entity's radii that it widens: what it carries.
    pub(crate) fn aoe_bonus_of(&self, entity: Entity) -> i32 {
        self.stats.get(entity).map_or(0, |stats| stats.aoe_bonus)
    }

    /// One of an entity's radii, `radius` world units, widened by both flat `aoe_bonus` and
    /// percentage `aoe_pct`, in integer world units.
    pub(crate) fn widened_units_of(&self, entity: Entity, radius: i32) -> i32 {
        let Some(stats) = self.stats.get(entity) else {
            return radius;
        };
        let flat = dotaoss_core::widened(radius, stats.aoe_bonus);
        if stats.aoe_pct <= 0 {
            return flat;
        }
        // An integer geometry consumer rounds once, after flat and percent
        // bonuses. Keep the wide integer range of this API.
        let unit = i64::from(Fixed::ONE.raw);
        let flat_raw = i64::from(flat) * unit + i64::from(stats.aoe_bonus_fraction.raw);
        let scaled = i128::from(flat_raw) * (100 + i128::from(stats.aoe_pct));
        (scaled / i128::from(100 * unit)).clamp(0, i128::from(i32::MAX)) as i32
    }

    /// One of an entity's radii, `radius` world units, as its AoE bonus widens it: a radius its
    /// script marks `affected_by_aoe_increase` ([`dotaoss_core::is_aoe_value`], an item's
    /// [`ItemData::aoe`](dotaoss_core::ItemData::aoe)).
    pub(crate) fn widened_of(&self, entity: Entity, radius: i32) -> Fixed {
        let Some(stats) = self.stats.get(entity) else {
            return rules::units(radius);
        };
        if stats.aoe_bonus_fraction == Fixed::ZERO {
            return rules::units(self.widened_units_of(entity, radius));
        }
        let flat = rules::units(dotaoss_core::widened(radius, stats.aoe_bonus));
        (flat + stats.aoe_bonus_fraction).scale_pct(100 + stats.aoe_pct.max(0))
    }
}
