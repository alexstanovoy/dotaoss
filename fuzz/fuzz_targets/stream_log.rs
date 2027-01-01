//! Arbitrary bytes as a log of a delta stream: whole, cut short or made up. It is read in bounded steps to its
//! end, past every damaged chunk, and a tick that is sought is the one that is found.
#![no_main]

#[path = "../../crates/dotaoss_delta_stream/tests/stream/world.rs"]
mod world;

use std::io::Cursor;

use dotaoss_delta_stream::{FrameLimits, LogEvent, LogReader, Progress};
use libfuzzer_sys::fuzz_target;
use world::{World, WorldCodec};

const LIMITS: FrameLimits = FrameLimits {
    max_snapshot_bytes: 32 * 1024,
    max_delta_bytes: 4 * 1024,
};
/// More than one input needs. A chunk may unpack to 16 MiB, which would take the fuzzer's time and find nothing more.
const MAX_POLLS: usize = 64;

/// The tick of the first state that comes, and of the last.
fn play(reader: &mut LogReader<WorldCodec, Cursor<&[u8]>>) -> Option<(u32, u32)> {
    let mut ticks: Option<(u32, u32)> = None;
    let mut events: Vec<LogEvent<World>> = Vec::new();
    for _ in 0..MAX_POLLS {
        let progress = reader.poll(&mut events);
        assert!(events.len() <= 64 + 2, "a call has its bounds");
        for event in events.drain(..) {
            if let LogEvent::State(shown) = event {
                let (first, last) = ticks.unwrap_or((shown.tick, shown.tick));
                assert!(shown.tick >= last);
                ticks = Some((first, shown.tick));
            }
        }
        match progress {
            Ok(Progress::More) => {}
            Ok(Progress::End) => break,
            Err(error) => {
                assert_eq!(reader.poll(&mut events), Err(error), "it stays");
                reader.skip_chunk();
            }
        }
    }
    ticks
}

fuzz_target!(|data: &[u8]| {
    let Some((seek, log)) = data.split_first_chunk::<2>() else {
        return;
    };
    let Ok(mut reader) = LogReader::open(WorldCodec, Cursor::new(log), LIMITS) else {
        return;
    };
    let Some(first) = reader.first_tick() else {
        assert_eq!(play(&mut reader), None);
        return;
    };
    assert!(Some(first) <= reader.last_tick());
    let played = play(&mut reader);
    let target = first.saturating_add(u32::from(u16::from_le_bytes(*seek)));
    reader.seek(target);
    let mut events = Vec::new();
    if reader.poll(&mut events).is_ok()
        && let Some(LogEvent::State(shown)) = events
            .iter()
            .find(|event| matches!(event, LogEvent::State(_)))
    {
        // What is told before the first state of a log has a tick too, and that state is the one for it.
        assert!(shown.tick <= target || played.is_some_and(|(first, _)| shown.tick == first));
    }
});
