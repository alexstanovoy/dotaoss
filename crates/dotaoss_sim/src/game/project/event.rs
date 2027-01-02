//! World-level side facts, clock shift, forest, rune, and switch projection.

use dotaoss_proto::{
    MatchClock, PlantedTreeView, PortalView, SideFacts, SightView, Team, Tick, Ticks, WorldView,
};

use super::{ProjectScratch, wire_id};
use crate::game::{Entity, World};

impl World {
    /// Authoritative match clock: signed ticks relative to the horn, pause state, day/night clock,
    /// and any temporary lighting override.
    pub fn project_match_clock(&self) -> MatchClock {
        let horn = self.schedule().horn;
        let game = (i64::from(self.clock()) - i64::from(horn))
            .clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let day = self.day_clock();
        MatchClock {
            game,
            paused: self.pause.is_some(),
            day: Ticks::new(day),
            light: self.time_of_day_override(),
        }
    }

    /// Authoritative team kill scores `[Radiant, Dire]`.
    pub fn project_scores(&self) -> [u16; 2] {
        let mut scores = [0u16; 2];
        for seat in &self.seats {
            match seat.team {
                Team::Radiant => scores[0] = scores[0].saturating_add(seat.kills),
                Team::Dire => scores[1] = scores[1].saturating_add(seat.kills),
                Team::Neutral | Team::Demo => {}
            }
        }
        scores
    }

    /// Active paired hero portals (Fiend's Gate) disclosed to `viewer`.
    pub fn project_portals(&self, viewer: Option<Team>, portals: &mut Vec<PortalView>) {
        portals.clear();
        for pair in &self.underlord.portals {
            let endpoints = pair
                .endpoints
                .map(|end| self.carried(viewer, end).then(|| wire_id(end)));
            let portal = PortalView {
                team: pair.team,
                entry: pair.entry,
                exit: pair.exit,
                endpoints,
                remaining: Ticks::new(pair.remaining_ticks),
            };
            if let Some(projected) = dotaoss_core::visibility::project_portal_for_viewer(
                viewer,
                portal,
                |at| viewer.is_none_or(|team| self.can_see_point(team, at)),
                |id| self.of_wire(id).is_some_and(|e| self.carried(viewer, e)),
            ) {
                portals.push(projected);
            }
        }
        portals.truncate(dotaoss_proto::limits::MAX_PORTALS);
    }

    /// Active fog-of-war viewers (`AddFOWViewer`) and dynamic ordinary sights (projectiles,
    /// ground zones, Sun Strike, Invoker fronts, post-death vision, etc.) disclosed to `viewer`.
    pub fn project_sights(&self, viewer: Option<Team>, sights: &mut Vec<SightView>) {
        sights.clear();
        for fow in &self.fow_viewers {
            if fow.until <= self.tick {
                continue;
            }
            if viewer.is_none_or(|team| fow.side == team) {
                sights.push(SightView {
                    team: fow.side,
                    at: dotaoss_core::clamp_to_map(fow.at),
                    radius: fow.radius,
                    until: Tick::new(fow.until),
                    flying: fow.flying,
                    true_sight: fow.true_sight_radius,
                });
            }
        }
        let until = Tick::new(self.tick.saturating_add(1));
        self.visit_dynamic_ordinary_sights(|side, at, radius, flying| {
            if radius > 0 && viewer.is_none_or(|team| side == team) {
                if sights.len() >= dotaoss_proto::limits::MAX_SIGHTS {
                    return true;
                }
                sights.push(SightView {
                    team: side,
                    at: dotaoss_core::clamp_to_map(at),
                    radius,
                    until,
                    flying,
                    true_sight: dotaoss_proto::Fixed::ZERO,
                });
            }
            false
        });
        sights.truncate(dotaoss_proto::limits::MAX_SIGHTS);
    }

    /// What the snapshot of everything `full` cannot tell a side's replay: the hero each illusion
    /// images, which a unit of another seat may control, and the ability bar the other side is
    /// told of a unit when it is not the one the snapshot shows (that is its own side's).
    pub fn side_facts(&self, full: &WorldView, scratch: &mut ProjectScratch) -> SideFacts {
        let mut facts = SideFacts::default();
        self.side_facts_into(full, scratch, &mut facts);
        facts
    }

    /// Writes [`Self::side_facts`] into `facts`, recycling `facts`'s buffers and inner ability-bar `Vec`s.
    pub fn side_facts_into(
        &self,
        full: &WorldView,
        scratch: &mut ProjectScratch,
        facts: &mut SideFacts,
    ) {
        facts.tick = full.tick;
        facts.images.clear();
        for (_, mut bar) in facts.enemy_bars.drain(..) {
            bar.clear();
            scratch.spare_bars.push(bar);
        }
        for unit in &full.units {
            let Some(entity) = self.of_wire(unit.id) else {
                continue;
            };
            if let Some(illusion) = self.illusion.get(entity) {
                facts.images.push((unit.id, wire_id(illusion.of)));
            }
            if let Some(bar) = self.enemy_bar_unless_recycled(
                entity,
                &unit.abilities,
                &mut scratch.ability_slots,
                &mut scratch.spare_bars,
            ) {
                facts.enemy_bars.push((unit.id, bar));
            }
        }
        debug_assert!(facts.images.len() <= dotaoss_proto::limits::MAX_SIDE_IMAGES);
        debug_assert!(facts.enemy_bars.len() <= dotaoss_proto::limits::MAX_SIDE_BARS);
    }

    /// The forest as the viewer last saw it, or as it stands: which of the
    /// map's trees are down, and the planted trees with viewer-local stable identities.
    pub fn project_forest(
        &self,
        viewer: Option<Team>,
        down: &mut Vec<u32>,
        planted: &mut Vec<PlantedTreeView>,
    ) {
        down.clear();
        planted.clear();
        if let Some(team) = viewer {
            let known = self.trees.known(team);
            if let Some(known) = known {
                down.extend_from_slice(&known.down);
                planted.extend(known.planted_states.iter().map(|tree| tree.view));
            }
            // Open-ground Mischief tree disguises reuse the viewer's monotonic `next_planted_id`
            // counter (recorded by `Forest::learn_mischief_trees`) so planting a real tree never
            // shifts the fake tree's ID. Because a disguised hero is a living unit rather than a
            // remembered map tree, losing sight drops the entry immediately and re-spotting him
            // after fog assigns a fresh tree ID.
            let mut mischief_trees = [(
                dotaoss_proto::EntityId::new(0, 0),
                dotaoss_proto::Vec2::ZERO,
            ); 16];
            let mut count = 0usize;
            for (entity, _) in self.hero.iter() {
                let Some(slot) = mischief_trees.get_mut(count) else {
                    break;
                };
                if self.open_mischief_tree_disguise(team, entity)
                    && let Some(pos) = self.pos(entity)
                {
                    *slot = (wire_id(entity), pos);
                    count += 1;
                }
            }
            if let Some(entries) = mischief_trees.get_mut(..count) {
                let mut fallback_next = known.map_or(0, |k| k.next_planted_id());
                dotaoss_core::visibility::merge_mischief_trees(planted, entries, |entity| {
                    known
                        .and_then(|k| {
                            k.mischief_trees
                                .iter()
                                .find(|(known_id, _)| *known_id == entity)
                                .map(|&(_, id)| id)
                        })
                        .unwrap_or_else(|| {
                            let id = fallback_next;
                            fallback_next = id.saturating_add(1);
                            id
                        })
                });
            }
        } else {
            down.extend(self.trees.felled());
            planted.extend(self.trees.planted().iter().map(|tree| PlantedTreeView {
                id: tree.id,
                pos: tree.at,
                kind: tree.kind,
            }));
        }
    }

    /// One rune on the ground, or nothing when the entity is not one.
    pub fn project_rune(
        &self,
        viewer: Option<Team>,
        entity: Entity,
    ) -> Option<dotaoss_proto::RuneView> {
        let crate::game::Rune {
            kind, gold, spot, ..
        } = *self.rune.get(entity)?;
        let at = self.transform.get(entity)?;
        Some(dotaoss_proto::RuneView {
            id: wire_id(entity),
            pos: at.pos,
            kind,
            gold: (kind == dotaoss_proto::RuneKind::Bounty).then_some(gold),
            seen_by: self.seen_by_sides(viewer, entity, false),
            expires_at: self
                .map
                .rune_spots
                .get(usize::from(spot))
                .and_then(|spot| {
                    dotaoss_core::rune_expires_at(
                        spot.kind,
                        self.clock(),
                        self.schedule(),
                        self.rules.opening_runes,
                    )
                })
                .map(Tick::new),
        })
    }

    pub fn project_cheats(&self) -> Option<dotaoss_proto::CheatSwitches> {
        self.cheats.then_some(dotaoss_proto::CheatSwitches {
            all_vision: self.all_vision,
            creeps: !self.creeps_halted,
            free_spells: self.wtf,
            towers: !self.demo_settings.towers_disabled,
            regen: !self.demo_settings.regen_disabled,
            xp: !self.demo_settings.xp_disabled,
        })
    }
}
