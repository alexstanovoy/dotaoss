//! World-level side facts, clock shift, forest, rune, and switch projection.

use dotaoss_proto::{SideFacts, Team, Tick, WorldView};

use super::{ProjectScratch, wire_id};
use crate::game::{Entity, World};

impl World {
    /// The world through one side's fog of war.
    /// How far cheats moved the clocks, absent while they never did.
    pub(super) fn clock_shift(&self) -> Option<dotaoss_proto::ClockShift> {
        (self.clock_shift != dotaoss_proto::ClockShift::default()).then_some(self.clock_shift)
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
    pub(crate) fn side_facts_into(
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
    /// map's trees are down, and where the planted ones stand.
    pub(super) fn project_forest(
        &self,
        viewer: Option<Team>,
        down: &mut Vec<u32>,
        planted: &mut Vec<dotaoss_proto::Vec2>,
    ) {
        down.clear();
        planted.clear();
        if let Some(team) = viewer {
            if let Some(known) = self.trees.known(team) {
                down.extend_from_slice(&known.down);
                planted.extend_from_slice(&known.planted);
            }
        } else {
            down.extend(self.trees.felled());
            planted.extend(self.trees.planted().iter().map(|tree| tree.at));
        }
    }

    /// One rune on the ground, or nothing when the entity is not one.
    pub(super) fn project_rune(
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

    pub(super) fn project_planted_tree_states(
        &self,
        viewer: Option<Team>,
        planted_tree_states: &mut Vec<dotaoss_proto::PlantedTreeView>,
    ) {
        planted_tree_states.clear();
        if let Some(team) = viewer {
            if let Some(known) = self.trees.known(team) {
                planted_tree_states.extend(known.planted_states.iter().map(|tree| tree.view));
            }
        } else {
            planted_tree_states.extend(self.trees.planted().iter().map(|tree| {
                dotaoss_proto::PlantedTreeView {
                    id: tree.id,
                    pos: tree.at,
                    kind: tree.kind,
                }
            }));
        }
    }

    pub(super) fn project_cheats(&self) -> Option<dotaoss_proto::CheatSwitches> {
        self.cheats.then_some(dotaoss_proto::CheatSwitches {
            all_vision: self.all_vision,
            creeps: !self.creeps_halted,
            free_spells: self.wtf,
            towers: !self.demo_settings.towers_disabled,
        })
    }
}
