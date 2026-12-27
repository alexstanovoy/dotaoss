//! Trusted, read-only attribution of who sees each seat's hero: for a critic and marginal
//! vision credit beside the simulation, never sent on the wire. It reads the last sight
//! pass by the very rules [`World::shows`] judges a view by (height, the Roshan pit, trees
//! and terrain, invisibility and True Sight, Smoke), and asks what the opposing side would
//! still see with its Observer Wards and lit Watchers left out of ordinary sight. Sentry
//! True Sight, Dust, strikes and every other reveal stay as they are.
//!
//! The pass comes before the tick's actions and damage, which may fell a tree, kill a ward
//! or put a Watcher out. An audit after the tick reads the pass as the pass was: each
//! viewer's credit is taken as the pass gathers it, a unit where the pass found it is
//! judged on that pass's sight block, and a moved one as [`World::shows`] judged it.

use std::borrow::Cow;

use dotaoss_core::SightBlock;
use dotaoss_proto::{SlotId, Team, UnitKind};

use super::{SightRow, ViewerOrigin, Visibility};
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
    pub(crate) entity: Entity,
    pub owner_seat: Option<SlotId>,
}

impl VisionCreditSource {
    /// Authoritative wire [`dotaoss_proto::EntityId`] of the credited sight source.
    #[inline]
    pub fn entity_id(&self) -> dotaoss_proto::EntityId {
        crate::game::wire_id(self.entity)
    }
}

/// What the opposing side sees of one seat's hero, at the last sight pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeroVisionAudit {
    pub seat: SlotId,
    pub(crate) hero: Entity,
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

impl HeroVisionAudit {
    /// Authoritative wire [`dotaoss_proto::EntityId`] of the audited hero.
    #[inline]
    pub fn hero_id(&self) -> dotaoss_proto::EntityId {
        crate::game::wire_id(self.hero)
    }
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

    /// Audits the hero of a single `slot` against the opposing side into `out`, reusing `out`'s
    /// storage. Leaves `out` empty when `slot` has no hero on a playable side.
    pub fn audit_hero_vision_for_slot(&self, slot: SlotId, out: &mut Vec<HeroVisionAudit>) {
        let Some((seat, hero, enemy)) = self.seats.iter().find_map(|seat| {
            (seat.slot == slot)
                .then(|| Some((seat, seat.unit?, opposing(seat.team)?)))
                .flatten()
        }) else {
            out.clear();
            return;
        };
        if out.is_empty() {
            out.push(HeroVisionAudit {
                seat: seat.slot,
                hero,
                team: seat.team,
                seen_by_enemy: false,
                seen_without_wards_or_watchers: false,
                marginal_sources: Vec::new(),
            });
        }
        let row = &mut out[0];
        row.seat = seat.slot;
        row.hero = hero;
        row.team = seat.team;
        self.audit_hero(hero, enemy, row);
        out.truncate(1);
    }

    fn audit_hero(&self, hero: Entity, enemy: Team, out: &mut HeroVisionAudit) {
        out.marginal_sources.clear();
        out.seen_by_enemy = self.shows_in(enemy, hero, false);
        out.seen_without_wards_or_watchers = self.shows_without_credited(enemy, hero);
        debug_assert!(
            !out.seen_without_wards_or_watchers || out.seen_by_enemy,
            "leaving sources out never shows more: {out:?}"
        );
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
        let audit = self.audit_row(entity);
        let sight = &self.sight_scratch;
        let shown = match audit.judged {
            Some(judged) => judged,
            None if matches!(audit.row, Cow::Borrowed(_)) => {
                if sight.pass_shared && team != Team::Neutral {
                    // Shared sight: its own side, which always sees it, shows it to both.
                    return seen.by(team);
                }
                *seen
            }
            None => self.judge_row(&audit.row),
        };
        debug_assert_eq!(
            sight.sees_row(team, &audit.row, audit.block),
            shown.by(team),
            "the audit judges {entity:?} as its view was judged"
        );
        sight.sees_row_where(team, &audit.row, audit.block, |viewer| {
            viewer.credit.is_none()
        })
    }

    /// The row an entity is judged by and the sight block of that judgement, as
    /// [`World::shows`] judges it: the pass's row on the pass's block while it stands where
    /// the pass found it; else the row and block the tick's end judged it on, while that
    /// still holds; else one judged where it stands now.
    fn audit_row(&self, entity: Entity) -> AuditRow<'_> {
        let at = self.pos(entity);
        let side = self.team.get(entity).copied();
        let sight = &self.sight_scratch;
        if let Some(row) = sight
            .row_of(entity)
            .filter(|row| row.at == at && row.team == side)
        {
            let block = sight.pass_block.as_ref().unwrap_or(&self.sight_block);
            return AuditRow {
                row: Cow::Borrowed(row),
                block,
                judged: None,
            };
        }
        let mut row = self.judged_row(entity, at, side);
        let cached = sight
            .judged
            .get(entity.index().0 as usize)
            .copied()
            .flatten()
            .filter(|judged| judged.entity == entity && judged.at == at && judged.team == side);
        let Some(judged) = cached else {
            return AuditRow {
                row: Cow::Owned(row),
                block: &self.sight_block,
                judged: None,
            };
        };
        row.hides = judged.hides;
        row.true_sight_immune = judged.true_sight_immune;
        row.target_reveal = judged.target_reveal;
        row.target_detected = judged.target_detected;
        let block = sight.judged_block.as_ref().unwrap_or(&self.sight_block);
        AuditRow {
            row: Cow::Owned(row),
            block,
            judged: Some(judged.seen),
        }
    }

    /// Every credited source of a side whose ordinary sight reaches an entity, judged as
    /// [`World::shows`] judges it.
    fn credited_sources(&self, team: Team, entity: Entity, out: &mut Vec<VisionCreditSource>) {
        let audit = self.audit_row(entity);
        let Some(at) = audit.row.at else {
            return;
        };
        let sight = &self.sight_scratch;
        let cx = (sight.pits, audit.block);
        for viewer in &sight.viewers {
            let Some(source) = viewer.credit else {
                continue;
            };
            if viewer.sees_spot(team, at, audit.row.tier, cx)
                && !out.iter().any(|held| held.entity == source.entity)
            {
                out.push(source);
            }
        }
        debug_assert!(out.len() <= sight.viewers.len());
    }

    /// Takes each viewer's credit as the pass gathers it, while the wards and Watchers it
    /// stands for are as the pass found them. Part of the sight phase; read by audits alone.
    pub(crate) fn credit_viewers(&mut self) {
        let mut viewers = std::mem::take(&mut self.sight_scratch.viewers);
        for viewer in &mut viewers {
            viewer.credit = self.credit_of(viewer.origin);
        }
        self.sight_scratch.viewers = viewers;
    }

    /// The credited source a viewer's sight is, if it is one: an Observer Ward's own sight,
    /// credited to the seat that planted it, or a Watcher's grant, to the seat that lit it.
    fn credit_of(&self, origin: ViewerOrigin) -> Option<VisionCreditSource> {
        match origin {
            ViewerOrigin::Unit(ward) => {
                self.observer_planters
                    .get(ward)
                    .map(|&owner_seat| VisionCreditSource {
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
}

/// The row an audit judges an entity by, the sight block it judges it on, and what that
/// judgement found when the tick's end cached it.
struct AuditRow<'a> {
    row: Cow<'a, SightRow>,
    block: &'a SightBlock,
    judged: Option<Visibility>,
}

const fn opposing(team: Team) -> Option<Team> {
    match team {
        Team::Radiant => Some(Team::Dire),
        Team::Dire => Some(Team::Radiant),
        Team::Neutral | Team::Demo => None,
    }
}
