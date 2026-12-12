//! Lobby scheduling over a caller's clock. Decisions and draft policy are
//! supplied by the consumer. Only the first stream advances the shared lobby.

use std::io;
use std::time::Duration;

use bota_core::rules;
use bota_proto::{ClientMsg, MatchInfo, Role, SeatKey, ServerMsg};
use bota_wire::{Seated, TimedTransport, Transport};

use crate::handshake::{Lobby, check_match};
use crate::{Ingested, Seat, SessionOptions};

/// Take a seat without choosing a hero or signalling readiness.
pub fn join_seat(
    link: &mut impl Transport,
    role: Role,
    name: &str,
    key: Option<SeatKey>,
) -> io::Result<Seated> {
    super::greet(link, role, name, key)?
        .seated()
        .ok_or_else(|| io::Error::other("server assigned no seat"))
}

/// All timeouts run from the start of the wait, including across welcomes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LobbyTiming {
    pub timeout: Duration,
    pub captains_timeout: Duration,
    pub frame: Duration,
}

impl Default for LobbyTiming {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(
                rules::PICK_SECS + rules::PICK_PENALTY_SECS + rules::TACTICAL_SECS + 15,
            ),
            captains_timeout: Duration::from_secs(1200),
            frame: Duration::from_millis(67),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyEvent {
    /// The authoritative roster or draft changed. Confirm pending choices.
    Updated,
    /// A decision is due. A delayed wake produces a single callback.
    Frame,
}

/// Wait on the first seat's connection and let the caller send decisions
/// on any controlled seat. Pass the result to [`crate::LobbyLink::resume`].
/// The clock and the timed receive must use the same monotonic timeline.
pub fn wait_for_start<T: TimedTransport>(
    links: &mut [(T, Seated)],
    timing: LobbyTiming,
    mut now: impl FnMut() -> Duration,
    mut decide: impl FnMut(LobbyEvent, &Lobby, &mut [(T, Seated)]) -> io::Result<()>,
) -> io::Result<MatchInfo> {
    if timing.frame.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "lobby frame must be positive",
        ));
    }
    check_seats(links)?;
    let mut lobby = Lobby::default();
    let start = now();
    let mut previous = start;
    let mut elapsed = || {
        let at = now();
        if at < previous {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "lobby clock regressed",
            ));
        }
        previous = at;
        Ok(at - start)
    };
    let mut next = Duration::ZERO;
    let mut stream = Seat::new(links[0].1, SessionOptions::default());
    loop {
        let deadline = if lobby.cm_state().is_some() {
            timing.captains_timeout
        } else {
            timing.timeout
        };
        let before = elapsed()?;
        check_deadline(before, deadline)?;
        let wait = next.min(deadline).saturating_sub(before);
        let message = links[0].0.recv_timeout(wait)?;
        let at = elapsed()?;
        check_deadline(at, deadline)?;
        if let Some(message) = message {
            match message {
                ServerMsg::MatchStart { info } => {
                    for (_, seat) in links.iter() {
                        check_match(seat, &info).map_err(io::Error::other)?;
                    }
                    return Ok(info);
                }
                ServerMsg::Refused { reason } => {
                    return Err(io::Error::other(format!("lobby refused seat: {reason:?}")));
                }
                ServerMsg::MatchAborted { reason, .. } => {
                    return Err(io::Error::other(format!("lobby ended: {reason:?}")));
                }
                ServerMsg::Ping => links[0].0.send(&ClientMsg::Pong)?,
                other => {
                    if let Ingested::Passed(message) =
                        stream.ingest(other, &mut ()).map_err(io::Error::other)?
                    {
                        lobby.observe(&message);
                        if matches!(*message, ServerMsg::LobbyState { .. }) {
                            decide(LobbyEvent::Updated, &lobby, links)?;
                            continue;
                        }
                    }
                }
            }
        } else if !wait.is_zero() && before == at {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "lobby timeout did not advance the clock",
            ));
        }
        if at >= next {
            next = at.saturating_add(timing.frame);
            if !lobby.slots.is_empty() {
                decide(LobbyEvent::Frame, &lobby, links)?;
            }
        }
    }
}

fn check_deadline(elapsed: Duration, deadline: Duration) -> io::Result<()> {
    if elapsed >= deadline {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "timed out waiting for match start",
        ));
    }
    Ok(())
}

fn check_seats<T>(links: &[(T, Seated)]) -> io::Result<()> {
    let max = bota_proto::limits::MAX_SEATS;
    if links.is_empty()
        || links.len() > max
        || links.iter().enumerate().any(|(i, (_, seat))| {
            usize::from(seat.slot.0) >= max
                || links[..i].iter().any(|(_, other)| other.slot == seat.slot)
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "lobby connections do not match controlled seats",
        ));
    }
    Ok(())
}
