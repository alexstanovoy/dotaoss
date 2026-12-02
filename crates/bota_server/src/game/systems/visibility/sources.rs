//! Extra sight from effects and transient objects.

use bota_core::{ModifierKind, rules};
use bota_proto::{EffectId, Team, Vec2};

use crate::game::{Entity, TrackingPayload, WavePayload, World};

use super::super::{bloodseeker::THIRST_VISION_RADIUS, slardar::CORROSIVE_HAZE_VISION_RADIUS};
use super::{DetectionSight, RemnantSight};

#[derive(Clone, Default)]
pub(crate) struct SightSources {
    pub ordinary: Vec<(Team, Vec2, i32, bool)>,
    pub detection: Vec<DetectionSight>,
    pub remnants: Vec<RemnantSight>,
}

impl SightSources {
    pub fn gather(&mut self, world: &World) {
        self.ordinary.clear();
        self.detection.clear();
        self.remnants.clear();
        world.visit_ordinary_sights(|side, at, radius, flying| {
            self.ordinary.push((side, at, radius, flying));
            false
        });
        world.visit_detection_sights(|sight| {
            self.detection.push(sight);
            false
        });
        self.remnants.extend(world.aether_remnant_sights());
    }
}

impl World {
    /// Visits every dynamic ordinary sight source (`(team, at, radius, flying)`), stopping early
    /// as soon as `visit` returns `true`. Shared by `SightSources::gather` and `side_sees_circle`.
    pub(super) fn visit_ordinary_sights(
        &self,
        mut visit: impl FnMut(Team, Vec2, i32, bool) -> bool,
    ) -> bool {
        let night = self.time_of_day().night;
        let death = self.death_visions.0.iter().any(|dv| {
            let r = if night {
                dv.night_radius
            } else {
                dv.day_radius
            };
            dv.until > self.tick && r > 0 && visit(dv.side, dv.at, r, false)
        });
        if death
            || self
                .temporary_sights()
                .any(|(s, p, r, f)| visit(s, p, r, f))
        {
            return true;
        }
        let entities = self.entities.iter().any(|entity| {
            let Some(at) = self.pos(entity) else {
                return false;
            };
            self.projectile_sights(entity, at)
                .any(|(s, p, r, f)| visit(s, p, r, f))
                || self
                    .dropped_gem_sight(entity, at)
                    .is_some_and(|(s, p, r, f)| visit(s, p, r, f))
                || self.visit_marked_sights(entity, at, &mut visit)
        });
        entities || self.visit_zone_sights(&mut visit)
    }

    fn visit_zone_sights(&self, visit: &mut impl FnMut(Team, Vec2, i32, bool) -> bool) -> bool {
        if !self.hoodwink.bolts.is_empty() || !self.hoodwink.sharpshooters.is_empty() {
            let mut hoodwink = Vec::new();
            self.add_hoodwink_sights(&mut hoodwink);
            if hoodwink.into_iter().any(|(s, p, r, f)| visit(s, p, r, f)) {
                return true;
            }
        }
        let drains = self.pugna.drains.iter().filter_map(|link| {
            (!link.ally && self.alive(link.caster))
                .then(|| {
                    Some((
                        *self.team.get(link.caster)?,
                        self.pos(link.target)?,
                        1,
                        true,
                    ))
                })
                .flatten()
        });
        let eyes = self.treant.eyes.iter().filter_map(|eye| {
            (self.alive(eye.unit) && self.trees.spot(eye.tree).is_some()).then_some((
                eye.team,
                eye.at,
                eye.vision_radius,
                true,
            ))
        });
        let blockers = self
            .active_base_blockers()
            .iter()
            .map(|b| (b.team, b.at, bota_core::BASE_BLOCKER_VISION, false));
        self.ground_distiller_sights()
            .chain(drains)
            .chain(self.shrapnel_sights())
            .chain(self.linear_wave_sights())
            .chain(self.ground_zone_sights())
            .chain(self.vine_sights())
            .chain(eyes)
            .chain(blockers)
            .any(|(side, at, radius, flying)| visit(side, at, radius, flying))
    }

    pub(super) fn visit_detection_sights(
        &self,
        mut visit: impl FnMut(DetectionSight) -> bool,
    ) -> bool {
        let chronos = self.chronosphere_sights().enumerate().any(
            |(idx, (team, center, vision, radius, flying))| {
                let provider = self
                    .faceless_void
                    .chronospheres
                    .get(idx)
                    .and_then(|dome| self.owner_seat_of(dome.caster));
                visit((team, center, vision, radius, flying, provider))
            },
        );
        chronos
            || self
                .sticky_snare_sights()
                .any(|(s, at, v, ts, f)| visit((s, at, v, ts, f, None)))
    }
    fn projectile_sights(
        &self,
        entity: Entity,
        at: Vec2,
    ) -> impl Iterator<Item = (Team, Vec2, i32, bool)> {
        let side = self.team.get(entity).copied();
        let tracking = self
            .tracking
            .get(entity)
            .zip(side)
            .and_then(|(proj, side)| {
                let radius = match proj.payload {
                    TrackingPayload::StormBolt { .. } => {
                        return Some((
                            side,
                            at,
                            self.widened_units_of(proj.owner, rules::STORM_BOLT_VISION_RADIUS),
                            true,
                        ));
                    }
                    TrackingPayload::SpellHit { ability, .. } => {
                        self.skywrath_projectile_vision(proj.owner, ability)
                    }
                    _ => 0,
                };
                (radius > 0).then_some((side, at, radius, true))
            });
        let wave = self
            .ground_wave
            .get(entity)
            .zip(side)
            .and_then(|(wave, side)| {
                let radius = match wave.payload {
                    WavePayload::GushWave { vision_radius, .. } => vision_radius,
                    WavePayload::SluggerBody { vision, .. } if vision > 0 => vision,
                    _ => return None,
                };
                Some((side, at, radius, true))
            });
        tracking.into_iter().chain(wave)
    }

    fn classify_marked_sight(kind: ModifierKind) -> Option<(bool, i32)> {
        if matches!(
            kind,
            ModifierKind::SoulDamage {
                true_sight_and_vision: true,
                ..
            }
        ) {
            return Some((false, 200));
        }
        match kind.effect_id() {
            EffectId::BLOODSEEKER_THIRST_VISION => Some((false, THIRST_VISION_RADIUS)),
            EffectId::SLARDAR_AMPLIFY_DAMAGE => Some((false, CORROSIVE_HAZE_VISION_RADIUS)),
            EffectId::ASSASSINATE_TARGET => Some((false, rules::ASSASSINATE_VISION_RADIUS)),
            EffectId::BOUNTY_HUNTER_TRACK => Some((true, 400)),
            _ => None,
        }
    }

    pub(crate) fn record_mark_sight(&mut self, target: Entity, modifier: &crate::game::Modifier) {
        let Some((is_track, _)) = Self::classify_marked_sight(modifier.kind) else {
            return;
        };
        let Some(source) = modifier.source else {
            return;
        };
        let effect = modifier.kind.effect_id();
        let Some((side, full_track_vision)) =
            self.mark_reveal_info(target, effect, source, is_track)
        else {
            return;
        };
        if let Some(rec) = self
            .item_wave_c
            .mark_sights
            .iter_mut()
            .find(|r| r.target == target && r.effect == effect && r.source == source)
        {
            rec.side = side;
            rec.full_track_vision = full_track_vision;
        } else {
            self.item_wave_c.mark_sights.push(
                crate::game::systems::item_runtime::MarkSightRecord {
                    target,
                    effect,
                    source,
                    side,
                    full_track_vision,
                },
            );
        }
    }

    pub(crate) fn sync_mark_sights(&mut self) {
        let mut live = Vec::new();
        for entity in self.entities.iter() {
            if !self.alive(entity) {
                continue;
            }
            let Some(modifiers) = self.modifiers.get(entity) else {
                continue;
            };
            for held in modifiers.active() {
                let Some((is_track, _)) = Self::classify_marked_sight(held.kind) else {
                    continue;
                };
                let Some(source) = held.source else {
                    continue;
                };
                let effect = held.kind.effect_id();
                let Some((side, full_track_vision)) =
                    self.mark_reveal_info(entity, effect, source, is_track)
                else {
                    continue;
                };
                live.push(crate::game::systems::item_runtime::MarkSightRecord {
                    target: entity,
                    effect,
                    source,
                    side,
                    full_track_vision,
                });
            }
        }
        self.item_wave_c.mark_sights = live;
    }

    fn visit_marked_sights(
        &self,
        entity: Entity,
        at: Vec2,
        visit: &mut impl FnMut(Team, Vec2, i32, bool) -> bool,
    ) -> bool {
        if !self.alive(entity)
            || self
                .stats
                .get(entity)
                .is_some_and(|stats| stats.true_sight_immune || stats.out_of_world)
        {
            return false;
        }
        let Some(modifiers) = self.modifiers.get(entity) else {
            return false;
        };
        let debuff_immune = crate::game::has_debuff_immunity(modifiers);
        for held in modifiers.active() {
            if crate::game::disabled_in(&self.modifiers, held)
                || crate::game::modifier_suppressed_by_immunity(held, debuff_immune)
            {
                continue;
            }
            let Some((is_track, base_vision)) = Self::classify_marked_sight(held.kind) else {
                continue;
            };
            let Some(source) = held.source else {
                continue;
            };
            let effect = held.kind.effect_id();
            let Some((side, full_track)) = self.mark_reveal_info(entity, effect, source, is_track)
            else {
                continue;
            };
            let vision = if is_track && full_track {
                self.stats
                    .get(entity)
                    .map_or(base_vision, |stats| stats.vision.to_int().max(base_vision))
            } else {
                base_vision
            };
            if visit(side, at, vision, true) {
                return true;
            }
        }
        false
    }

    fn mark_reveal_info(
        &self,
        target: Entity,
        effect: EffectId,
        source: Entity,
        is_track: bool,
    ) -> Option<(Team, bool)> {
        if let Some(side) = self.team.get(source).copied() {
            let full =
                is_track && self.has_bonus_key(source, "special_bonus_unique_bounty_hunter_8");
            return Some((side, full));
        }
        if let Some(rec) = self
            .item_wave_c
            .mark_sights
            .iter()
            .find(|r| r.target == target && r.effect == effect && r.source == source)
        {
            return Some((rec.side, rec.full_track_vision));
        }
        self.entities
            .death_attribution(source)
            .and_then(|attr| attr.team)
            .map(|side| (side, false))
    }
}
