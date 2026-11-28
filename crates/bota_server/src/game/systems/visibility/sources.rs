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
        self.ordinary.extend(world.temporary_sights());
        for entity in world.entities.iter() {
            let Some(at) = world.pos(entity) else {
                continue;
            };
            self.ordinary.extend(world.projectile_sights(entity, at));
            self.ordinary.extend(world.dropped_gem_sight(entity, at));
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
        self.ordinary.extend(world.shrapnel_sights());
        self.ordinary.extend(world.linear_wave_sights());
        self.ordinary.extend(world.ground_zone_sights());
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

    fn gather_marked_sights(&self, entity: Entity, at: Vec2, out: &mut SightSources) {
        if !self.alive(entity)
            || self
                .stats
                .get(entity)
                .is_some_and(|stats| stats.true_sight_immune || stats.out_of_world)
        {
            return;
        }
        let Some(modifiers) = self.modifiers.get(entity) else {
            return;
        };
        let debuff_immune = crate::game::has_debuff_immunity(modifiers);
        for held in modifiers.active() {
            if crate::game::disabled_in(&self.modifiers, held)
                || crate::game::modifier_suppressed_by_immunity(held, debuff_immune)
            {
                continue;
            }
            let Some(side) = self.mark_reveal_side(entity, held.source) else {
                continue;
            };
            let effect = held.kind.effect_id();
            let vision = match held.kind {
                ModifierKind::SoulDamage {
                    true_sight_and_vision: true,
                    ..
                } => 200,
                _ => match effect {
                    EffectId::BLOODSEEKER_THIRST_VISION => THIRST_VISION_RADIUS,
                    EffectId::SLARDAR_AMPLIFY_DAMAGE => CORROSIVE_HAZE_VISION_RADIUS,
                    EffectId::ASSASSINATE_TARGET => rules::ASSASSINATE_VISION_RADIUS,
                    EffectId::BOUNTY_HUNTER_TRACK => {
                        let full = held.source.is_some_and(|source| {
                            self.has_bonus_key(source, "special_bonus_unique_bounty_hunter_8")
                        });
                        if full {
                            self.stats
                                .get(entity)
                                .map_or(400, |stats| stats.vision.to_int().max(400))
                        } else {
                            400
                        }
                    }
                    _ => continue,
                },
            };
            out.ordinary.push((side, at, vision, true));
        }
    }

    fn mark_reveal_side(&self, target: Entity, source: Option<Entity>) -> Option<Team> {
        if let Some(side) = source.and_then(|caster| self.team.get(caster).copied()) {
            return Some(side);
        }
        source?;
        match self.team.get(target).copied()? {
            Team::Radiant => Some(Team::Dire),
            Team::Dire => Some(Team::Radiant),
            Team::Neutral => None,
        }
    }
}
