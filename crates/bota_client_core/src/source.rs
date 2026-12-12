//! Message sources for front ends that drive their own match loop.

use std::task::Waker;
use std::time::Duration;

#[cfg(feature = "replay")]
use crate::ReplayPlayer;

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
