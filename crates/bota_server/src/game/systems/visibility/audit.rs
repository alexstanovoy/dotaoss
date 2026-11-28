//! Trusted, read-only attribution of who sees each seat's hero: for a critic and marginal
//! vision credit beside the simulation, never sent on the wire. It reads the last sight
//! pass by the very rules [`World::shows`] judges a view by (height, the Roshan pit, trees
//! and terrain, invisibility and True Sight, Smoke), and asks what the opposing side would
//! still see with its Observer Wards and lit Watchers left out of ordinary sight. Sentry
//! True Sight, Dust, strikes and every other reveal stay as they are.

use std::borrow::Cow;

use bota_proto::{Inflictor, ItemId, SlotId, Team, UnitKind};

use super::{SightRow, SightViewer, ViewerOrigin};
use crate::game::{Entity, World};

/// The kind of sight source an audit credits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisionSourceKind {
    ObserverWard,
    Watcher,
}

/// One credited source of ordinary sight: an Observer Ward, credited to the seat whose
/// unit planted it, or a lit Watcher, credited to the seat whose unit lit it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisionCreditSource {
    pub kind: VisionSourceKind,
    pub entity: Entity,
    pub owner_seat: Option<SlotId>,
}

/// What the opposing side sees of one seat's hero, at the last sight pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeroVisionAudit {
    pub seat: SlotId,
    pub hero: Entity,
    pub team: Team,
    /// Exactly `world.shows(enemy_team, hero)` before the match's end lifts the fog.
    pub seen_by_enemy: bool,
    /// Whether `enemy_team` would still see `hero` with its Observer Wards and Watchers
    /// left out of ordinary sight, and its True Sight, Dust and reveals kept.
    pub seen_without_wards_or_watchers: bool,
    /// The enemy Observer Wards and Watchers whose ordinary sight reaches `hero` while it
    /// is seen: each earns `1/k` of the sighting when `seen_by_enemy &&
    /// !seen_without_wards_or_watchers`. Empty while it is not seen.
    pub marginal_sources: Vec<VisionCreditSource>,
}

impl World {
    /// Audits every seat's hero of a side against the other side into `out`, one row per
    /// seat in seat order. Rows and their source lists are reused, so a caller that keeps
    /// `out` between ticks allocates nothing once their sizes have settled.
    pub fn audit_hero_vision(&self, out: &mut Vec<HeroVisionAudit>) {
        let mut filled = 0;
        for seat in &self.seats {
            let (Some(hero), Some(enemy)) = (seat.unit, opposing(seat.team)) else {
                continue;
            };
            if filled == out.len() {
                out.push(HeroVisionAudit {
                    seat: seat.slot,
                    hero,
                    team: seat.team,
                    seen_by_enemy: false,
                    seen_without_wards_or_watchers: false,
                    marginal_sources: Vec::new(),
                });
            }
            let row = &mut out[filled];
            row.seat = seat.slot;
            row.hero = hero;
            row.team = seat.team;
            self.audit_hero(hero, enemy, row);
            filled += 1;
        }
        out.truncate(filled);
        debug_assert!(out.len() <= self.seats.len());
    }

    fn audit_hero(&self, hero: Entity, enemy: Team, out: &mut HeroVisionAudit) {
        out.marginal_sources.clear();
        out.seen_by_enemy = self.shows_in(enemy, hero, false);
        out.seen_without_wards_or_watchers = self.shows_without_credited(enemy, hero);
        if out.seen_by_enemy {
            self.credited_sources(enemy, hero, &mut out.marginal_sources);
        }
    }

    /// [`World::shows`] before the fog lifts, with credited sources left out of ordinary
    /// sight: the same substitution, trance, and moved-entity judgement.
    fn shows_without_credited(&self, team: Team, entity: Entity) -> bool {
        if self.specialist_substituted(entity) {
            return false;
        }
        if self.trance_reveals(team, entity) {
            return true;
        }
        let Some(seen) = self.visibility.get(entity) else {
            return false;
        };
        let row = self.audit_row(entity);
        let sight = &self.sight_scratch;
        if let Cow::Borrowed(passed) = row {
            if self.all_vision && team != Team::Neutral {
                // Shared sight: its own side, which always sees it, shows it to both.
                return seen.by(team);
            }
            debug_assert_eq!(
                sight.sees_row(team, passed, &self.sight_block),
                seen.by(team),
                "the audit reads the pass as the pass wrote it"
            );
        }
        sight.sees_row_where(team, &row, &self.sight_block, |viewer| {
            self.credited(viewer).is_none()
        })
    }

    /// The row an entity is judged by, as [`World::shows`] judges it: the last pass's when
    /// it still stands where that pass found it, else one judged where it stands now.
    fn audit_row(&self, entity: Entity) -> Cow<'_, SightRow> {
        let at = self.pos(entity);
        let side = self.team.get(entity).copied();
        match self.sight_scratch.row_of(entity) {
            Some(row) if row.at == at && row.team == side => Cow::Borrowed(row),
            _ => Cow::Owned(self.judged_row(entity, at, side)),
        }
    }

    /// Every credited source of a side whose ordinary sight reaches an entity now.
    fn credited_sources(&self, team: Team, entity: Entity, out: &mut Vec<VisionCreditSource>) {
        let row = self.audit_row(entity);
        let Some(at) = row.at else {
            return;
        };
        let sight = &self.sight_scratch;
        let cx = (sight.pits, &self.sight_block);
        for viewer in &sight.viewers {
            let Some(source) = self.credited(viewer) else {
                continue;
            };
            if viewer.sees_spot(team, at, row.tier, cx)
                && !out.iter().any(|held| held.entity == source.entity)
            {
                out.push(source);
            }
        }
        debug_assert!(out.len() <= sight.viewers.len());
    }

    /// The credited source a viewer's ordinary sight is, if it is one: an Observer Ward's
    /// own sight, or a Watcher's grant.
    fn credited(&self, viewer: &SightViewer) -> Option<VisionCreditSource> {
        match viewer.origin {
            ViewerOrigin::Unit(ward) => {
                self.observer_planter(ward)
                    .map(|owner_seat| VisionCreditSource {
                        kind: VisionSourceKind::ObserverWard,
                        entity: ward,
                        owner_seat,
                    })
            }
            ViewerOrigin::Grant(watcher) if self.kind.get(watcher) == Some(&UnitKind::Watcher) => {
                Some(VisionCreditSource {
                    kind: VisionSourceKind::Watcher,
                    entity: watcher,
                    owner_seat: self.watcher_lighter(watcher),
                })
            }
            ViewerOrigin::Grant(_) | ViewerOrigin::Shown => None,
        }
    }

    /// For an Observer Ward, the seat whose unit planted it (none for a unit of no seat);
    /// nothing for any other unit. A ward is told apart by the item that stood it, which its
    /// timed life remembers with its planter: a Sentry shares its kind.
    fn observer_planter(&self, ward: Entity) -> Option<Option<SlotId>> {
        if self.kind.get(ward) != Some(&UnitKind::Ward) {
            return None;
        }
        let life = self
            .modifiers
            .get(ward)?
            .active()
            .find(|held| matches!(held.kind, bota_core::ModifierKind::TimedLife))?;
        (life.inflictor == Some(Inflictor::Item(ItemId::OBSERVER_WARD)))
            .then(|| life.source.and_then(|planter| self.owner_seat_of(planter)))
    }
}

const fn opposing(team: Team) -> Option<Team> {
    match team {
        Team::Radiant => Some(Team::Dire),
        Team::Dire => Some(Team::Radiant),
        Team::Neutral => None,
    }
}
