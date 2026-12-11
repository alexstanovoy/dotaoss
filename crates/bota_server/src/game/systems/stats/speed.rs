//! Movement speed: the percent changes of a unit's pace, folded into the speed it walks at.

use bota_core::heroes::dark_seer::data::DARK_SEER_SURGE_V as SURGE_V;
use bota_core::heroes::treant::data::TREANT_OVERGROWTH_V as OVERGROWTH_V;
use bota_core::heroes::weaver::data::WEAVER_SHUKUCHI_V;
use bota_core::heroes::windrunner::data::WINDRUNNER_TAILWIND_V;
use bota_core::{ModifierKind, item_def, rules};
use bota_proto::{AbilityId, EffectId, Fixed};

use crate::game::AbilityBook;

use super::{Derivation, Pace, scaled_bp, stat_talent_learned, super_bloom_value};

/// Movement speed as Dota works it out: the flat pace (the unit's own, its
/// boots and what else adds whole units) times one plus every percent change
/// summed, held within [`rules::MIN_MOVE_SPEED`] and
/// [`rules::MAX_MOVE_SPEED`], both at the pace scale applied to the unit
/// (nominal unless its world's paces are scaled); a unit whose pace is
/// `unbounded` (Dota's courier) keeps only the lower limit. A unit with no
/// pace of its own (a building, a ward) stays still.
fn paced(
    flat: Fixed,
    pace: &Pace,
    scale_bp: i32,
    unbounded: bool,
    slow_resist_bp: i32,
    max_move_speed: i32,
) -> Fixed {
    if flat <= Fixed::ZERO {
        return flat;
    }
    let limit = |speed: i32| scaled_bp(Fixed::from_int(speed), scale_bp);
    let minimum = scaled_bp(
        limit(rules::MIN_MOVE_SPEED),
        rules::NOMINAL_BP + slow_resist_bp,
    );
    let multiplier_bp = rules::NOMINAL_BP + pace.pct_bp;
    let speed = if pace.fractional_pct == Fixed::ZERO {
        scaled_bp(flat, multiplier_bp.max(0))
    } else {
        // Keep the fractional percentage through multiplication. An odd number
        // of duration ticks still has a midpoint at exactly half the duration.
        let one = i64::from(Fixed::ONE.raw);
        let multiplier =
            (i64::from(multiplier_bp) * one + i64::from(pace.fractional_pct.raw) * 100).max(0);
        let raw = i128::from(flat.raw) * i128::from(multiplier)
            / i128::from(i64::from(rules::NOMINAL_BP) * one);
        Fixed {
            raw: raw.min(i128::from(i32::MAX)) as i32,
        }
    };
    let pace = speed.max(minimum);
    if unbounded {
        pace
    } else {
        pace.min(limit(max_move_speed))
    }
}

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
    pub(super) fn settle_movement_speed(&mut self) {
        let wearer = self.intermediate.wearer;
        let tailwind_cap =
            tailwind_speed_cap(self.ranks.learned(AbilityId::TAILWIND).is_some(), self.book);
        let max_ms = rules::MAX_MOVE_SPEED;
        let transform = self.cx.transform.get(self.entity);
        let in_water = transform.is_some_and(|t| self.cx.in_water(t.pos));
        let stream_bonus = if in_water
            && self.kind.move_speed > 0
            && let Some(t) = transform
            && let Some(dir) = bota_core::stream_dir(self.cx.water_streams, t.pos, true)
        {
            bota_core::wandering_waters_bonus_speed(t.facing, dir)
        } else {
            0
        };
        self.now.move_speed += Fixed::from_int(stream_bonus);
        if in_water
            && self.working.effect(EffectId::MENDING).any(|held| {
                held.inflictor == Some(bota_proto::Inflictor::Item(bota_proto::ItemId(170)))
            })
        {
            let pct = bota_core::item_def(bota_proto::ItemId(170))
                .map_or(10, |def| def.value_int("water_movespeed"));
            self.sums.pace.change(pct);
        }
        if !wearer.broken
            && self.ranks.learned(AbilityId::GEOMANCY).is_some()
            && transform.is_some()
            && !in_water
        {
            let pct = bota_core::heroes::meepo::data::MEEPO_GEOMANCY_V
                .dirt_move_speed
                .at(0)
                .int();
            self.sums.pace.change(pct);
        }
        if !wearer.broken && self.cx.meepo.near_trees.contains(&self.entity) {
            self.sums.extra_hp_regen += Fixed::from_int(
                bota_core::heroes::meepo::data::MEEPO_GEOMANCY_V
                    .tree_regen
                    .at(0)
                    .int(),
            );
        }
        let rush_speed = self
            .working
            .effect(EffectId::PHANTOM_RUSH_BOOST)
            .next()
            .and_then(|held| self.cx.modifiers.cached_radius(held));
        self.now.move_speed = match rush_speed.or(self.sums.absolute_pace) {
            Some(pace) => Fixed::from_int(pace),
            None => paced(
                self.now.move_speed,
                &self.sums.pace,
                self.pace_scale_bp,
                self.kind.unbounded_pace
                    || self.working.iter().any(|m| {
                        matches!(m.kind, ModifierKind::Journey { .. })
                            || matches!(
                                m.kind,
                                ModifierKind::StatMod { flags, .. }
                                    | ModifierKind::Periodic { flags, .. }
                                    if flags.has(bota_core::ModFlags::UNBOUNDED_SPEED)
                            )
                    })
                    || (!wearer.broken && self.ranks.learned(AbilityId::THIRST).is_some()),
                self.now.slow_resist_bp,
                max_ms.max(tailwind_cap) + stream_bonus,
            ),
        };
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
        if floor > 0 {
            self.now.move_speed = self
                .now
                .move_speed
                .max(scaled_bp(Fixed::from_int(floor), self.pace_scale_bp));
        }
        self.now.hasted = self.sums.pace.hasted || floor >= bota_core::HASTE_RUNE_SPEED;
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
                    let cap = item_def(bota_proto::ItemId::SILVER_EDGE)
                        .map_or(200, |d| d.value_int("max_movement_speed"))
                        .max(1);
                    self.now.move_speed = self.now.move_speed.min(Fixed::from_int(cap));
                }
                _ => {}
            }
        }
        if super::super::phoenix::sun_ray_locks_move_speed(self.modifiers) {
            self.now.move_speed = Fixed::ZERO;
        }
    }
}
