//! A replay file played into a watching session: raw 40-byte build preamble,
//! framing, records and every message the session folds in, batch after batch.
//! No file panics the player.
#![no_main]

use dotaoss_client::{Seat, SessionOptions};
use dotaoss_proto::{
    REPLAY_PREAMBLE_MAGIC, ReplayRecord, ServerMsg, encode_frame_to_vec, encode_preamble,
};
use dotaoss_replay::reader::{ReplayPlayer, ZSTD_MAGIC};
use libfuzzer_sys::fuzz_target;

/// Batches played: enough to drain an input of the fuzzer's size.
const BATCHES: usize = 256;

fuzz_target!(|data: &[u8]| {
    let Some((&mode, data)) = data.split_first() else {
        return;
    };
    let mut bytes = encode_preamble(REPLAY_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).to_vec();
    match mode % 3 {
        0 => {}
        1 => bytes.extend_from_slice(&ZSTD_MAGIC),
        _ => bytes.extend_from_slice(&stream_of_a_ping()),
    }
    bytes.extend_from_slice(data);
    let mut player = ReplayPlayer::from_reader(std::io::Cursor::new(bytes));
    let mut seat = Seat::watching(SessionOptions::default());
    for _ in 0..BATCHES {
        for message in player.read_messages_through(u32::MAX) {
            if seat.ingest(message, &mut ()).is_err() {
                return;
            }
        }
        if player.finished() || player.error().is_some() {
            break;
        }
    }
});

/// A whole Zstandard stream of one stored block holding one Ping record.
fn stream_of_a_ping() -> Vec<u8> {
    let record = encode_frame_to_vec(&ReplayRecord::Msg(ServerMsg::Ping)).expect("a ping encodes");
    let mut bytes = ZSTD_MAGIC.to_vec();
    // No single segment, no checksum, a window of 2^17 bytes.
    bytes.extend([0x00, 7 << 3]);
    // The last block, stored.
    let block = 1 | (record.len() as u32) << 3;
    bytes.extend(&block.to_le_bytes()[..3]);
    bytes.extend(record);
    bytes
}
