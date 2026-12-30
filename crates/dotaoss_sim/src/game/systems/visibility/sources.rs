//! Extra sight from effects and transient objects.

use std::collections::BTreeMap;

use dotaoss_core::{
    ModifierKind, SightCone, effect_def, heroes::invoker::data::INVOKER_SUN_STRIKE_V, rules,
};
use dotaoss_proto::{Angle, Team, Vec2};

use crate::game::{BlastKind, Entity, TrackingPayload, World};

use super::{DetectionSight, RemnantSight, effect_caster_team};

pub fn sight_cone(
    facing: Angle,
    modifiers: Option<&crate::game::Modifiers>,
) -> Option<dotaoss_core::SightCone> {
    SightCone::from_effects(
        facing,
        modifiers?.active().map(|held| held.kind.effect_id()),
    )
}

#[derive(Clone, Default)]
pub struct SightSources {
    pub ordinary: OrdinarySources,
    pub detection: Vec<DetectionSight>,
    pub remnants: Vec<RemnantSight>,
}

#[derive(Clone, Default)]
pub struct OrdinarySources {
    pub areas: Vec<(Team, Vec2, i32, bool)>,
    pub cones: BTreeMap<Entity, SightCone>,
}

impl SightSources {
    pub fn gather(&mut self, world: &World) {
        self.ordinary.areas.clear();
        self.ordinary.cones.clear();
        self.ordinary
            .cones
            .extend(world.modifiers.iter().filter_map(|(entity, modifiers)| {
                let facing = world.transform.get(entity)?.facing;
                Some((entity, sight_cone(facing, Some(modifiers))?))
            }));
        self.detection.clear();
        self.remnants.clear();
        world.visit_ordinary_sights(|side, at, radius, flying| {
            self.ordinary.areas.push((side, at, radius, flying));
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
    /// Visits every ordinary sight source (`(team, at, radius, flying)`), including static map
    /// base blockers, stopping early as soon as `visit` returns `true`. Shared by
    /// `SightSources::gather` and `side_sees_circle`.
    pub fn visit_ordinary_sights(
        &self,
        mut visit: impl FnMut(Team, Vec2, i32, bool) -> bool,
    ) -> bool {
        self.visit_dynamic_ordinary_sights(&mut visit)
            || self
                .active_base_blockers()
                .iter()
                .any(|b| visit(b.team, b.at, dotaoss_core::BASE_BLOCKER_VISION, false))
    }

    /// Visits every dynamic ordinary sight source (`(team, at, radius, flying)`), excluding
    /// static map base blockers (already derived from `MapDef` by `dotaoss_core::vision`).
    pub fn visit_dynamic_ordinary_sights(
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
        let bolts = self
            .hoodwink
            .bolts
            .iter()
            .filter(|bolt| bolt.vision > 0)
            .map(|bolt| (bolt.team, bolt.pos, bolt.vision, true));
        let sun_strikes = self
            .invoker
            .blasts
            .iter()
            .filter(|blast| blast.kind == BlastKind::SunStrike)
            .filter_map(|blast| {
                let side = self.side_of_caster(blast.owner)?;
                let radius = self.invoked_aoe(blast.owner, &INVOKER_SUN_STRIKE_V.vision_distance);
                Some((side, blast.at, radius, false))
            });
        let fronts = self
            .invoker
            .fronts
            .iter()
            .filter(|front| front.wait == 0 && front.sight > 0)
            .filter_map(|front| {
                let side = self.side_of_caster(front.owner)?;
                Some((side, front.pos, front.sight, true))
            });
        let eyes = self.treant.eyes.iter().filter_map(|eye| {
            (self.alive(eye.unit) && self.trees.spot(eye.tree).is_some()).then_some((
                eye.team,
                eye.at,
                eye.vision_radius,
                true,
            ))
        });
        self.ground_distiller_sights()
            .chain(bolts)
            .chain(sun_strikes)
            .chain(fronts)
            .chain(self.fling_sights())
            .chain(self.shrapnel_sights())
            .chain(self.ground_zone_sights())
            .chain(self.vine_sights())
            .chain(eyes)
            .any(|(side, at, radius, flying)| visit(side, at, radius, flying))
    }

    /// The side of a caster, which its spells keep when it is gone.
    pub fn side_of_caster(&self, caster: Entity) -> Option<Team> {
        self.team
            .get(caster)
            .copied()
            .or_else(|| self.entities.death_attribution(caster)?.team)
    }

    pub fn visit_detection_sights(&self, mut visit: impl FnMut(DetectionSight) -> bool) -> bool {
        self.owned_effects.records.ground_zones.iter().any(|zone| {
            zone.true_sight_radius > 0
                && visit((
                    zone.team,
                    zone.center,
                    zone.vision_radius,
                    zone.true_sight_radius,
                    true,
                    self.owner_seat_of(zone.owner),
                    true,
                ))
        }) || self.visit_sticky_snare_sights(|s, at, v, ts, f| visit((s, at, v, ts, f, None, true)))
            || self
                .sharpshooter_charge_sights()
                .any(|(team, at, radius)| visit((team, at, radius, radius, true, None, false)))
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
                            self.aoe_bonus(proj.owner)
                                .widen_units(rules::STORM_BOLT_VISION_RADIUS),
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
                let flying = matches!(
                    wave.payload,
                    crate::game::WavePayload::GushWave { .. }
                        | crate::game::WavePayload::SluggerBody { .. }
                );
                (wave.vision_radius > 0 && self.tick >= wave.launch_at).then_some((
                    side,
                    at,
                    wave.vision_radius,
                    flying,
                ))
            });
        tracking.into_iter().chain(wave)
    }

    fn visit_marked_sights(
        &self,
        entity: Entity,
        at: Vec2,
        visit: &mut impl FnMut(Team, Vec2, i32, bool) -> bool,
    ) -> bool {
        let Some(modifiers) = self.modifiers.get(entity).filter(|_| self.alive(entity)) else {
            return false;
        };
        let Some(stats) = self
            .stats
            .get(entity)
            .filter(|stats| !stats.true_sight_immune && !stats.out_of_world)
        else {
            return false;
        };
        modifiers
            .working(crate::game::has_debuff_immunity(modifiers))
            .any(|held| {
                let Some(def) =
                    effect_def(held.kind.effect_id()).filter(|def| def.caster_vision > 0)
                else {
                    return false;
                };
                if self.disabled(held) {
                    return false;
                }
                let Some(side) = effect_caster_team(held, &self.team, &self.entities) else {
                    return false;
                };
                if self.team.get(entity) == Some(&side) {
                    return false;
                }
                let radius = match held.kind {
                    ModifierKind::Track { full_vision, .. } => {
                        if full_vision {
                            i32::from(def.caster_vision).max(stats.vision.to_int())
                        } else {
                            1
                        }
                    }
                    _ => i32::from(def.caster_vision),
                };
                visit(side, at, radius, true)
            })
    }
}
