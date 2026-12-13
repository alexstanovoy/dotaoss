//! A replay file played by a front end's app: framing, records and every
//! message the app folds in, frame after frame. No file panics the player.
//! An input with an even first byte follows this build's header, so the
//! fuzzer spends itself on the records (the header's own refusals are a short
//! table of unit tests); one whose first byte leaves 1 after division by three follows the magic
//! of a Zstandard stream, so it is the packed file the player unpacks; one that leaves 2 follows
//! a whole stream of the header, so the fuzzer spends itself on what may come after a stream (the
//! trailer walk and its bounds).
#![no_main]

use dotaoss_client::{App, ReplayPlayer, Source};
use dotaoss_replay::reader::ZSTD_MAGIC;
use dotaoss_proto::{ReplayHeader, ReplayRecord, encode_frame_to_vec};
use libfuzzer_sys::fuzz_target;

/// Frames played: enough to drain an input of the fuzzer's size.
const FRAMES: usize = 256;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, data)) = data.split_first() else {
        return;
    };
    let mut bytes = match mode % 3 {
        0 => header_frame(),
        1 => ZSTD_MAGIC.to_vec(),
        _ => stream_of_the_header(),
    };
    bytes.extend_from_slice(data);
    let player = ReplayPlayer::from_reader(std::io::Cursor::new(bytes));
    let mut app = App::new(Source::Replay(Box::new(player)));
    for _ in 0..FRAMES {
        app.pump(0.25);
        app.cues.clear();
        if let Source::Replay(player) = &app.source
            && (player.finished() || player.error().is_some())
        {
            break;
        }
    }
});

fn header_frame() -> Vec<u8> {
    encode_frame_to_vec(&ReplayRecord::Header(ReplayHeader::new(
        dotaoss_core::WIRE_FINGERPRINT,
    )))
    .expect("a header encodes")
}

/// A whole Zstandard stream of one stored block holding the replay's header.
fn stream_of_the_header() -> Vec<u8> {
    let header = header_frame();
    let mut bytes = ZSTD_MAGIC.to_vec();
    // No single segment, no checksum, a window of 2^17 bytes.
    bytes.extend([0x00, 7 << 3]);
    // The last block, stored.
    let block = 1 | (header.len() as u32) << 3;
    bytes.extend(&block.to_le_bytes()[..3]);
    bytes.extend(header);
    bytes
}
