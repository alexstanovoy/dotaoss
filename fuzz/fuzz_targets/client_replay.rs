//! A replay file played into a watching session: framing, records and every
//! message the session folds in, batch after batch. No file panics the player.
//! An input with an even first byte follows this build's header, so the
//! fuzzer spends itself on the records (the header's own refusals are a short
//! table of unit tests); one whose first byte leaves 1 after division by three follows the magic
//! of a Zstandard stream, so it is the packed file the player unpacks; one that leaves 2 follows
//! a whole stream of the header, so the fuzzer spends itself on what may come after a stream (the
//! trailer walk and its bounds).
#![no_main]

use dotaoss_client::{Seat, SessionOptions};
use dotaoss_proto::{ReplayHeader, ReplayRecord, encode_frame_to_vec};
use dotaoss_replay::reader::{ReplayPlayer, ZSTD_MAGIC};
use libfuzzer_sys::fuzz_target;

/// Batches played: enough to drain an input of the fuzzer's size.
const BATCHES: usize = 256;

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
    let mut player = ReplayPlayer::from_reader(std::io::Cursor::new(bytes));
    let mut seat = Seat::watching(SessionOptions::default());
    for batch in 0..BATCHES {
        let through = u32::try_from(batch)
            .unwrap_or(u32::MAX)
            .saturating_mul(16);
        for message in player.read_messages_through(through) {
            if seat.ingest(message, &mut ()).is_err() {
                return;
            }
        }
        if player.finished() || player.error().is_some() {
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
