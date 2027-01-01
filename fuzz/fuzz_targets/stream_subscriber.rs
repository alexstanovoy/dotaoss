//! Any frames in any order to the subscriber of a delta stream, as a server that lies would send them: each a
//! little endian `u16` length and that many bytes, of which the first says how much time goes by before it. It
//! never shows an older tick than before, never asks twice within half a second, and always says something
//! within ten seconds.
#![no_main]

#[path = "../../crates/dotaoss_delta_stream/tests/stream/world.rs"]
mod world;

use std::time::Duration;

use dotaoss_delta_stream::{Action, ControlFrame, FrameLimits, StreamError, Subscriber};
use dotaoss_fuzz::frames;
use libfuzzer_sys::fuzz_target;
use world::{World, WorldCodec};

const LIMITS: FrameLimits = FrameLimits {
    max_snapshot_bytes: 32 * 1024,
    max_delta_bytes: 4 * 1024,
};
const RETRY: Duration = Duration::from_millis(500);

#[derive(Default)]
struct Seen {
    shown: u32,
    asked: Option<(Duration, ControlFrame)>,
    spoke: Duration,
}

impl Seen {
    fn take(&mut self, now: Duration, actions: &mut Vec<Action<World>>) {
        for action in actions.drain(..) {
            match action {
                Action::Show(shown) => {
                    assert!(shown.tick >= self.shown);
                    self.shown = shown.tick;
                }
                Action::Send(frame) => {
                    self.spoke = now;
                    if matches!(frame, ControlFrame::CatchUp { .. }) {
                        if let Some((asked, before)) = self.asked {
                            assert!(before != frame || now - asked >= RETRY);
                        }
                        self.asked = Some((now, frame));
                    }
                }
            }
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let mut subscriber = Subscriber::new(WorldCodec, 0, LIMITS);
    let (mut seen, mut actions) = (Seen::default(), Vec::new());
    let mut now = Duration::ZERO;
    for frame in frames(data) {
        let Some((wait, bytes)) = frame.split_first() else {
            continue;
        };
        now += Duration::from_millis(u64::from(*wait) * 10);
        let have = subscriber.have();
        let refused = subscriber.on_bytes(now, bytes, &mut actions);
        if refused.is_err_and(|error| error != StreamError::CodecsDiffer) {
            assert!(actions.is_empty(), "a refused frame does nothing");
            assert_eq!(subscriber.have(), have);
        }
        seen.take(now, &mut actions);
        // What is packed takes a few calls, each of which unpacks a part.
        for _ in 0..8 {
            match subscriber.poll(now, &mut actions) {
                Ok(true) => {}
                Ok(false) => {
                    seen.take(now, &mut actions);
                    assert!(now - seen.spoke < Duration::from_secs(10));
                    break;
                }
                Err(StreamError::CodecsDiffer) => return,
                Err(_) => break,
            }
        }
        seen.take(now, &mut actions);
    }
});
