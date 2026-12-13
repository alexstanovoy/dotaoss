//! The metadata of a replay from a stranger: an unpacked file reads as a packed one does, and a
//! file whose stream breaks, or whose bytes pass a bound, is an error, not a shorter match.

use std::io::{Cursor, ErrorKind};

use dotaoss_proto::{ReplayHeader, ReplayRecord, ServerMsg, encode_frame_to_vec};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use super::{ReplayMeta, meta_of_replay};

fn header() -> Vec<u8> {
    encode_frame_to_vec(&ReplayRecord::Header(ReplayHeader::new(
        dotaoss_core::WIRE_FINGERPRINT,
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
    assert!(from_packed.is_whole());
    assert!(from_plain.is_whole());
    assert_eq!(from_plain, from_packed);
}

#[test]
fn header_only_replay_yields_decodable_metadata_without_a_match_result() {
    // replay_meta crash-02 selects metadata extraction with no bytes after the replay header.
    let replay = header();
    for bytes in [replay.clone(), packed(&replay)] {
        let recorded = meta_of_replay(Cursor::new(bytes)).expect("valid header-only replay");
        assert!(recorded.is_whole());
        let meta = crate::meta::decode(recorded.bytes()).expect("recorded metadata must decode");
        assert_eq!(meta.header.wire_fingerprint, dotaoss_core::WIRE_FINGERPRINT);
        assert!(!meta.complete);
        assert!(!meta.damaged);
        assert_eq!(meta.skipped, 0);
        assert_eq!(meta.header.catalogue_items, 0);
        assert_eq!(meta.header.tick_rate, 0);
        assert_eq!(meta.header.map, u16::MAX);
    }
}

#[test]
fn a_prefix_cut_before_match_start_still_has_a_decodable_metadata_header() {
    let mut replay = header();
    replay.extend([10, 0]);
    let recorded = meta_of_replay(Cursor::new(replay)).expect("a cut replay");
    assert!(!recorded.is_whole());
    let meta = crate::meta::decode(recorded.bytes()).expect("partial metadata must decode");
    assert!(!meta.complete);
    assert!(!meta.damaged);
}

#[test]
fn metadata_rejects_a_second_replay_header() {
    let frames = [header(), header()].concat();
    for file in [packed(&frames), frames] {
        let error = meta_of_replay(Cursor::new(file)).expect_err("a replay has one header");
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(
            error.get_ref().and_then(|cause| cause.downcast_ref()),
            Some(&crate::reader::ReplayRefusal::SecondHeader)
        );
    }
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
fn a_replay_cut_short_gives_partial_metadata_up_to_there() {
    // A stream with a 1 KiB window holding stored blocks past the window, then a block header
    // promising bytes the file does not have.
    let frames = header_past_window();
    let mut file = crate::reader::ZSTD_MAGIC.to_vec();
    // No single segment, no checksum, a window of 2^10 (1024) bytes.
    file.extend([0x00, 0x00]);
    append_raw_blocks(&mut file, &frames, 1024);
    file.extend((1000u32 << 3).to_le_bytes()[..3].to_vec());
    file.extend([0u8; 10]);
    let whole = meta_of_replay(Cursor::new(packed(&frames))).expect("a whole replay");
    let cut = meta_of_replay(Cursor::new(file)).expect("a replay cut short");
    assert_eq!(cut, ReplayMeta::Partial(whole.into_bytes()));
}

#[test]
fn an_unpacked_replay_cut_mid_record_gives_partial_metadata_and_corrupt_tail_is_refused() {
    let frames = header();
    let whole = meta_of_replay(Cursor::new(frames.clone())).expect("whole plain replay");
    let whole_bytes = whole.into_bytes();

    // Truncated inside a length prefix (2 of 4 bytes).
    let mut cut_prefix = frames.clone();
    cut_prefix.extend([10, 0]);
    let cut = meta_of_replay(Cursor::new(cut_prefix)).expect("plain replay cut mid-prefix");
    assert_eq!(cut, ReplayMeta::Partial(whole_bytes.clone()));

    // Truncated inside a valid-length payload (declares 100 bytes, only 10 present).
    let mut cut_payload = frames.clone();
    cut_payload.extend(100u32.to_le_bytes());
    cut_payload.extend([0u8; 10]);
    let cut = meta_of_replay(Cursor::new(cut_payload)).expect("plain replay cut mid-payload");
    assert_eq!(cut, ReplayMeta::Partial(whole_bytes));

    // Complete frame with corrupt payload at EOF is InvalidData, not Partial.
    let mut bad_payload = frames.clone();
    bad_payload.extend(2u32.to_le_bytes());
    bad_payload.extend([0xFF, 0xFF]);
    let refused = meta_of_replay(Cursor::new(bad_payload)).expect_err("corrupt plain record");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);

    // Oversized length prefix at EOF is InvalidData, not Partial.
    let mut bad_len = frames;
    bad_len.extend((dotaoss_proto::MAX_PAYLOAD_LEN as u32 + 1).to_le_bytes());
    let refused = meta_of_replay(Cursor::new(bad_len)).expect_err("oversized plain prefix");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
}

#[test]
fn a_replay_corrupt_mid_stream_is_an_error_not_a_shorter_match() {
    // Valid blocks past the window so the header is decoded, followed by a reserved block type
    // (kind = 3) with trailing bytes still unread: corrupt, not cut short.
    let frames = header_past_window();
    let mut file = crate::reader::ZSTD_MAGIC.to_vec();
    file.extend([0x00, 0x00]);
    append_raw_blocks(&mut file, &frames, 1024);
    // Reserved block type (3 << 1) with extra bytes after it so EOF is not reached.
    file.extend((3u32 << 1).to_le_bytes()[..3].to_vec());
    file.extend([0u8; 64]);
    let refused = meta_of_replay(Cursor::new(file)).expect_err("corrupt mid-stream block");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert!(refused.to_string().contains("Reserved"), "{refused}");
}

#[test]
fn a_corrupt_tail_at_eof_is_an_error_not_partial_metadata() {
    // Valid blocks past the 1 KiB window, followed by corrupt bytes right at EOF (0 trailing
    // bytes): must be InvalidData, never forgiven as Partial.
    let frames = header_past_window();

    // Case A: corrupt compressed block (kind = 2, last = true) right at EOF.
    let mut bad_compressed = crate::reader::ZSTD_MAGIC.to_vec();
    bad_compressed.extend([0x00, 0x00]);
    append_raw_blocks(&mut bad_compressed, &frames, 1024);
    let payload = [0xFFu8; 8];
    let hdr = 1u32 | (2u32 << 1) | ((payload.len() as u32) << 3);
    bad_compressed.extend(&hdr.to_le_bytes()[..3]);
    bad_compressed.extend_from_slice(&payload);
    let refused =
        meta_of_replay(Cursor::new(bad_compressed)).expect_err("corrupt compressed tail at EOF");
    assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");

    // Case B: reserved block (kind = 3, last = true) right at EOF with zero trailing bytes.
    let mut bad_reserved = crate::reader::ZSTD_MAGIC.to_vec();
    bad_reserved.extend([0x00, 0x00]);
    append_raw_blocks(&mut bad_reserved, &frames, 1024);
    bad_reserved.extend((1u32 | (3u32 << 1)).to_le_bytes()[..3].to_vec());
    let refused = meta_of_replay(Cursor::new(bad_reserved)).expect_err("reserved tail at EOF");
    assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");

    // Case C: compressed block whose literals/sequences are corrupt, delivered right up to EOF
    // through a single-byte reader so the last read reaches EOF cleanly.
    let mut bad_compressed_nonlast = crate::reader::ZSTD_MAGIC.to_vec();
    bad_compressed_nonlast.extend([0x00, 0x00]);
    append_raw_blocks(&mut bad_compressed_nonlast, &frames, 1024);
    let hdr = (2u32 << 1) | ((payload.len() as u32) << 3);
    bad_compressed_nonlast.extend(&hdr.to_le_bytes()[..3]);
    bad_compressed_nonlast.extend_from_slice(&payload);
    let refused = meta_of_replay(Cursor::new(bad_compressed_nonlast))
        .expect_err("corrupt non-last compressed tail at EOF");
    assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");

    // Case D: corrupt compressed block whose raw-literals header declares 50 bytes inside a
    // 4-byte block right at EOF: the block is complete in the file, its internals are corrupt.
    let mut bad_literals = crate::reader::ZSTD_MAGIC.to_vec();
    bad_literals.extend([0x00, 0x00]);
    append_raw_blocks(&mut bad_literals, &frames, 1024);
    // Raw literals block (type 0), 2-byte size format (size_format = 1): regen_size = 50 ->
    // 12-bit size 50 => byte0 = ((50 & 0x0F) << 4) | 0x04 = 0x24, byte1 = 50 >> 4 = 0x03.
    let bad_lit_body = [0x24u8, 0x03, 0xAA, 0xBB];
    let hdr = 1u32 | (2u32 << 1) | ((bad_lit_body.len() as u32) << 3);
    bad_literals.extend(&hdr.to_le_bytes()[..3]);
    bad_literals.extend_from_slice(&bad_lit_body);
    let refused =
        meta_of_replay(Cursor::new(bad_literals)).expect_err("corrupt literals size at EOF");
    assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");

    // Case E: valid zstd frame whose unpacked payload ends with a corrupt ReplayRecord.
    let mut bad_record = frames;
    bad_record.extend(2u32.to_le_bytes());
    bad_record.extend([0xFF, 0xFF]);
    let refused =
        meta_of_replay(Cursor::new(packed(&bad_record))).expect_err("corrupt record inside zstd");
    assert_eq!(refused.kind(), ErrorKind::InvalidData, "{refused}");
}

#[test]
fn a_packed_replay_cut_at_any_block_boundary_gives_partial_metadata() {
    let frames = header_past_window();
    let whole_bytes = meta_of_replay(Cursor::new(packed(&frames)))
        .expect("whole replay")
        .into_bytes();

    let base = || {
        let mut file = crate::reader::ZSTD_MAGIC.to_vec();
        file.extend([0x00, 0x00]);
        append_raw_blocks(&mut file, &frames, 1024);
        file
    };

    // 1. Cut right between blocks (0 bytes left after a non-last block).
    let cut_between = base();
    assert_eq!(
        meta_of_replay(Cursor::new(cut_between)).expect("cut between blocks"),
        ReplayMeta::Partial(whole_bytes.clone())
    );

    // 2. Cut mid-block-header (2 of 3 bytes).
    let mut cut_hdr = base();
    cut_hdr.extend([0x00, 0x05]);
    assert_eq!(
        meta_of_replay(Cursor::new(cut_hdr)).expect("cut mid-block-header"),
        ReplayMeta::Partial(whole_bytes.clone())
    );

    // 3. Cut mid-RLE-block (RLE header, missing its 1 repeated byte).
    let mut cut_rle = base();
    cut_rle.extend((1u32 | (1u32 << 1) | (16u32 << 3)).to_le_bytes()[..3].to_vec());
    assert_eq!(
        meta_of_replay(Cursor::new(cut_rle)).expect("cut mid-RLE"),
        ReplayMeta::Partial(whole_bytes.clone())
    );

    // 4. Cut mid-compressed-block (declares 100 bytes, only 4 present).
    let mut cut_compressed = base();
    cut_compressed.extend((1u32 | (2u32 << 1) | (100u32 << 3)).to_le_bytes()[..3].to_vec());
    cut_compressed.extend([0u8; 4]);
    assert_eq!(
        meta_of_replay(Cursor::new(cut_compressed)).expect("cut mid-compressed"),
        ReplayMeta::Partial(whole_bytes.clone())
    );

    // 5. Cut mid-checksum (checksum flag set, last block complete, only 2 of 4 checksum bytes).
    let mut cut_checksum = crate::reader::ZSTD_MAGIC.to_vec();
    cut_checksum.extend([0x04, 0x00]);
    let chunks: Vec<&[u8]> = frames.chunks(1024).collect();
    for (idx, chunk) in chunks.iter().enumerate() {
        let last = u32::from(idx + 1 == chunks.len());
        let hdr = last | (u32::try_from(chunk.len()).expect("small") << 3);
        cut_checksum.extend(&hdr.to_le_bytes()[..3]);
        cut_checksum.extend_from_slice(chunk);
    }
    cut_checksum.extend([0xAA, 0xBB]);
    assert_eq!(
        meta_of_replay(Cursor::new(cut_checksum)).expect("cut mid-checksum"),
        ReplayMeta::Partial(whole_bytes.clone())
    );

    // 6. Valid zstd stream whose unpacked bytes end mid-ReplayRecord (2 bytes of next prefix).
    let mut cut_record = frames;
    cut_record.extend([10, 0]);
    assert_eq!(
        meta_of_replay(Cursor::new(packed(&cut_record))).expect("packed cut mid-record"),
        ReplayMeta::Partial(whole_bytes)
    );
}

#[test]
fn meta_of_replay_rejects_transport_unexpected_eof_in_trailer_instead_of_partial() {
    use std::io::Read;

    struct BrokenRead;

    impl Read for BrokenRead {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                ErrorKind::UnexpectedEof,
                "broken trailer transport",
            ))
        }
    }

    let mut file = packed(&header());
    file.extend(0x184D_2A50u32.to_le_bytes());
    file.extend(16u32.to_le_bytes());
    let err = meta_of_replay(Cursor::new(file).chain(BrokenRead))
        .expect_err("transport UnexpectedEof in trailer must not return Partial");
    assert_eq!(err.kind(), ErrorKind::InvalidData, "{err}");
    assert!(
        err.to_string().contains("broken trailer transport"),
        "{err}"
    );
}
