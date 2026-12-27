//! Sniper's abilities: Shrapnel, Headshot, Take Aim, Concussive Grenade (Shard),
//! Keen Scope (innate), and Assassinate.

use dotaoss_core::{keen_scope_per_100_milli, rules as r};
use dotaoss_proto::{AbilityId as A, Fixed, Team, Vec2};

use crate::engine::Entity;
use crate::game::World;

/// Headshot's chance stream, kept from when its PRD source sat at a fixed far place.
pub const HEADSHOT_PRD_STREAM: u8 = 250;
pub const ASSASSINATE_MARK_MAX_TICKS: u32 = 12 * r::TICKS_PER_SECOND;

pub fn dist_units(a: Vec2, b: Vec2) -> i32 {
    (((a.distance_squared(b) as u64).isqrt() as i64) >> Fixed::FRAC_BITS) as i32
}

impl World {
    /// Innate — Keen Scope: distance-scaled percentage bonus Physical attack damage (excludes buildings).
    pub fn keen_scope_bonus(&self, atk: Entity, target: Entity) -> i32 {
        if !self.has_ability_or_innate(atk, A::KEEN_SCOPE)
            || !self.passive_active(atk, A::KEEN_SCOPE)
            || self.wears_illusion(atk)
            || self.structure(target)
        {
            return 0;
        }
        let (Some(from), Some(to), Some(stats)) =
            (self.pos(atk), self.pos(target), self.stats.get(atk))
        else {
            return 0;
        };
        let dist = dist_units(from, to).max(0);
        let level = self.level.get(atk).map_or(1, |l| l.0.max(1));
        let per_100_milli = keen_scope_per_100_milli(level);
        ((i64::from(stats.damage.max(0)) * i64::from(dist) * i64::from(per_100_milli))
            / (i64::from(r::KEEN_SCOPE_DISTANCE) * 100_000)) as i32
    }
    pub fn shrapnel_sights(&self) -> impl Iterator<Item = (Team, Vec2, i32, bool)> + '_ {
        self.owned_effects
            .records
            .shrapnel_zones
            .iter()
            .filter(|zone| self.tick >= zone.active_at && self.tick <= zone.expires_at)
            .map(|zone| (zone.team, zone.center, zone.radius, true))
    }
}
