//! Message sources for front ends that drive their own match loop.

use std::io;
use std::task::Waker;
use std::time::Duration;

use bota_proto::{ClientMsg, ReplayCamera, ServerMsg, SlotId};

#[cfg(feature = "replay")]
use crate::{ReplayPlayer, ReplayStatus};

pub use bota_wire::{LinkEnd, LiveLink};

/// The seconds of play ([`bota_proto::MAX_SKIPPED_TICKS`] ticks) after which the game server lets go of a
/// client that reads nothing: how long a window can be in the background with the match kept.
pub const BACKGROUND_LIMIT_SECS: u32 =
    bota_proto::MAX_SKIPPED_TICKS as u32 / bota_core::rules::TICKS_PER_SECOND;

/// Where messages come from: a live link or a file.
pub enum Source {
    Live(Box<dyn LiveLink>),
    #[cfg(feature = "replay")]
    Replay(Box<ReplayPlayer>),
}

impl Source {
    /// Set the notification target for a live source. Replay advancement uses the caller's clock.
    pub fn set_waker(&mut self, waker: Waker) {
        match self {
            Self::Live(link) => link.set_waker(waker),
            #[cfg(feature = "replay")]
            Self::Replay(_) => {}
        }
    }

    /// Whether a live link is being made again after it broke.
    pub fn is_redialing(&self) -> bool {
        matches!(self, Source::Live(net) if net.is_redialing())
    }

    /// Whether a live link has ended for good.
    pub fn is_closed(&self) -> bool {
        matches!(self, Source::Live(net) if net.is_closed())
    }

    /// The smoothed round trip of a live link, as the socket timed it.
    pub fn ping(&self) -> Option<Duration> {
        match self {
            Source::Live(link) => link.ping(),
            #[cfg(feature = "replay")]
            Source::Replay(_) => None,
        }
    }

    /// Orders sent that the server has not yet said it received.
    pub fn pending_orders(&self) -> usize {
        match self {
            Source::Live(link) => link.pending_orders(),
            #[cfg(feature = "replay")]
            Source::Replay(_) => 0,
        }
    }

    /// The smoothed time from an order sent to its receipt, as the socket timed it.
    pub fn order_latency(&self) -> Option<Duration> {
        match self {
            Source::Live(link) => link.order_latency(),
            #[cfg(feature = "replay")]
            Source::Replay(_) => None,
        }
    }
}

/// A nonblocking source of match messages. The caller supplies elapsed time for playback.
pub trait MatchSource {
    /// Appends the messages due on this poll, in stream order.
    fn poll(&mut self, elapsed: Duration, out: &mut Vec<ServerMsg>);

    /// Sends a message upstream. Read-only sources return `Unsupported`.
    fn send(&mut self, msg: &ClientMsg) -> io::Result<()>;

    fn status(&self) -> SourceStatus;

    /// Playback controls, when this source reads a recording.
    fn playback(&mut self) -> Option<&mut dyn Playback> {
        None
    }

    /// The recording's due camera for this seat, if it carries one.
    fn replay_camera(&self, _slot: SlotId) -> Option<ReplayCamera> {
        None
    }
}

/// Connection or playback state as of the last poll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceStatus {
    Connecting,
    Live,
    Reconnecting,
    Ended(Option<LinkEnd>),
    #[cfg(feature = "replay")]
    Replay(ReplayStatus),
}

/// Clock controls for forward replay playback.
pub trait Playback {
    fn set_paused(&mut self, paused: bool);

    /// Queues a forward step on the recorded clock. The next poll releases the due messages.
    fn advance_ticks(&mut self, ticks: u32);
}

impl MatchSource for dyn LiveLink + '_ {
    fn poll(&mut self, _: Duration, out: &mut Vec<ServerMsg>) {
        out.extend(LiveLink::poll(self));
    }

    fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
        LiveLink::send(self, msg)
    }

    fn status(&self) -> SourceStatus {
        if self.is_closed() {
            SourceStatus::Ended(self.ending())
        } else if self.is_redialing() {
            SourceStatus::Reconnecting
        } else if self.is_connecting() {
            SourceStatus::Connecting
        } else {
            SourceStatus::Live
        }
    }
}

impl MatchSource for Source {
    fn poll(&mut self, elapsed: Duration, out: &mut Vec<ServerMsg>) {
        match self {
            Self::Live(link) => MatchSource::poll(link.as_mut(), elapsed, out),
            #[cfg(feature = "replay")]
            Self::Replay(player) => MatchSource::poll(player.as_mut(), elapsed, out),
        }
    }

    fn send(&mut self, msg: &ClientMsg) -> io::Result<()> {
        match self {
            Self::Live(link) => LiveLink::send(link.as_mut(), msg),
            #[cfg(feature = "replay")]
            Self::Replay(player) => MatchSource::send(player.as_mut(), msg),
        }
    }

    fn status(&self) -> SourceStatus {
        match self {
            Self::Live(link) => link.status(),
            #[cfg(feature = "replay")]
            Self::Replay(player) => SourceStatus::Replay(player.status()),
        }
    }

    fn replay_camera(&self, slot: SlotId) -> Option<ReplayCamera> {
        match self {
            Self::Live(link) => link.replay_camera(slot),
            #[cfg(feature = "replay")]
            Self::Replay(player) => player.camera(slot),
        }
    }

    #[cfg(feature = "replay")]
    fn playback(&mut self) -> Option<&mut dyn Playback> {
        match self {
            Self::Live(_) => None,
            Self::Replay(player) => player.playback(),
        }
    }
}
