//! Shared homing spell projectile system (`TrackingProjectile`).

use bota_core::{facing_towards, move_towards, per_tick, rules};
use bota_proto::{EventKind, Inflictor, Team, Vec2};

use crate::engine::Entity;
use crate::game::{Event, EventVisibility, TrackingPayload, TrackingProjectile, World, wire_id};

impl World {
    /// Spawns a homing [`TrackingProjectile`] at `from` belonging to `side`.
    pub(crate) fn spawn_tracking_projectile(
        &mut self,
        from: Vec2,
        side: Team,
        proj: TrackingProjectile,
    ) -> Entity {
        let missile = self.spawn_placed(from, facing_towards(from, proj.last_pos), side);
        self.tracking.insert(missile, proj);
        missile
    }

    /// Emits `EventKind::Landed` with fog/invis privacy: only teams that can see `target`
    /// receive the event, and `source_told_to` is gated by [`World::who_may_name`].
    pub(crate) fn emit_projectile_landed(
        &mut self,
        missile: Entity,
        inflictor: Inflictor,
        owner: Entity,
        target: Entity,
        at: Vec2,
    ) {
        let visible_to = self.who_may_know(target, None);
        if visible_to != EventVisibility::Nobody {
            self.events.push(Event::Fact {
                kind: EventKind::Landed {
                    inflictor,
                    caster: Some(wire_id(owner)),
                    at,
                    missile: Some(wire_id(missile)),
                },
                visible_to,
                gold_hidden_from: None,
                source_told_to: self.who_may_name(Some(owner)),
            });
        }
    }

    /// Returns `true` if `victim` is spell-immune or absorbs `missile` with a spell block.
    pub(crate) fn projectile_spell_blocked(&mut self, missile: Entity, victim: Entity) -> bool {
        if self.is_spell_blocked(victim, false) {
            return true;
        }
        let side = self.team.get(missile).copied().unwrap_or(Team::Neutral);
        let hit = super::spell_block::absorb(
            victim,
            side,
            &mut self.abilities,
            &self.stats,
            &self.modifiers,
            &self.team,
            self.wtf,
        );
        if let Some(b) = hit {
            self.tell_ability_triggered(b.unit, b.ability);
        }
        hit.is_some()
    }

    /// Advances all in-flight [`TrackingProjectile`] entities by one tick.
    pub(crate) fn tick_tracking_projectiles(&mut self) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            let Some(mut proj) = self.tracking.get(entity).copied() else {
                continue;
            };
            if !matches!(proj.payload, TrackingPayload::ConcussiveGrenade { .. })
                && self.alive(proj.target)
                && let Some(pos) = self.pos(proj.target)
            {
                proj.last_pos = pos;
            }
            let step = per_tick(rules::units(proj.speed));
            let Some((next, facing)) = self.transform.get_mut(entity).map(|at| {
                let next = move_towards(at.pos, proj.last_pos, step);
                at.facing = facing_towards(at.pos, proj.last_pos);
                at.pos = next;
                (next, at.facing)
            }) else {
                if let TrackingPayload::StormBolt {
                    carrying_sven: true,
                    ..
                } = proj.payload
                {
                    self.release_stormbolt_sven(proj.owner, proj.last_pos, None);
                } else if matches!(proj.payload, TrackingPayload::DeathSeeker { .. }) {
                    self.release_death_seeker(proj.owner, proj.last_pos);
                }
                if let TrackingPayload::Assassinate { .. } = proj.payload {
                    self.clear_assassinate_mark(proj.owner, proj.target);
                }
                self.tracking.remove(entity);
                self.discard(entity);
                continue;
            };

            if let TrackingPayload::StormBolt {
                ref mut carrying_sven,
                ..
            } = proj.payload
                && *carrying_sven
            {
                if self.alive(proj.owner)
                    && self.is_stormbolt_hidden(proj.owner)
                    && self.has_scepter(proj.owner)
                {
                    if let Some(sven_t) = self.transform.get_mut(proj.owner) {
                        sven_t.pos = next;
                        sven_t.facing = facing;
                    }
                } else {
                    if self.alive(proj.owner) && self.is_stormbolt_hidden(proj.owner) {
                        self.release_stormbolt_sven(proj.owner, next, None);
                    }
                    *carrying_sven = false;
                }
            } else if matches!(proj.payload, TrackingPayload::DeathSeeker { .. })
                && self.alive(proj.owner)
                && self.is_death_seeker_hidden(proj.owner)
                && let Some(necro_t) = self.transform.get_mut(proj.owner)
            {
                necro_t.pos = next;
                necro_t.facing = facing;
            }

            if matches!(proj.payload, TrackingPayload::ConcussiveGrenade { .. })
                && let Some(side) = self.team.get(entity).copied()
            {
                self.add_fow_viewer(side, next, rules::CONCUSSIVE_GRENADE_FOW_RADIUS, 1);
            }

            if next == proj.last_pos {
                self.resolve_tracking_impact(entity, proj);
                if let TrackingPayload::Assassinate { .. } = proj.payload {
                    self.clear_assassinate_mark(proj.owner, proj.target);
                }
                self.tracking.remove(entity);
                self.discard(entity);
            } else {
                self.tracking.insert(entity, proj);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    /// Disjoints all in-flight disjointable [`TrackingProjectile`]s targeting `unit`.
    pub(crate) fn disjoint_tracking_projectiles(&mut self, unit: Entity) {
        let entities = self.take_entity_snapshot();
        for entity in entities.iter().copied() {
            if let Some(proj) = self.tracking.get(entity).copied()
                && proj.disjointable
                && proj.target == unit
            {
                if let TrackingPayload::StormBolt {
                    carrying_sven: true,
                    ..
                } = proj.payload
                    && let Some(at) = self.pos(entity)
                {
                    self.release_stormbolt_sven(proj.owner, at, None);
                }
                if let TrackingPayload::Assassinate { .. } = proj.payload {
                    self.clear_assassinate_mark(proj.owner, proj.target);
                }
                self.tracking.remove(entity);
                self.discard(entity);
            }
        }
        self.recycle_entity_snapshot(entities);
    }

    fn resolve_tracking_impact(&mut self, missile: Entity, proj: TrackingProjectile) {
        match proj.payload {
            TrackingPayload::StormBolt { .. } => self.storm_bolt_impact(missile, proj),
            TrackingPayload::QopDagger { .. } => self.qop_dagger_impact(missile, proj),
            TrackingPayload::ScreamBolt { .. } => self.scream_bolt_impact(missile, proj),
            TrackingPayload::ParalyzingCask { .. } => self.paralyzing_cask_impact(missile, proj),
            TrackingPayload::MaledictSpread { .. } => self.maledict_spread_impact(missile, proj),
            TrackingPayload::DeathWardShot { .. } => self.death_ward_shot_impact(missile, proj),
            TrackingPayload::ItemEffect { .. } => self.item_effect_impact(missile, proj),
            TrackingPayload::EchoSlam { .. } => self.echo_slam_impact(missile, proj),
            TrackingPayload::DeathPulse { .. } => self.death_pulse_impact(missile, proj),
            TrackingPayload::DeathSeeker { .. } => self.death_seeker_impact(missile, proj),
            TrackingPayload::Assassinate { .. } => self.assassinate_impact(missile, proj),
            TrackingPayload::ConcussiveGrenade { .. } => {
                self.concussive_grenade_impact(missile, proj)
            }
            TrackingPayload::Gush { .. } => self.gush_impact(missile, proj),
            TrackingPayload::DeadInTheWater { .. } => self.dead_in_the_water_impact(missile, proj),
            TrackingPayload::ViperStrike { .. } => self.viper_strike_impact(missile, proj),
            TrackingPayload::RocketBarrage { .. } => self.rocket_barrage_impact(missile, proj),
        }
    }
}
