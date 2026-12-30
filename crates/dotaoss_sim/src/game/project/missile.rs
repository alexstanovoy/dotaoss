//! Projectile and hook-tether projection.

use dotaoss_core::vision::visible_tether_spans;
use dotaoss_proto::{
    AbilityId, Angle, EntityId, Fixed, Inflictor, ProjectileView, Team, TetherHead, TetherSpan,
    TetherView, Vec2,
};

use super::wire_id;
use crate::game::{Entity, World};

/// High-bit index namespace for projected non-entity rolling spell fronts, guaranteed strictly
/// above every ECS entity slot index so `WorldView.projectiles` remains strictly ascending.
/// Muerta tree shots take the upper quarter (`INVOKER_FRONT_ID_BASE | (1 << 30)`).
pub(super) const INVOKER_FRONT_ID_BASE: u32 = 1 << 31;

impl World {
    /// One missile, hook, mark, line of a requiem or Blood Grenade, or
    /// nothing when the entity is none of them. Who let it go and whom it
    /// homes on are told while the viewer's units carry them; how an attack's
    /// missile looks is told with the missile.
    pub fn project_projectile(
        &self,
        viewer: Option<Team>,
        entity: Entity,
    ) -> Option<ProjectileView> {
        let (inflictor, source, target, model, disjointable) =
            self.projectile_facts(viewer, entity)?;
        let at = self.transform.get(entity)?;
        let told =
            |unit: Option<Entity>| unit.filter(|unit| self.carried(viewer, *unit)).map(wire_id);
        // Told with the target hidden too: a script reads a missile aimed at an unseen unit as a homing one.
        let homing = target.is_some();
        Some(ProjectileView {
            id: wire_id(entity),
            pos: at.pos,
            facing: at.facing,
            team: self.team.get(entity).copied().unwrap_or(Team::Neutral),
            source: told(source),
            target: told(target),
            inflictor,
            seen_by: viewer.is_none().then(|| dotaoss_proto::SeenBy {
                radiant: self.projectile_facts(Some(Team::Radiant), entity).is_some(),
                dire: self.projectile_facts(Some(Team::Dire), entity).is_some(),
            }),
            model,
            disjointable,
            homing,
        })
    }

    fn projectile_facts(&self, viewer: Option<Team>, entity: Entity) -> Option<ProjectileFacts> {
        if !self.viewer_sees(viewer, entity) && !self.own_to(viewer, entity) {
            return None;
        }
        let ability = |id| Some(Inflictor::Ability(id));
        let facts = if let Some(missile) = self.projectile.get(entity) {
            let orb = if missile.striker.is_some() {
                missile.effect.orb_ability().map(Inflictor::Ability)
            } else {
                None
            };
            let inflictor = if missile.striker.is_some() {
                orb
            } else {
                missile.inflictor
            };
            // An attack carrying an orb replaces the unit's default attack missile particle
            // with the orb's particle, keeping `inflictor` and `model` mutually exclusive.
            let model = if orb.is_some() { None } else { missile.model };
            (
                inflictor,
                missile.source,
                Some(missile.target),
                model,
                missile.striker.is_some(),
            )
        } else if let Some(flight) = self.linear_flight.get(entity) {
            (
                ability(flight.ability),
                Some(flight.owner),
                None,
                None,
                false,
            )
        } else if let Some(mark) = self.mark.get(entity) {
            // Chain links have a fixed fractional spacing that would disclose the chain's
            // hidden endpoints. Opponents receive only the visible spans.
            if mark.ability == AbilityId::MEAT_HOOK
                && viewer.is_some_and(|viewer| self.team.get(mark.owner) != Some(&viewer))
            {
                return None;
            }
            (ability(mark.ability), Some(mark.owner), None, None, false)
        } else if let Some(line) = self.requiem_line.get(entity) {
            (
                ability(AbilityId::REQUIEM),
                Some(line.owner),
                None,
                None,
                false,
            )
        } else if let Some(hook) = self.hook.get(entity) {
            (
                ability(AbilityId::MEAT_HOOK),
                Some(hook.owner),
                None,
                None,
                false,
            )
        } else if let Some(wave) = self.ground_wave.get(entity) {
            if self.tick < wave.launch_at {
                return None;
            }
            (
                ability(wave.payload.ability()),
                Some(wave.owner),
                None,
                None,
                false,
            )
        } else if let Some(proj) = self.tracking.get(entity) {
            if proj.payload.hides_fogged_target()
                && viewer.is_some_and(|side| !self.carried(Some(side), proj.target))
            {
                return None;
            }
            let target = proj.payload.targets_unit().then_some(proj.target);
            (
                Some(proj.payload.inflictor()),
                Some(proj.owner),
                target,
                None,
                proj.disjointable,
            )
        } else {
            let grenade = self.grenade.get(entity)?;
            let item = Some(Inflictor::Item(grenade.item));
            (item, Some(grenade.owner), None, None, false)
        };
        Some(facts)
    }

    /// Projects active rolling Invoker spell fronts (Chaos Meteor, Deafening Blast, Tornado)
    /// visible to their own side or any opponent with sight of the front's position.
    pub fn project_invoker_fronts(&self, viewer: Option<Team>, out: &mut Vec<ProjectileView>) {
        if self.invoker.fronts.is_empty() {
            return;
        }
        let start = out.len();
        for front in &self.invoker.fronts {
            if front.wait > 0 || front.distance_left <= Fixed::ZERO {
                continue;
            }
            let team = self.side_of_caster(front.owner).unwrap_or(Team::Neutral);
            let radius = Self::front_radius(front);
            let sees = |side: Team| side == team || self.can_see_circle(side, front.pos, radius);
            if let Some(side) = viewer
                && !sees(side)
            {
                continue;
            }
            let ability = front.kind.ability();
            let facing = if front.dir == Vec2::ZERO {
                Angle { brads: 0 }
            } else {
                dotaoss_core::facing_towards(Vec2::ZERO, front.dir)
            };
            let source = self
                .carried(viewer, front.owner)
                .then_some(wire_id(front.owner));
            let id = EntityId::new(INVOKER_FRONT_ID_BASE | (front.wire_id & 0x3fff_ffff), 1);
            out.push(ProjectileView {
                id,
                pos: front.pos,
                facing,
                team,
                source,
                target: None,
                inflictor: Some(Inflictor::Ability(ability)),
                seen_by: viewer.is_none().then(|| dotaoss_proto::SeenBy {
                    radiant: sees(Team::Radiant),
                    dire: sees(Team::Dire),
                }),
                model: None,
                disjointable: false,
                homing: false,
            });
        }
        out[start..].sort_by_key(|shot| shot.id);
    }

    /// Projects active Clinkz Burning Barrage arrow waves visible to their own side or any
    /// opponent with sight of the wave's position.
    pub fn project_clinkz_waves(&self, viewer: Option<Team>, out: &mut Vec<ProjectileView>) {
        if self.clinkz.waves.is_empty() {
            return;
        }
        for wave in &self.clinkz.waves {
            let team = self
                .side_of_caster(wave.channel.caster)
                .unwrap_or(Team::Neutral);
            let radius = wave.channel.width;
            let sees =
                |side: Team| side == team || self.can_see_circle(side, wave.position, radius);
            if let Some(side) = viewer
                && !sees(side)
            {
                continue;
            }
            let facing = if wave.channel.dir == Vec2::ZERO {
                Angle { brads: 0 }
            } else {
                dotaoss_core::facing_towards(Vec2::ZERO, wave.channel.dir)
            };
            let source = self
                .carried(viewer, wave.channel.caster)
                .then_some(wire_id(wave.channel.caster));
            let id = EntityId::new(INVOKER_FRONT_ID_BASE | (wave.wire_id & 0x7fff_ffff), 1);
            out.push(ProjectileView {
                id,
                pos: wave.position,
                facing,
                team,
                source,
                target: None,
                inflictor: Some(wave.inflictor()),
                seen_by: viewer.is_none().then(|| dotaoss_proto::SeenBy {
                    radiant: sees(Team::Radiant),
                    dire: sees(Team::Dire),
                }),
                model: None,
                disjointable: false,
                homing: false,
            });
        }
    }

    pub fn project_tether(
        &self,
        entity: Entity,
        hook: &crate::game::Hook,
        at: dotaoss_proto::Vec2,
        viewer: Team,
    ) -> Option<TetherView> {
        let home = self.pos(hook.owner)?;
        let own = self.own_to(Some(viewer), entity);
        let source = self.carried(Some(viewer), hook.owner);
        let sees_head = own || self.shows_unit(viewer, entity);
        let head = sees_head.then(|| TetherHead {
            cast_direction: dotaoss_core::facing_towards(hook.from, hook.aim),
            speed: hook.speed,
            returning: hook.returning,
            caught: hook
                .caught
                .filter(|unit| self.alive(*unit) && self.carried(Some(viewer), *unit))
                .map(wire_id),
            // An opponent may use the origin for the visible hand pose while the
            // thrower is still standing there. This repeats a currently visible position.
            origin: (own || (source && home == hook.from)).then_some(hook.from),
        });
        let spans = if own {
            vec![TetherSpan {
                start: home,
                end: at,
                reaches_source: source,
                reaches_head: true,
            }]
        } else {
            visible_tether_spans(home, at, source, sees_head, |point| {
                self.sight_reaches_point(viewer, point)
            })
        };
        if head.is_none() && spans.is_empty() && !source {
            return None;
        }
        Some(TetherView {
            id: wire_id(entity),
            inflictor: Inflictor::Ability(AbilityId::MEAT_HOOK),
            viewer,
            source: source.then(|| wire_id(hook.owner)),
            head,
            spans,
        })
    }
}

type ProjectileFacts = (
    Option<Inflictor>,
    Option<Entity>,
    Option<Entity>,
    Option<dotaoss_proto::ProjectileModel>,
    bool,
);

#[cfg(test)]
mod tether_tests {
    use super::*;
    use dotaoss_proto::{Fixed, Vec2};

    fn visible_entry(head_x: i32) -> TetherSpan {
        let head = Vec2::from_ints(head_x, 0);
        let spans = visible_tether_spans(Vec2::from_ints(-96, 0), head, false, true, |spot| {
            spot.x >= Fixed::from_int(4)
        });
        let [span] = spans.as_slice() else {
            panic!("expected one continuous visible span at {head_x}: {spans:?}");
        };
        assert!(span.reaches_head);
        assert!(!span.reaches_source);
        assert_eq!(span.end, head);
        *span
    }

    #[test]
    fn the_fog_endpoint_stays_put_as_the_outbound_head_crosses_a_cell() {
        let before = visible_entry(60);
        let after = visible_entry(68);
        let length_change = (after.end.x - after.start.x) - (before.end.x - before.start.x);
        assert_eq!(
            (before.start.x, after.start.x, length_change),
            (Fixed::from_int(4), Fixed::from_int(4), Fixed::from_int(8)),
            "the chain should extend only by the head's travel"
        );
    }

    #[test]
    fn the_fog_endpoint_stays_put_as_the_returning_head_crosses_a_cell() {
        let before = visible_entry(68);
        let after = visible_entry(60);
        let length_change = (after.end.x - after.start.x) - (before.end.x - before.start.x);
        assert_eq!(
            (before.start.x, after.start.x, length_change),
            (Fixed::from_int(4), Fixed::from_int(4), Fixed::from_int(-8)),
            "the chain should retract only by the head's travel"
        );
    }

    #[test]
    fn a_throw_into_fog_keeps_its_chain_up_to_the_visible_edge() {
        let source = Vec2::from_ints(-96, 0);
        let edge = Vec2::from_ints(4, 0);
        let sees_point = |spot: Vec2| spot.x <= edge.x;
        let mut ends = Vec::new();
        for head_x in [0, 8, 60, 68, 60, 8, 0] {
            let head = Vec2::from_ints(head_x, 0);
            let spans = visible_tether_spans(source, head, true, sees_point(head), sees_point);
            let [span] = spans.as_slice() else {
                panic!("expected one continuous visible span at {head_x}: {spans:?}");
            };
            assert_eq!(span.start, source);
            assert!(span.reaches_source);
            assert_eq!(span.reaches_head, sees_point(head));
            assert!(sees_point(span.end));
            ends.push(span.end.x);
        }
        assert_eq!(
            ends,
            [0, 4, 4, 4, 4, 4, 0].map(Fixed::from_int),
            "the chain ends where sight runs out"
        );
    }

    #[test]
    fn the_visible_suffix_of_the_heads_first_cell_keeps_its_chain() {
        let head = Vec2::from_ints(8, 0);
        for source_x in [-96, 1] {
            let spans =
                visible_tether_spans(Vec2::from_ints(source_x, 0), head, false, true, |spot| {
                    spot.x >= Fixed::from_int(4)
                });
            let [span] = spans.as_slice() else {
                panic!("the visible head lost the four visible units behind it: {spans:?}")
            };
            assert!(span.reaches_head);
            assert_eq!(span.end, head);
            assert!(span.start.x >= Fixed::from_int(4));
            assert!(span.start.x < Fixed::from_int(4) + Fixed::from_ratio(1, 100));
        }
        let invisible = visible_tether_spans(Vec2::from_ints(1, 0), head, false, true, |_| true);
        assert!(
            invisible.is_empty(),
            "do not disclose an invisible source on lit ground"
        );
    }
}
