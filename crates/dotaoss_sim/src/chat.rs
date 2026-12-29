//! What the server lets be said, and how fast. Chat is beside the match: it
//! shares admission between the live server and local matches.

use std::fmt;
use std::str::FromStr;

use dotaoss_core::projection::Side;
use dotaoss_core::{ping_fault, rules::TICKS_PER_SECOND};
use dotaoss_proto::{Audience, Body, Line, PingAt, SayRefusal, SlotId, Team, TeamCall, Vec2};

use crate::game::{Handles, World};

/// What the seats may say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeatChat {
    /// Seat chat is closed.
    Off,
    /// To their own side only.
    Team,
    /// To their side and to everyone.
    All,
    /// Team pings and structured calls.
    Pings,
}

/// Who may talk, and whether the replay keeps the sides' team lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChatOpts {
    pub seats: SeatChat,
    /// Whether spectators may talk among themselves.
    pub spectators: bool,
    /// Whether the replay records team lines. Whoever holds the replay of
    /// the whole map reads them then, as it sees everything else.
    pub replay_team: bool,
}

impl ChatOpts {
    /// Everyone talks, and the replay keeps every line a seat said.
    pub const DEFAULT: ChatOpts = ChatOpts {
        seats: SeatChat::All,
        spectators: true,
        replay_team: true,
    };
}

impl FromStr for SeatChat {
    type Err = String;

    fn from_str(value: &str) -> Result<SeatChat, String> {
        match value {
            "off" => Ok(SeatChat::Off),
            "team" => Ok(SeatChat::Team),
            "all" => Ok(SeatChat::All),
            "pings" => Ok(SeatChat::Pings),
            _ => Err(format!("'{value}' is none of off, team, all, pings")),
        }
    }
}

impl fmt::Display for SeatChat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SeatChat::Off => "off",
            SeatChat::Team => "team",
            SeatChat::All => "all",
            SeatChat::Pings => "pings",
        })
    }
}

/// Who is speaking, as far as the rules of chat care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Talker {
    Seat,
    Spectator,
    /// A referee, or a connection that has not said hello.
    Mute,
}

impl ChatOpts {
    /// Whether `talker` may send a text line to `to`.
    pub fn allows(self, talker: Talker, to: Audience) -> bool {
        match (talker, to) {
            (Talker::Seat, Audience::All) => self.seats == SeatChat::All,
            (Talker::Seat, Audience::Team) => matches!(self.seats, SeatChat::Team | SeatChat::All),
            (Talker::Spectator, Audience::Spectators) => self.spectators,
            _ => false,
        }
    }
}

pub const PING_BURST: u16 = 3;
const PING_REFILL_TICKS: u32 = 75;
const PING_MATCH_LIMIT: u16 = 200;
const PING_GRID: i32 = 128;

fn snap_ping_axis(axis: dotaoss_proto::Fixed) -> i32 {
    axis.to_int().div_euclid(PING_GRID) * PING_GRID
}

#[test]
fn spot_ping_grid_keeps_negative_and_nonnegative_cells_distinct() {
    for axis in -127..=127 {
        let cell = if axis < 0 { -128 } else { 0 };
        assert_eq!(snap_ping_axis(dotaoss_proto::Fixed::from_int(axis)), cell);
    }
}

#[derive(Clone, Copy, Default)]
struct TickRate {
    paid_until: u64,
}

impl TickRate {
    fn take(&mut self, tick: u32, burst: u16, spacing: u32) -> Result<(), SayRefusal> {
        let tick = u64::from(tick);
        let spacing = u64::from(spacing);
        let paid = self.paid_until.max(tick);
        let allowed = tick + spacing * u64::from(burst - 1);
        if paid > allowed {
            let wait = (paid - allowed) * 1000;
            return Err(SayRefusal::TooFast {
                retry_in: dotaoss_proto::GameSpan::from_millis(
                    wait.div_ceil(u64::from(TICKS_PER_SECOND)) as u32,
                ),
            });
        }
        self.paid_until = paid + spacing;
        Ok(())
    }
}

#[derive(Clone, Copy, Default)]
struct SeatRate {
    text: TickRate,
    tactical: TickRate,
    emitted: u16,
}

/// Admission state belongs to the match and survives socket replacement.
#[derive(Clone, Default)]
pub struct SeatRates([SeatRate; dotaoss_proto::limits::MAX_SEATS]);

impl SeatRates {
    pub fn take_text(&mut self, slot: SlotId, tick: u32) -> Result<(), SayRefusal> {
        self.0
            .get_mut(usize::from(slot.index()))
            .ok_or(SayRefusal::NotAllowed)?
            .text
            .take(tick, 5, TICKS_PER_SECOND)
    }

    /// Returns the canonical line for the team and the translated line for replay.
    pub fn tactical(
        &mut self,
        mode: SeatChat,
        slot: SlotId,
        team: Team,
        world: &World,
        handles: &Handles,
        given: &Line,
    ) -> Result<(Line, Line), SayRefusal> {
        if mode == SeatChat::Off || given.to != Audience::Team {
            return Err(SayRefusal::NotAllowed);
        }
        let body = match given.body {
            Body::Text(_) => return Err(SayRefusal::NotAllowed),
            Body::Ping(mut ping) => {
                if ping_fault(ping) {
                    return Err(SayRefusal::Unfit);
                }
                if let PingAt::Spot(spot) = &mut ping.at {
                    *spot = Vec2::from_ints(snap_ping_axis(spot.x), snap_ping_axis(spot.y));
                }
                Body::Ping(ping)
            }
            Body::Call(call) => {
                check_call(call, slot, team, world)?;
                Body::Call(call)
            }
        };
        let line = Line {
            to: Audience::Team,
            body,
        };
        let side = Side::from_team(team).ok_or(SayRefusal::NotAllowed)?;
        self.take_tactical(slot, world.tick)?;
        let mut recorded = line.clone();
        handles.heard_line(side, &mut recorded);
        let mut visible = true;
        recorded.visit_ids(&mut |unit| {
            visible &= world.of_wire(*unit).is_some_and(|entity| {
                world.shows_unit(team, entity) || world.team.get(entity) == Some(&team)
            });
        });
        if !visible {
            return Err(SayRefusal::NotAllowed);
        }
        Ok((line, recorded))
    }

    pub fn take_tactical(&mut self, slot: SlotId, tick: u32) -> Result<(), SayRefusal> {
        let rate = self
            .0
            .get_mut(usize::from(slot.index()))
            .ok_or(SayRefusal::NotAllowed)?;
        if rate.emitted == PING_MATCH_LIMIT {
            return Err(SayRefusal::NotAllowed);
        }
        rate.tactical.take(tick, PING_BURST, PING_REFILL_TICKS)?;
        rate.emitted += 1;
        Ok(())
    }
}

fn check_call(call: TeamCall, slot: SlotId, team: Team, world: &World) -> Result<(), SayRefusal> {
    let allowed = call.fits()
        && match call {
            TeamCall::WantPurchase { item } => world.catalogue.item(item).is_some(),
            TeamCall::Missing {
                hero: Some(hero), ..
            } => world
                .seats
                .iter()
                .any(|seat| !seat.created && seat.team != team && seat.hero == hero),
            TeamCall::Reply { to_seat, .. } => {
                let to_seat = to_seat.slot();
                to_seat != slot
                    && world
                        .seats
                        .iter()
                        .any(|seat| !seat.created && seat.slot == to_seat && seat.team == team)
            }
            _ => true,
        };
    allowed.then_some(()).ok_or(SayRefusal::NotAllowed)
}
