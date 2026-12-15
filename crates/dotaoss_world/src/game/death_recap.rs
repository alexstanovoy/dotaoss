//! Dota's kill cam: the damage a seat's hero took lately, kept so that its fall can be told by
//! source.
//!
//! The rules are those of the 7.42a client's panel, probed one at a time in a controlled match
//! (a hero hit by scripted blows of known size, then killed):
//! - a blow counts while it is at most [`RECAP_WINDOW_TICKS`] old at the fall, the last tick
//!   included, and the hero's falls and returns do not clear it;
//! - a blow counts for the whole points it took off the hero, each rounded up, the killing one
//!   for what was left of the hero's health; a blow that took none counts for nothing, one that
//!   removed health or was reflected counts like any other;
//! - one row to a kind of unit, not to a body: a hero's illusions and clones are the hero's row,
//!   every creep of a kind (and every tower) one row, a summon its own and not its owner's;
//! - a row holds what no ability or item dealt as `attack` and the rest by ability or item, the
//!   most damage first, five at most, with the total of everything in `total`;
//! - rows come most damaging first, the killer's like any other, five at most; when more than
//!   five kinds of unit dealt damage the heroes alone are listed, and the five most damaging.

use std::cmp::Reverse;
use std::collections::VecDeque;

use dotaoss_proto::{
    DamageKind, DeathRecap, Inflictor, MAX_RECAP_ENTRIES, MAX_RECAP_ROWS, RECAP_WINDOW_TICKS,
    RecapAttacker, RecapEntry, RecapKiller, RecapRow, UnitKind,
};

use crate::game::{Entity, Landed, World};

// The window is ten seconds of the simulation's ticks.
const _: () = assert!(RECAP_WINDOW_TICKS == 10 * dotaoss_core::rules::TICKS_PER_SECOND);

/// Most blows one seat keeps. An hour of fighting never has a hero take more than a few hundred
/// blows in ten seconds; the cap only bounds what a cheat or a bug could pile up, dropping the
/// oldest first.
pub const MAX_LEDGER_BLOWS: usize = 4_096;

/// One blow that hurt a seat's hero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LedgerBlow {
    pub tick: u32,
    pub attacker: RecapAttacker,
    pub inflictor: Option<Inflictor>,
    pub kind: DamageKind,
    /// Whole points of health it took, rounded up.
    pub amount: i32,
}

/// The blows a seat's hero took in the last [`RECAP_WINDOW_TICKS`], oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DamageLedger {
    blows: VecDeque<LedgerBlow>,
}

impl DamageLedger {
    /// Notes `blow`, dropping what is too old to count at any later fall.
    pub fn record(&mut self, blow: LedgerBlow) {
        while self
            .blows
            .front()
            .is_some_and(|old| blow.tick.saturating_sub(old.tick) > RECAP_WINDOW_TICKS)
        {
            self.blows.pop_front();
        }
        if self.blows.len() == MAX_LEDGER_BLOWS {
            self.blows.pop_front();
        }
        self.blows.push_back(blow);
    }

    /// How many blows are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.blows.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.blows.is_empty()
    }

    /// What the hero's fall at `fell_at` looks like in Dota's kill cam.
    #[must_use]
    pub fn recap(&self, fell_at: u32, killer: RecapKiller) -> DeathRecap {
        let mut sources: Vec<Source> = Vec::new();
        let mut recap = DeathRecap {
            fell_at: dotaoss_proto::Tick::new(fell_at),
            killer,
            rows: Vec::new(),
            physical: 0,
            magical: 0,
            pure: 0,
            total: 0,
        };
        let counted = self
            .blows
            .iter()
            .filter(|blow| fell_at.saturating_sub(blow.tick) <= RECAP_WINDOW_TICKS);
        for blow in counted {
            let sum = match blow.kind {
                DamageKind::Physical => &mut recap.physical,
                DamageKind::Magical => &mut recap.magical,
                DamageKind::Pure => &mut recap.pure,
            };
            *sum = sum.saturating_add(blow.amount);
            recap.total = recap.total.saturating_add(blow.amount);
            match sources
                .iter_mut()
                .find(|source| source.attacker == blow.attacker)
            {
                Some(source) => source.add(blow),
                None => {
                    let mut source = Source::new(blow.attacker);
                    source.add(blow);
                    sources.push(source);
                }
            }
        }
        if sources.len() > MAX_RECAP_ROWS {
            sources.retain(|source| matches!(source.attacker, RecapAttacker::Hero(_)));
        }
        // A stable sort: sources of equal damage keep the order of their first blow.
        sources.sort_by_key(|source| Reverse(source.row.total));
        sources.truncate(MAX_RECAP_ROWS);
        recap.rows = sources.into_iter().map(Source::finish).collect();
        recap
    }
}

/// One attacker's blows as they are summed.
struct Source {
    attacker: RecapAttacker,
    row: RecapRow,
    entries: Vec<RecapEntry>,
}

impl Source {
    fn new(attacker: RecapAttacker) -> Source {
        Source {
            attacker,
            row: RecapRow {
                attacker,
                attack: 0,
                entries: Vec::new(),
                total: 0,
            },
            entries: Vec::new(),
        }
    }

    fn add(&mut self, blow: &LedgerBlow) {
        self.row.total = self.row.total.saturating_add(blow.amount);
        let Some(source) = blow
            .inflictor
            .filter(|source| matches!(source, Inflictor::Ability(_) | Inflictor::Item(_)))
        else {
            self.row.attack = self.row.attack.saturating_add(blow.amount);
            return;
        };
        match self.entries.iter_mut().find(|entry| entry.source == source) {
            Some(entry) => entry.damage = entry.damage.saturating_add(blow.amount),
            None => self.entries.push(RecapEntry {
                source,
                damage: blow.amount,
            }),
        }
    }

    fn finish(mut self) -> RecapRow {
        // A stable sort again: entries of equal damage keep the order of their first blow.
        self.entries.sort_by_key(|entry| Reverse(entry.damage));
        self.entries.truncate(MAX_RECAP_ENTRIES);
        self.row.entries = self.entries;
        self.row
    }
}

impl World {
    /// Notes the blows felt by a seat's hero for its kill cam.
    pub(crate) fn note_recap_blows(&mut self, felt: &[Landed]) {
        for blow in felt {
            if blow.amount <= 0 {
                continue;
            }
            let Some(index) = self.seats.iter().position(|s| s.unit == Some(blow.target)) else {
                continue;
            };
            let Some(attacker) = blow.source.and_then(|source| self.recap_attacker(source)) else {
                continue;
            };
            let ledger_blow = LedgerBlow {
                tick: self.tick,
                attacker,
                inflictor: blow.inflictor,
                kind: blow.kind,
                amount: blow.amount,
            };
            self.seats[index].recap_ledger.record(ledger_blow);
        }
    }

    /// The kill cam of the fall of seat `index`'s hero at this tick, killed by `killer` (the hero
    /// itself when nothing struck the last blow, as Dota's panel names it).
    pub(crate) fn death_recap(&self, index: usize, killer: Option<Entity>) -> Option<DeathRecap> {
        let hero = self.seats[index].unit?;
        let killer = self.recap_killer(killer.unwrap_or(hero))?;
        Some(self.seats[index].recap_ledger.recap(self.tick, killer))
    }

    fn recap_killer(&self, unit: Entity) -> Option<RecapKiller> {
        Some(RecapKiller {
            attacker: self.recap_attacker(unit)?,
            player: self.owner.get(unit).copied(),
            level: self.level.get(unit).map_or(0, |level| level.0),
        })
    }

    /// The row a unit's blows go to, if it is a unit at all.
    fn recap_attacker(&self, unit: Entity) -> Option<RecapAttacker> {
        let kind = *self.kind.get(unit)?;
        if kind == UnitKind::Hero {
            return self.hero.get(unit).copied().map(RecapAttacker::Hero);
        }
        Some(RecapAttacker::Unit {
            kind: self.project_unit_kind(unit, kind),
            neutral: self.neutral.get(unit).map(|neutral| neutral.id()),
            tier: self.creep_tier_shown(unit),
        })
    }
}
