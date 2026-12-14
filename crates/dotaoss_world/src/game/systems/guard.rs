//! Keeping guarded structures untouchable until what shields them falls.

use dotaoss_core::{ModifierKind, StructureId, Until, kind_def};
use dotaoss_proto::{Team, UnitKind};

use crate::game::{Modifier, World};

use crate::engine::Entity;

/// The structures each side has standing, by the id naming each: what the
/// map's protection rules are judged against, gathered in one walk.
#[derive(Clone, Debug, Default)]
struct StandingStructures(Vec<(Team, StructureId)>);

impl StandingStructures {
    /// Whether nothing a side has left standing answers to an id.
    fn all_down(&self, side: Team, id: StructureId) -> bool {
        !self.0.contains(&(side, id))
    }

    /// Whether a side has lost enough for a condition to hold.
    fn condition_met(&self, side: Team, until: &Until) -> bool {
        match until {
            Until::Down(id) => self.all_down(side, *id),
            Until::AnyOf(each) => each.iter().any(|one| self.condition_met(side, one)),
            Until::AllOf(each) => each.iter().all(|one| self.condition_met(side, one)),
            Until::Never => false,
        }
    }
}

impl World {
    /// The id that names a structure: a tower by its lane and tier, a
    /// barracks by its lane and creeps, any filler, any Ancient.
    fn structure_id(&self, entity: Entity) -> Option<StructureId> {
        match self.kind.get(entity)? {
            UnitKind::Tower => Some(StructureId::Tower {
                lane: self.lane.get(entity)?.0,
                tier: self.tier.get(entity)?.0,
            }),
            UnitKind::Barracks => Some(StructureId::Barracks {
                lane: self.lane.get(entity)?.0,
                ranged: self.rax.get(entity)?.ranged,
            }),
            UnitKind::Filler => Some(StructureId::Filler),
            UnitKind::Ancient => Some(StructureId::Ancient),
            _ => None,
        }
    }

    /// Lays out afresh, in `standing`, every structure each side still has.
    fn gather_standing(&self, standing: &mut StandingStructures) {
        standing.0.clear();
        for entity in self.entities.iter() {
            if let (Some(team), Some(id)) = (self.team.get(entity), self.structure_id(entity))
                && self.alive(entity)
            {
                standing.0.push((*team, id));
            }
        }
    }

    /// Whether nothing a side has left standing answers to an id.
    pub fn all_down(&self, side: Team, id: StructureId) -> bool {
        let mut standing = StandingStructures::default();
        self.gather_standing(&mut standing);
        standing.all_down(side, id)
    }

    /// Whether a structure may be struck yet.
    ///
    /// Every rule naming it must be satisfied; one no rule names is open
    /// from the first tick.
    pub fn structure_open(&self, entity: Entity) -> bool {
        let mut standing = StandingStructures::default();
        self.gather_standing(&mut standing);
        self.structure_open_among(&standing, entity)
    }

    fn structure_open_among(&self, standing: &StandingStructures, entity: Entity) -> bool {
        let (Some(side), Some(id)) = (self.team.get(entity).copied(), self.structure_id(entity))
        else {
            return true;
        };
        if self.rules.side_towers_invulnerable
            && matches!(
                id,
                StructureId::Tower { lane, tier: 1 } if lane != dotaoss_core::rules::LANE_MID
            )
        {
            return false;
        }
        self.map
            .protection
            .iter()
            .filter(|rule| rule.guarded == id)
            .all(|rule| standing.condition_met(side, &rule.until))
    }

    /// Puts on each Outpost its capture guard while it holds, and takes it
    /// off once it no longer does: while its home side holds it and every
    /// tier-two tower of that side stands ([`dotaoss_core::OUTPOST_OPENS`]).
    pub(crate) fn wear_capture_guards(&mut self) {
        if !self.objectives.has(dotaoss_proto::ObjectiveKind::Outposts) {
            return;
        }
        let outposts = self.snapshot_component(|world| &world.outpost);
        let mut standing = StandingStructures(std::mem::take(&mut self.standing_structures));
        self.gather_standing(&mut standing);
        for &outpost in &outposts {
            let home = self.outpost.get(outpost).expect("snapshotted outpost").home;
            let holds = self.team.get(outpost) == Some(&home)
                && !standing.condition_met(home, &dotaoss_core::OUTPOST_OPENS);
            let worn = self.modifiers.get(outpost).is_some_and(|on_it| {
                on_it
                    .active()
                    .any(|held| held.kind == ModifierKind::CaptureGuard)
            });
            if holds && !worn {
                self.put_modifier(
                    outpost,
                    Modifier::new(ModifierKind::CaptureGuard, None, None, None),
                );
            } else if !holds && worn {
                self.take_modifier(outpost, ModifierKind::CaptureGuard, None);
            }
        }
        self.standing_structures = standing.0;
        self.recycle_entity_snapshot(outposts);
    }

    /// Marks every structure the map still guards untouchable.
    ///
    /// Runs right after stats are derived; the guard is worn as
    /// [`Stats::invulnerable`](crate::game::Stats::invulnerable).
    pub fn guard_structures(&mut self) {
        let mut standing = StandingStructures(std::mem::take(&mut self.standing_structures));
        self.gather_standing(&mut standing);
        for entity in self.entities.iter() {
            let Some(kind) = self.kind.get(entity).copied() else {
                continue;
            };
            if !kind_def(kind).structure || self.structure_open_among(&standing, entity) {
                continue;
            }
            if let Some(stats) = self.stats.get_mut_untracked(entity)
                && !stats.invulnerable
            {
                stats.invulnerable = true;
                self.dirty_stats.note_invulnerability_overlay(entity);
            }
        }
        self.standing_structures = standing.0;
    }

    /// Makes untouchable every hero whose seat a cheat made invulnerable.
    pub fn guard_cheated_heroes(&mut self) {
        for index in 0..self.seats.len() {
            let seat = &self.seats[index];
            if !seat.invulnerable {
                continue;
            }
            if let Some(unit) = seat.unit
                && let Some(stats) = self.stats.get_mut_untracked(unit)
                && !stats.invulnerable
            {
                stats.invulnerable = true;
                self.dirty_stats.note_invulnerability_overlay(unit);
            }
        }
    }
}
