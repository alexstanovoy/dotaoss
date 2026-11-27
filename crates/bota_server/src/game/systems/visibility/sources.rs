//! Extra sight from effects and transient objects.

use bota_core::heroes::skywrath_mage::data::{
    SKYWRATH_MAGE_ARCANE_BOLT_V, SKYWRATH_MAGE_CONCUSSIVE_SHOT_V,
};
use bota_core::{ModifierKind, rules};
use bota_proto::{AbilityId, EffectId, Team, Vec2};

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
        self.ordinary.extend(world.temporary_sights());
        for entity in world.entities.iter() {
            let Some(at) = world.pos(entity) else {
                continue;
            };
            self.ordinary.extend(world.projectile_sights(entity, at));
            self.detection.extend(world.dropped_gem_sight(entity, at));
            world.gather_marked_sights(entity, at, self);
        }
        self.gather_zone_sights(world);
        self.detection.extend(world.chronosphere_sights());
        self.detection.extend(world.sticky_snare_sights());
        self.remnants.extend(world.aether_remnant_sights());
    }

    fn gather_zone_sights(&mut self, world: &World) {
        self.ordinary.extend(world.item_wave_d_sights());
        world.add_hoodwink_sights(&mut self.ordinary);
        self.ordinary
            .extend(world.pugna.drains.iter().filter_map(|link| {
                if link.ally || !world.alive(link.caster) {
                    return None;
                }
                Some((
                    *world.team.get(link.caster)?,
                    world.pos(link.target)?,
                    1,
                    true,
                ))
            }));
        self.ordinary
            .extend(world.sniper.shrapnel_zones.iter().filter_map(|zone| {
                (world.tick >= zone.active_at && world.tick <= zone.expires_at).then_some((
                    zone.team,
                    zone.center,
                    zone.radius,
                    true,
                ))
            }));
        self.ordinary.extend(world.linear_wave_sights());
        self.ordinary
            .extend(world.ground_zones.iter().filter_map(|zone| {
                (zone.vision_radius > 0 && zone.remaining_ticks > 0).then_some((
                    zone.team,
                    zone.center,
                    zone.vision_radius,
                    false,
                ))
            }));
        self.ordinary.extend(world.vine_sights());
        self.ordinary
            .extend(world.treant.eyes.iter().filter_map(|eye| {
                (world.alive(eye.unit) && world.trees.spot(eye.tree).is_some()).then_some((
                    eye.team,
                    eye.at,
                    eye.vision_radius,
                    true,
                ))
            }));
        self.ordinary
            .extend(world.map.base_blockers.iter().map(|blocker| {
                (
                    blocker.team,
                    blocker.at,
                    bota_core::BASE_BLOCKER_VISION,
                    false,
                )
            }));
    }
}

impl World {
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
                            bota_core::widened(
                                rules::STORM_BOLT_VISION_RADIUS,
                                self.aoe_bonus_of(proj.owner),
                            ),
                            true,
                        ));
                    }
                    TrackingPayload::SpellHit {
                        ability: AbilityId::ARCANE_BOLT,
                        ..
                    } => self.lv_int(proj.owner, &SKYWRATH_MAGE_ARCANE_BOLT_V.bolt_vision, 0),
                    TrackingPayload::SpellHit {
                        ability: AbilityId::CONCUSSIVE_SHOT,
                        ..
                    } => self.lv_aoe(proj.owner, &SKYWRATH_MAGE_CONCUSSIVE_SHOT_V.shot_vision, 0),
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

    fn gather_marked_sights(&self, entity: Entity, at: Vec2, out: &mut SightSources) {
        let Some(modifiers) = self.modifiers.get(entity) else {
            return;
        };
        let alive = self.alive(entity);
        for held in modifiers.active() {
            let effect = held.kind.effect_id();
            let detection = match held.kind {
                ModifierKind::SoulDamage {
                    true_sight_and_vision: true,
                    ..
                } => 200,
                _ if effect == EffectId::BLOODSEEKER_THIRST_VISION => THIRST_VISION_RADIUS,
                _ if effect == EffectId::SLARDAR_AMPLIFY_DAMAGE => CORROSIVE_HAZE_VISION_RADIUS,
                _ => 0,
            };
            let Some(source) = held.source else {
                continue;
            };
            let Some(&side) = self.team.get(source) else {
                continue;
            };
            if detection > 0 {
                out.detection.push((side, at, detection, detection, false));
            }
            if !alive {
                continue;
            }
            let vision = match effect {
                EffectId::ASSASSINATE_TARGET => rules::ASSASSINATE_VISION_RADIUS,
                EffectId::BOUNTY_HUNTER_TRACK => {
                    if self.has_bonus_key(source, "special_bonus_unique_bounty_hunter_8") {
                        self.stats
                            .get(entity)
                            .map_or(400, |stats| stats.vision.to_int().max(400))
                    } else {
                        400
                    }
                }
                _ => continue,
            };
            out.ordinary.push((side, at, vision, true));
        }
    }
}
