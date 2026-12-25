//! Scan: a side's shared charges, and the scans that look for enemy heroes.
//!
//! Dota's team ability. One ledger of charges serves a whole side. Using it sets a radar at the
//! point, which looks at once and then every second for eight seconds, and the side is told after
//! every look whether an enemy hero stood in the area, and nothing else.
//!
//! A radar is the side's own record, not an entity of the world: nothing meets it, and it takes
//! nothing from the sequences the world shares (handles, slots, draws), so that what the other
//! side is told is the same whether a scan happened or not.

use dotaoss_core::{ScanLedger, rules, side_index};
use dotaoss_proto::{RadarView, RejectReason, ScanView, SlotId, Team, Ticks, Vec2};

use crate::game::{Radar, ScanSide, World};

/// The leave a seat's side has to scan now: its ledger once a charge is spent on it, and the free place of the radar to
/// come. Only [`ScanPermit::of`] gives one.
#[must_use = "a permit changes nothing until it is used"]
#[derive(Debug)]
pub(crate) struct ScanPermit {
    index: usize,
    team: Team,
    spent: ScanLedger,
    place: usize,
}

impl ScanPermit {
    /// The leave of `team`, whose Scan is at `index`: `held` is what the match carries of it, if anything, and `ledger` is
    /// what it holds at `clock`.
    pub(crate) fn of(
        index: usize,
        team: Team,
        held: Option<&ScanSide>,
        ledger: ScanLedger,
        clock: u32,
    ) -> Result<Self, RejectReason> {
        let mut spent = ledger;
        if !spent.spend(clock) {
            return Err(RejectReason::NoScanCharge);
        }
        let place = held
            .map_or(Some(0), |held| held.radars.iter().position(Option::is_none))
            .ok_or(RejectReason::NoScanCharge)?;
        Ok(Self {
            index,
            team,
            spent,
            place,
        })
    }

    /// Spends the charge and sets `radar` up in its place, in the Scan of the side the permit is for.
    pub(crate) fn set_up(self, side: &mut Option<ScanSide>, radar: Radar) {
        let held = side.get_or_insert(ScanSide::new(self.spent));
        held.ledger = self.spent;
        // Always there: `of` found it free.
        if let Some(place) = held.radars.get_mut(self.place) {
            *place = Some(radar);
        }
    }
}

impl World {
    /// What a side's Scan holds now: its ledger as the clock leaves it, or what the clock alone
    /// says while nothing has touched it.
    pub fn scan_ledger(&self, index: usize) -> ScanLedger {
        let clock = self.clock();
        match self.scans.0[index] {
            Some(mut held) => {
                held.ledger.catch_up(clock);
                held.ledger
            }
            None => ScanLedger::untouched(self.schedule(), clock),
        }
    }

    /// A side's Scan, taken out of the clock's hands: from here on the match carries it.
    fn scan_side_mut(&mut self, index: usize) -> &mut ScanSide {
        let ledger = self.scan_ledger(index);
        let held = self.scans.0[index].get_or_insert(ScanSide::new(ledger));
        held.ledger = ledger;
        held
    }

    /// Whether a seat's side may use its Scan now: it holds a charge, and no more than
    /// [`MAX_SCAN_RADARS`](dotaoss_proto::MAX_SCAN_RADARS) of its scans are looking (a bound only a cheat's refresh can reach).
    /// Nothing else is asked, as in Dota: not the hero's life, not its mana, not where the point is.
    pub fn check_scan(&self, slot: SlotId) -> Result<(), RejectReason> {
        self.scan_permit(slot).map(drop)
    }

    pub(crate) fn scan_permit(&self, slot: SlotId) -> Result<ScanPermit, RejectReason> {
        let seat = self.seat(slot).ok_or(RejectReason::HeroDead)?;
        let index = side_index(seat.team).ok_or(RejectReason::NotYourUnit)?;
        ScanPermit::of(
            index,
            seat.team,
            self.scans.0[index].as_ref(),
            self.scan_ledger(index),
            self.clock(),
        )
    }

    /// Uses the Scan of the side it is permitted to at a point: spends the charge and sets a
    /// radar there that looks once at once.
    pub(crate) fn use_scan(&mut self, permit: ScanPermit, at: Vec2) {
        let radar = Radar {
            at,
            ticks_left: rules::SCAN_DURATION_TICKS,
            next_look: rules::SCAN_LOOK_TICKS,
            found: self.enemy_hero_within(permit.team, at, rules::units(rules::SCAN_RADIUS)),
        };
        let index = permit.index;
        permit.set_up(&mut self.scans.0[index], radar);
    }

    /// Lets the charges arrive that are due, lets every radar that has run out go, and has the
    /// rest look again when a look is due.
    pub(crate) fn tick_scans(&mut self) {
        let clock = self.clock();
        for held in self.scans.0.iter_mut().flatten() {
            held.ledger.catch_up(clock);
        }
        for (index, team) in [Team::Radiant, Team::Dire].into_iter().enumerate() {
            let Some(mut held) = self.scans.0[index] else {
                continue;
            };
            for place in &mut held.radars {
                let Some(radar) = place else {
                    continue;
                };
                if radar.ticks_left == 0 {
                    *place = None;
                    continue;
                }
                radar.ticks_left -= 1;
                radar.next_look = radar.next_look.saturating_sub(1);
                if radar.next_look == 0 {
                    radar.found =
                        self.enemy_hero_within(team, radar.at, rules::units(rules::SCAN_RADIUS));
                    radar.next_look = rules::SCAN_LOOK_TICKS;
                }
            }
            self.scans.0[index] = Some(held);
        }
    }

    /// Whether a hero of the side against `side` stands within `radius` of `at`, its origin
    /// counted and the bound radius of its hull added to the reach, as Dota's finder takes it.
    /// Dota's finder asks for heroes with no leave for fog, invisibility, spell immunity or
    /// illusion, and none for the dead, those waiting to rise or the invulnerable: what stands
    /// and can be hurt is a hero here. A hero laid down stands nowhere, but one felled earlier in
    /// the tick keeps its place until the tick buries its dead, so life is asked about too.
    /// Couriers, creeps, wards and buildings are not heroes.
    fn enemy_hero_within(&self, side: Team, at: Vec2, radius: dotaoss_proto::Fixed) -> bool {
        self.entities.iter().any(|entity| {
            (self.is_hero(entity) || self.is_spirit_bear(entity))
                && self
                    .team
                    .get(entity)
                    .is_some_and(|team| *team != side && *team != Team::Neutral)
                && !self
                    .stats
                    .get(entity)
                    .is_some_and(|stats| stats.invulnerable)
                && self.pos(entity).is_some_and(|pos| {
                    let bound = self
                        .hull
                        .get(entity)
                        .map_or(dotaoss_proto::Fixed::ZERO, |hull| hull.bound);
                    self.alive(entity) && pos.within(at, radius + bound)
                })
        })
    }

    /// Dota's `-refresh` for Scan: the wait of each side that holds less than the most runs out
    /// now, for both sides whoever gave the cheat, so one charge arrives on the next tick and a
    /// fresh wait starts from it, what had passed of the old one lost; a side holding every
    /// charge is as it was.
    pub(crate) fn refresh_scans(&mut self) {
        let clock = self.clock();
        for index in 0..2 {
            let ledger = &mut self.scan_side_mut(index).ledger;
            if ledger.charges < rules::SCAN_MAX_CHARGES {
                ledger.next_charge = Some(clock);
            }
        }
    }

    /// Projects authorized Scan state into `scans`, recycling entries and inner `radars` buffers
    /// for zero steady-state allocations.
    ///
    /// Team views (`Some(team)`) receive only `team`'s own Scan state; full omniscient views
    /// (`None`) receive `[Radiant, Dire]`.
    pub(crate) fn project_scans(&self, viewer: Option<Team>, scans: &mut Vec<ScanView>) {
        let teams: &[Team] = match viewer {
            None => &[Team::Radiant, Team::Dire],
            Some(team) if side_index(team).is_some() => {
                core::slice::from_ref(if team == Team::Radiant {
                    &Team::Radiant
                } else {
                    &Team::Dire
                })
            }
            Some(_) => &[],
        };
        let clock = self.clock();
        for (slot, &team) in teams.iter().enumerate() {
            let Some(index) = side_index(team) else {
                continue;
            };
            let held = self.scan_ledger(index);
            if slot == scans.len() {
                scans.push(ScanView {
                    team,
                    charges: held.charges,
                    next_charge_in: held.next_in(clock).map(Ticks::new),
                    radars: Vec::new(),
                });
            }
            let view = &mut scans[slot];
            view.team = team;
            view.charges = held.charges;
            view.next_charge_in = held.next_in(clock).map(Ticks::new);
            view.radars.clear();
            if let Some(side) = &self.scans.0[index] {
                view.radars
                    .extend(side.radars.iter().flatten().map(|radar| RadarView {
                        at: radar.at,
                        ticks_left: Ticks::new(radar.ticks_left),
                        found: radar.found,
                    }));
                view.radars.sort_by_key(|radar| radar.ticks_left);
            }
        }
        scans.truncate(teams.len());
    }
}
