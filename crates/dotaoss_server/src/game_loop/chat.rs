//! Chat in the lobby and the match: who hears a line, and when.
//!
//! A line is stamped with the tick its speaker was watching, and each hearer
//! hears it once its own feed has reached that tick: a late spectator hears
//! a seat's all-chat with the fight it is about, never before.

use std::time::{Duration, Instant};

use dotaoss_core::chat_text_fault;
use dotaoss_proto::{
    Audience, Body, Heard, Line, PlayerId, ReplayRecord, SayRefusal, ServerMsg, Speaker, Team,
};

use super::Server;
use crate::chat::{SeatRates, Talker};
use crate::game::{Handles, World};

/// When a connection hears a line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Hearing {
    Now,
    /// With the delayed feed's tick the line was said on.
    Late,
    Never,
}

impl Server {
    /// A line `id` said, with the match's world and names (none in the
    /// lobby): passed on to its audience, the speaker among it, or refused to
    /// the speaker alone. The text is never logged.
    pub(super) fn say(&mut self, id: PlayerId, line: Line, live: Option<(&World, &Handles)>) {
        if !self.greeted(id) {
            return;
        }
        let (line, recorded) = match self.admit_line(id, line, live) {
            Ok(lines) => lines,
            Err(reason) => {
                if let Some(conn) = self.conn(id) {
                    conn.send(&ServerMsg::SayRefused { reason });
                }
                return;
            }
        };
        let Some((from, late)) = self.speaker(id) else {
            return;
        };
        let tick = match late {
            true => self.delayed.as_ref().and_then(|feed| feed.shown()),
            false => live.map(|(world, _)| world.tick),
        };
        let heard = Heard {
            tick,
            from: from.clone(),
            line,
        };
        self.tell(&heard, late);
        self.keep_for_replay(Heard {
            tick,
            from,
            line: recorded,
        });
    }

    fn admit_line(
        &mut self,
        id: PlayerId,
        line: Line,
        live: Option<(&World, &Handles)>,
    ) -> Result<(Line, Line), SayRefusal> {
        let seat = self.roster.seat_of(id);
        let Body::Text(text) = &line.body else {
            let (Some(seat), Some((world, handles))) = (seat, live) else {
                return Err(SayRefusal::NotAllowed);
            };
            return self.rates.seats.tactical(
                self.opts.chat.seats,
                seat.slot,
                seat.team,
                world,
                handles,
                &line,
            );
        };
        let talker = self.talker(id);
        match (seat, live) {
            (Some(seat), Some((world, _))) => self.rates.seats.take_text(seat.slot, world.tick)?,
            _ => self.rates.take(id, talker, self.clock.live_now())?,
        }
        if !self.opts.chat.allows(talker, line.to) {
            return Err(SayRefusal::NotAllowed);
        }
        if chat_text_fault(text).is_some() {
            return Err(SayRefusal::Unfit);
        }
        Ok((line.clone(), line))
    }

    /// What kind of speaker a connection is.
    fn talker(&self, id: PlayerId) -> Talker {
        if self.roster.seat_of(id).is_some() {
            Talker::Seat
        } else if self.spectators.iter().any(|w| w.id == id) {
            Talker::Spectator
        } else {
            Talker::Mute
        }
    }

    /// Who a line of `id`'s is from, and whether `id` watches late.
    fn speaker(&self, id: PlayerId) -> Option<(Speaker, bool)> {
        if let Some(seat) = self.roster.seat_of(id) {
            return Some((Speaker::Seat(seat.slot), false));
        }
        let watcher = self.spectators.iter().find(|w| w.id == id)?;
        Some((
            Speaker::Spectator(watcher.name.clone()),
            watcher.watch.late(),
        ))
    }

    /// Sends a line to everyone who hears it now, and holds it back with the
    /// delayed feed's newest tick for the late spectators who hear it; with
    /// no tick held, they hear it now.
    fn tell(&mut self, heard: &Heard, speaker_late: bool) {
        let msg = ServerMsg::Heard(heard.clone());
        let mut held = false;
        for conn in &self.conns {
            match self.hearing(conn.id, heard, speaker_late) {
                Hearing::Now => conn.send_chat(&msg),
                Hearing::Late => held = true,
                Hearing::Never => {}
            }
        }
        let holds = held && self.delayed.as_mut().is_some_and(|feed| feed.hold(heard));
        if held && !holds {
            for watcher in self.spectators.iter().filter(|w| w.watch.late()) {
                if self.hearing(watcher.id, heard, speaker_late) == Hearing::Late
                    && let Some(conn) = self.conn(watcher.id)
                {
                    conn.send_chat(&msg);
                }
            }
        }
    }

    pub(super) fn hears_late(&self, id: PlayerId, heard: &Heard) -> bool {
        self.hearing(id, heard, false) == Hearing::Late
    }

    /// Whether and when connection `id` hears a line.
    fn hearing(&self, id: PlayerId, heard: &Heard, speaker_late: bool) -> Hearing {
        let to = heard.line.to;
        if let Some(seat) = self.roster.seat_of(id) {
            return match (&heard.from, to) {
                (Speaker::Seat(_), Audience::All) => Hearing::Now,
                (Speaker::Seat(from), Audience::Team) if self.team_of(*from) == Some(seat.team) => {
                    Hearing::Now
                }
                _ => Hearing::Never,
            };
        }
        let Some(watcher) = self.spectators.iter().find(|w| w.id == id) else {
            return Hearing::Never;
        };
        let watcher_team = watcher.watch.eyes().and_then(|eyes| self.team_of(eyes));
        let from_team = match &heard.from {
            Speaker::Seat(from) => self.team_of(*from),
            Speaker::Spectator(_) => None,
        };
        watcher_hearing(
            watcher.watch.locked(),
            watcher.watch.late(),
            watcher_team,
            heard,
            from_team,
            speaker_late,
        )
    }

    fn team_of(&self, slot: dotaoss_proto::SlotId) -> Option<Team> {
        let seat = self.roster.seats.get(usize::from(slot.0))?;
        Some(seat.team)
    }

    /// Keeps a seat's line for the replay: every all-chat line, and the team
    /// lines unless the server was told to leave them out. Spectators' lines
    /// are not the match's.
    fn keep_for_replay(&mut self, heard: Heard) {
        if should_keep_for_replay(self.opts.chat.replay_team, &heard) {
            self.heard.push(heard);
        }
    }

    /// Writes the lines kept since the last call into the replay, in the
    /// order they were taken in.
    pub(super) fn record_heard(&mut self, replay: &mut crate::replay::ReplayWriter) {
        for heard in self.heard.drain(..) {
            replay.record(&ReplayRecord::Heard(heard));
        }
    }

    /// Compresses what is sent to `id` from now on, once it said hello.
    pub(super) fn compress(&self, id: PlayerId) {
        if self.greeted(id)
            && let Some(conn) = self.conn(id)
        {
            conn.compress();
        }
    }
}

fn watcher_hearing(
    locked: bool,
    late: bool,
    watcher_team: Option<Team>,
    heard: &Heard,
    from_team: Option<Team>,
    speaker_late: bool,
) -> Hearing {
    let in_step = match late && !speaker_late {
        true => Hearing::Late,
        false => Hearing::Now,
    };
    match (&heard.from, heard.line.to) {
        (Speaker::Seat(_), Audience::All) | (Speaker::Spectator(_), Audience::Spectators) => {
            in_step
        }
        (Speaker::Seat(_), Audience::Team)
            if locked && from_team.is_some() && watcher_team == from_team =>
        {
            in_step
        }
        _ => Hearing::Never,
    }
}

fn should_keep_for_replay(replay_team: bool, heard: &Heard) -> bool {
    match (&heard.from, heard.line.to) {
        (Speaker::Seat(_), Audience::All) => true,
        (Speaker::Seat(_), Audience::Team) => replay_team,
        _ => false,
    }
}

/// Lines one connection may say in a burst.
const LINE_BURST: u32 = 5;
/// Once its burst is spent, a connection may say one line this often.
const LINE_SPACING: Duration = Duration::from_secs(1);
/// Spectator lines the whole match may carry in a burst: however many
/// spectators come, they cannot drown each other out faster than this.
const SPECTATOR_BURST: u32 = 10;
/// Once that burst is spent, one spectator line this often.
const SPECTATOR_SPACING: Duration = Duration::from_millis(500);

/// A burst of lines, then one line every `spacing`. Kept as the time every
/// line taken so far is paid for, as the connection allowance is.
#[derive(Clone, Copy, Debug)]
struct LineRate {
    spacing: Duration,
    burst: Duration,
    paid_until: Instant,
}

impl LineRate {
    pub fn new(burst: u32, spacing: Duration, now: Instant) -> LineRate {
        LineRate {
            spacing,
            burst: spacing.saturating_mul(burst.saturating_sub(1)),
            paid_until: now,
        }
    }

    /// Takes one line, or says when one would be taken.
    pub fn take(&mut self, now: Instant) -> Result<(), SayRefusal> {
        let paid = self.paid_until.max(now);
        if paid > now + self.burst {
            let wait = paid - (now + self.burst);
            let retry_in_ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX).max(1);
            return Err(SayRefusal::TooFast { retry_in_ms });
        }
        self.paid_until = paid + self.spacing;
        Ok(())
    }
}

/// Match seat budgets and the separate budgets for lobby and spectator text.
pub(super) struct Rates {
    seats: SeatRates,
    each: Vec<(PlayerId, LineRate)>,
    spectators: LineRate,
}

impl Rates {
    pub(super) fn new(now: Instant) -> Rates {
        Rates {
            seats: SeatRates::default(),
            each: Vec::new(),
            spectators: LineRate::new(SPECTATOR_BURST, SPECTATOR_SPACING, now),
        }
    }

    /// Takes one line of `id`'s, and of the spectators' when it is one.
    pub fn take(&mut self, id: PlayerId, talker: Talker, now: Instant) -> Result<(), SayRefusal> {
        let at = match self.each.iter().position(|(owner, _)| *owner == id) {
            Some(at) => at,
            None => {
                self.each
                    .push((id, LineRate::new(LINE_BURST, LINE_SPACING, now)));
                self.each.len() - 1
            }
        };
        let mut own = self.each[at].1;
        own.take(now)?;
        if talker == Talker::Spectator {
            self.spectators.take(now)?;
        }
        self.each[at].1 = own;
        Ok(())
    }

    /// Lets go of a connection that ended.
    pub(super) fn forget(&mut self, id: PlayerId) {
        self.each.retain(|(owner, _)| *owner != id);
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{SayRefusal, SlotId};

    use crate::chat::{PING_BURST, SeatRates};

    #[test]
    fn each_slot_keeps_its_own_ping_budget_and_match_cap() {
        let mut rates = SeatRates::default();
        let slot = SlotId(0);
        for slot in (0..5).map(SlotId) {
            for _ in 0..PING_BURST {
                assert_eq!(rates.take_tactical(slot, 1), Ok(()));
            }
            assert_eq!(
                rates.take_tactical(slot, 1),
                Err(SayRefusal::TooFast { retry_in_ms: 2500 })
            );
        }
        for sent in PING_BURST..200 {
            let tick = 1 + (u32::from(sent - PING_BURST) + 1) * 75;
            assert_eq!(rates.take_tactical(slot, tick), Ok(()));
        }
        assert_eq!(
            rates.take_tactical(slot, u32::MAX),
            Err(SayRefusal::NotAllowed)
        );
        assert_eq!(rates.take_tactical(SlotId(1), u32::MAX), Ok(()));
    }

    #[test]
    fn pinging_unseen_unit_charges_tactical_budget_before_visibility_check() {
        use crate::chat::SeatChat;
        use crate::game::{Handles, MatchConfig, World};
        use dotaoss_proto::{Audience, Body, EntityId, Line, Ping, PingAt, PingKind, Team};

        let cfg = MatchConfig {
            starting_gold_lost: Vec::new(),
            economy_events: Vec::new(),
            match_id: 7,
            stream: 7,
            master_key: [3; 32],
            picks: vec![
                dotaoss_proto::Pick {
                    slot: SlotId(0),
                    team: Team::Radiant,
                    hero: dotaoss_proto::HeroId::SHADOW_FIEND,
                },
                dotaoss_proto::Pick {
                    slot: SlotId(1),
                    team: Team::Dire,
                    hero: dotaoss_proto::HeroId::SHADOW_FIEND,
                },
            ],
            map: dotaoss_core::DOTA_ID,
            rules: dotaoss_core::rules_for(
                dotaoss_core::DOTA_ID,
                dotaoss_proto::RulePreset::Default,
            ),
            mode: dotaoss_proto::TickMode::Lockstep,
            ack_timeout_ticks: 30,
            cheats: false,
            spawn_modifiers: Vec::new(),
            immortal_structures: false,
            immortal_heroes: false,
            neutral_items: false,
            death_limit_override: None,
            fixed_respawn_override: None,
            skip_fountain_linger: false,
            catalogue: dotaoss_core::Catalogue::FULL,
        };
        let mut world = World::for_match(&cfg, cfg.rng());
        world.tick = 10;
        world.settle();
        let handles = Handles::new(&cfg, &world);
        let mut rates = SeatRates::default();

        let unseen_ping = Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Danger,
                at: PingAt::Unit(EntityId {
                    idx: 999,
                    generation: 1,
                }),
            }),
        };
        for _ in 0..PING_BURST {
            assert_eq!(
                rates.tactical(
                    SeatChat::Pings,
                    SlotId(0),
                    Team::Radiant,
                    &world,
                    &handles,
                    &unseen_ping,
                ),
                Err(SayRefusal::NotAllowed)
            );
        }
        let valid_spot = Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Regular,
                at: PingAt::Spot(dotaoss_proto::Vec2::from_ints(1000, 1000)),
            }),
        };
        assert!(
            matches!(
                rates.tactical(
                    SeatChat::Pings,
                    SlotId(0),
                    Team::Radiant,
                    &world,
                    &handles,
                    &valid_spot,
                ),
                Err(SayRefusal::TooFast { .. })
            ),
            "probing unseen entity ids must spend tactical ping budget before visibility check"
        );
    }

    /// Defense in depth for a future admission path that combines delay and a seat key.
    #[test]
    fn defensive_delayed_hearing_respects_team_lock() {
        use super::{Hearing, watcher_hearing};
        use dotaoss_proto::{
            Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker, Team, Vec2,
        };

        let team_ping = Heard {
            tick: Some(5),
            from: Speaker::Seat(SlotId(0)),
            line: Line {
                to: Audience::Team,
                body: Body::Ping(Ping {
                    kind: PingKind::Danger,
                    at: PingAt::Spot(Vec2::from_ints(1280, 1280)),
                }),
            },
        };
        assert!(
            watcher_hearing(
                true,
                true,
                Some(Team::Radiant),
                &team_ping,
                Some(Team::Radiant),
                false
            ) == Hearing::Late,
            "delayed locked spectator must hear team pings Late, never Now"
        );
        assert!(
            watcher_hearing(
                false,
                true,
                Some(Team::Radiant),
                &team_ping,
                Some(Team::Radiant),
                false
            ) == Hearing::Never,
            "open delayed spectator must never hear team pings"
        );
    }

    #[test]
    fn replay_team_false_omits_team_pings_from_replay_records() {
        use super::should_keep_for_replay;
        use dotaoss_proto::{Audience, Body, Heard, Line, Ping, PingAt, PingKind, Speaker, Vec2};

        let team_ping = Heard {
            tick: Some(5),
            from: Speaker::Seat(SlotId(0)),
            line: Line {
                to: Audience::Team,
                body: Body::Ping(Ping {
                    kind: PingKind::Danger,
                    at: PingAt::Spot(Vec2::from_ints(1280, 1280)),
                }),
            },
        };
        assert!(
            !should_keep_for_replay(false, &team_ping),
            "replay_team == false must omit team pings even under SeatChat::Pings"
        );
        assert!(should_keep_for_replay(true, &team_ping));
    }
}
