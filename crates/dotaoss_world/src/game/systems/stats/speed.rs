//! Movement speed: the percent changes of a unit's pace, folded into the speed it walks at.

use dotaoss_core::heroes::dark_seer::data::DARK_SEER_SURGE_V as SURGE_V;
use dotaoss_core::heroes::treant::data::TREANT_OVERGROWTH_V as OVERGROWTH_V;
use dotaoss_core::heroes::weaver::data::WEAVER_SHUKUCHI_V;
use dotaoss_core::heroes::windrunner::data::WINDRUNNER_TAILWIND_V;
use dotaoss_core::{HASTE_RUNE_SPEED, ModifierKind, MoveFold, MoveRule, item_def, rules};
use dotaoss_proto::{AbilityId, EffectId, Fixed};

use crate::game::AbilityBook;

use super::{Derivation, scaled_bp, stat_talent_learned, super_bloom_value};

/// A speed taken to a percent of itself, worked out in `i64` and clamped
/// to what a [`Fixed`] holds.
pub(super) fn scaled(speed: Fixed, pct: i32) -> Fixed {
    let raw = i64::from(speed.raw) * i64::from(pct) / 100;
    Fixed {
        raw: raw.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    }
}

fn tailwind_speed_cap(has_tailwind: bool, book: Option<&AbilityBook>) -> i32 {
    if !has_tailwind {
        return rules::MAX_MOVE_SPEED;
    }
    WINDRUNNER_TAILWIND_V
        .max_movespeed
        .value
        .talented(0, |key| book.is_some_and(|b| b.has_talent_key(key)))
        .int()
}

impl<'a, 'data> Derivation<'a, 'data> {
    /// Folds what the unit's sources added up to into the speed it moves at, in Dota's order
    /// ([`dotaoss_core::move_speed::fold`]): every limit at the pace scale applied to the unit
    /// (nominal unless its world's paces are scaled).
    pub(super) fn settle_movement_speed(&mut self) {
        let wearer = self.intermediate.wearer;
        let transform = self.cx.transform.get(self.entity);
        let in_water = transform.is_some_and(|t| self.cx.in_water(t.pos));
        if in_water
            && self.working.effect(EffectId::MENDING).any(|held| {
                held.inflictor == Some(dotaoss_proto::Inflictor::Item(dotaoss_proto::ItemId(170)))
            })
        {
            let pct = dotaoss_core::item_def(dotaoss_proto::ItemId(170))
                .map_or(10, |def| def.value_int("water_movespeed"));
            self.sums.pace.change(pct);
        }
        if !wearer.broken
            && self.ranks.learned(AbilityId::GEOMANCY).is_some()
            && transform.is_some()
        {
            let (dirt, trees) = match self.cx.meepo.geomancy_of(self.entity) {
                Some(stacks) => (i32::from(stacks.dirt), i32::from(stacks.trees)),
                None => (i32::from(!in_water), 0),
            };
            if dirt > 0 {
                let pct = dotaoss_core::heroes::meepo::data::MEEPO_GEOMANCY_V
                    .dirt_move_speed
                    .at(0)
                    .int();
                self.sums.pace.change(pct * dirt);
            }
            if trees > 0 {
                self.sums.extra_hp_regen += Fixed::from_int(
                    dotaoss_core::heroes::meepo::data::MEEPO_GEOMANCY_V
                        .tree_regen
                        .at(0)
                        .int()
                        * trees,
                );
            }
        }
        let parts = self.move_fold(transform);
        self.now.move_speed = dotaoss_core::move_speed::fold(&parts);
        self.now.hasted = self.sums.pace.hasted || self.sums.min_pace_floor >= HASTE_RUNE_SPEED;
        if self.working.has(EffectId::SUPER_BLOOM) {
            self.now.move_speed = Fixed::from_int(super_bloom_value(&OVERGROWTH_V.movement_speed));
        }
        super::super::lycan::apply_lycan_form(
            &mut self.now,
            self.working.iter(),
            self.cx.night,
            self.pace_scale_bp,
            self.cx.modifiers,
        );
        for held in self.working.iter() {
            match held.kind {
                ModifierKind::DeadInTheWater {
                    max_speed,
                    dragging: true,
                    ..
                } => self.now.move_speed = self.now.move_speed.min(Fixed::from_int(max_speed)),
                ModifierKind::SilverEdgeBreak => {
                    let cap = item_def(dotaoss_proto::ItemId::SILVER_EDGE)
                        .map_or(200, |d| d.value_int("max_movement_speed"))
                        .max(1);
                    self.now.move_speed = self.now.move_speed.min(Fixed::from_int(cap));
                }
                _ => {}
            }
        }
        if super::super::pangolier::gyroshell_locks_move_speed(self.modifiers)
            || super::super::primal_beast::onslaught_locks_move_speed(self.modifiers)
        {
            self.now.move_speed = Fixed::from_ratio(1, 1000);
        }
        if super::super::phoenix::sun_ray_locks_move_speed(self.modifiers) {
            self.now.move_speed = Fixed::ZERO;
        }
        self.ride_steered_cyclone();
    }

    /// Walks a unit that steers its own cyclone (Wind Waker's) at the cyclone's speed. Dota still
    /// shows the unit's own, and all that grows with a unit's speed grows with that one.
    fn ride_steered_cyclone(&mut self) {
        let steered = self.working.iter().find_map(|held| match held.kind {
            ModifierKind::Cyclone { movable_speed, .. } if movable_speed > 0 => Some(movable_speed),
            _ => None,
        });
        self.now.speed_outside_cyclone = steered.map(|_| self.now.move_speed);
        if let Some(speed) = steered {
            self.now.move_speed = Fixed::from_int(speed);
        }
    }

    /// The parts of the unit's speed: the flat pace its sources summed into its stat block, the
    /// percent changes, the river's flow, the limits and what sets the speed outright.
    fn move_fold(&mut self, transform: Option<&crate::game::Transform>) -> MoveFold {
        let scale = self.pace_scale_bp;
        let limit = |speed: i32| scaled_bp(Fixed::from_int(speed), scale);
        let flowing = self.kind.move_speed > 0;
        let post_flat = transform
            .filter(|_| flowing)
            .and_then(|t| Some((t, self.cx.stream_flow(t.pos)?)))
            .map_or(Fixed::ZERO, |(t, flow)| {
                dotaoss_core::wandering_waters_bonus(t.facing, flow)
            });
        let tailwind_cap =
            tailwind_speed_cap(self.ranks.learned(AbilityId::TAILWIND).is_some(), self.book);
        let unbounded = self.kind.unbounded_pace
            || self.working.iter().any(|m| {
                matches!(m.kind, ModifierKind::Journey { .. })
                    || matches!(
                        m.kind,
                        ModifierKind::StatMod { flags, .. }
                            | ModifierKind::Periodic { flags, .. }
                            if flags.has(dotaoss_core::ModFlags::UNBOUNDED_SPEED)
                    )
            })
            || (!self.intermediate.wearer.broken
                && self.ranks.learned(AbilityId::THIRST).is_some());
        let mut parts = MoveFold {
            pct_bp: self.sums.pace.pct_bp,
            fractional_pct: self.sums.pace.fractional_pct,
            post_flat,
            lowest: scaled_bp(
                limit(rules::MIN_MOVE_SPEED),
                rules::NOMINAL_BP + self.now.slow_resist_bp,
            ),
            highest: (!unbounded).then(|| limit(rules::MAX_MOVE_SPEED.max(tailwind_cap))),
            ..MoveFold::of(self.now.move_speed)
        };
        let rush_speed = self
            .working
            .effect(EffectId::PHANTOM_RUSH_BOOST)
            .next()
            .and_then(|held| self.cx.modifiers.cached_radius(held));
        parts.add_rule(self.sums.move_rule, rules::NOMINAL_BP);
        if let Some(speed) =
            super::super::lich::sinister_gaze_move_speed(self.working.iter(), self.cx.modifiers)
        {
            parts.add_rule(MoveRule::absolute(speed).and(MoveRule::limit(speed)), scale);
        }
        if let Some(speed) = rush_speed {
            parts.absolute = Some(Fixed::from_int(speed));
        }
        let mut floor = self.sums.min_pace_floor;
        if self.working.has(EffectId::DARK_SEER_SURGE) {
            let surge = SURGE_V
                .speed_boost
                .value
                .levels
                .first()
                .map_or(550, |d| d.int());
            floor = floor.max(surge);
        }
        if self.working.has(EffectId::WEAVER_SHUKUCHI) {
            let shukuchi = WEAVER_SHUKUCHI_V
                .min_movespeed_override
                .value
                .talented(0, |key| {
                    stat_talent_learned(self.cx.seats, self.entity, self.book, key)
                })
                .int();
            floor = floor.max(shukuchi);
        }
        self.sums.min_pace_floor = floor;
        parts.add_rule(
            MoveRule {
                min: (floor > 0).then_some(floor),
                ..MoveRule::NONE
            },
            scale,
        );
        parts
    }
}
