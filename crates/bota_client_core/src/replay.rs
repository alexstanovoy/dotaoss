//! Client transport traits for a replay's stream of playback messages.

use std::io;
use std::time::Duration;

use bota_proto::{ClientMsg, ReplayCamera, ServerMsg, SlotId};

use crate::{MatchSource, Playback, ReplayPlayer, SourceStatus};

impl MatchSource for ReplayPlayer {
    fn poll(&mut self, elapsed: Duration, out: &mut Vec<ServerMsg>) {
        out.extend(self.poll_elapsed(elapsed));
    }

    fn send(&mut self, _: &ClientMsg) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a replay is read-only",
        ))
    }

    fn status(&self) -> SourceStatus {
        SourceStatus::Replay(self.status())
    }

    fn playback(&mut self) -> Option<&mut dyn Playback> {
        Some(self)
    }

    fn replay_camera(&self, slot: SlotId) -> Option<ReplayCamera> {
        self.camera(slot)
    }
}

impl Playback for ReplayPlayer {
    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    fn advance_ticks(&mut self, ticks: u32) {
        self.advance_ticks(f64::from(ticks));
    }
}

#[cfg(test)]
mod tests;
