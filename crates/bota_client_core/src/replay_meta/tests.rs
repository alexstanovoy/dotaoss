//! The metadata of a replay from a stranger: an unpacked file reads as a packed one does, and a
//! file whose stream breaks, or whose bytes pass a bound, is an error, not a shorter match.

use std::io::{Cursor, ErrorKind};

use bota_proto::{ReplayHeader, ReplayRecord, ServerMsg, encode_frame_to_vec};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use super::meta_of_replay;

fn header() -> Vec<u8> {
    encode_frame_to_vec(&ReplayRecord::Header(ReplayHeader::new(
        bota_core::WIRE_FINGERPRINT,
    )))
    .expect("a header encodes")
}

/// Header followed by enough empty event frames to exceed a minimal 1 KiB zstd window, so a
/// streaming decoder releases the header before reading the next block.
fn header_past_window() -> Vec<u8> {
    let mut frames = header();
    let event = encode_frame_to_vec(&ReplayRecord::Msg(ServerMsg::Events {
        tick: 0,
        events: Vec::new(),
    }))
    .expect("an empty event batch encodes");
    while frames.len() <= 2048 {
        frames.extend_from_slice(&event);
    }
    frames
}

fn packed(frames: &[u8]) -> Vec<u8> {
    compress_to_vec(frames, CompressionLevel::Fastest)
}

#[test]
fn an_unpacked_replay_gives_the_metadata_a_packed_one_does() {
    let frames = header();
    let from_packed = meta_of_replay(Cursor::new(packed(&frames))).expect("a packed replay");
    let from_plain = meta_of_replay(Cursor::new(frames)).expect("an unpacked replay");
    assert_eq!(from_plain, from_packed);
}

#[test]
fn a_replay_with_bytes_after_its_stream_is_an_error_not_a_shorter_match() {
    let mut file = packed(&header());
    file.push(0);
    let refused = meta_of_replay(Cursor::new(file)).expect_err("a stray byte after the stream");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert!(refused.to_string().contains("after the end"), "{refused}");
}

fn append_raw_blocks(file: &mut Vec<u8>, bytes: &[u8], max_block: usize) {
    for chunk in bytes.chunks(max_block) {
        let header = u32::try_from(chunk.len()).expect("small") << 3;
        file.extend(&header.to_le_bytes()[..3]);
        file.extend_from_slice(chunk);
    }
}

#[test]
fn a_replay_cut_short_gives_the_match_up_to_there() {
    // A stream with a 1 KiB window holding stored blocks past the window, then a block header
    // promising bytes the file does not have.
    let frames = header_past_window();
    let mut file = crate::ZSTD_MAGIC.to_vec();
    // No single segment, no checksum, a window of 2^10 (1024) bytes.
    file.extend([0x00, 0x00]);
    append_raw_blocks(&mut file, &frames, 1024);
    file.extend((1000u32 << 3).to_le_bytes()[..3].to_vec());
    file.extend([0u8; 10]);
    let whole = meta_of_replay(Cursor::new(packed(&frames))).expect("a whole replay");
    let cut = meta_of_replay(Cursor::new(file)).expect("a replay cut short");
    assert_eq!(cut, whole);
}

#[test]
fn a_replay_corrupt_mid_stream_is_an_error_not_a_shorter_match() {
    // Valid blocks past the window so the header is decoded, followed by a reserved block type
    // (kind = 3) with trailing bytes still unread: corrupt, not cut short.
    let frames = header_past_window();
    let mut file = crate::ZSTD_MAGIC.to_vec();
    file.extend([0x00, 0x00]);
    append_raw_blocks(&mut file, &frames, 1024);
    // Reserved block type (3 << 1) with extra bytes after it so EOF is not reached.
    file.extend((3u32 << 1).to_le_bytes()[..3].to_vec());
    file.extend([0u8; 64]);
    let refused = meta_of_replay(Cursor::new(file)).expect_err("corrupt mid-stream block");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert!(refused.to_string().contains("Reserved"), "{refused}");
}
