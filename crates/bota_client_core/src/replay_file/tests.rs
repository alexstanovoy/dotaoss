//! A packed replay is untrusted: what it may make a player hold and do is
//! bounded, and a stream that asks for more is refused up front.

use std::io::{ErrorKind, Read};

use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use super::{
    MAX_REPLAY_FILE_BYTES, MAX_REPLAY_INFLATION, MAX_REPLAY_UNPACKED_BYTES, MAX_TRAILER_BYTES,
    MAX_TRAILER_FRAMES, UnpackedReplay, ZSTD_MAGIC,
};

fn unpack(packed: Vec<u8>) -> std::io::Result<Vec<u8>> {
    let mut unpacked = Vec::new();
    UnpackedReplay::new(std::io::Cursor::new(packed)).read_to_end(&mut unpacked)?;
    Ok(unpacked)
}

#[test]
fn a_stream_that_unpacks_far_past_its_size_is_refused_as_a_bomb() {
    // Sixteen MiB of one byte pack into a few hundred bytes.
    let packed = compress_to_vec(&vec![7u8; 16 << 20][..], CompressionLevel::Fastest);
    assert!((packed.len() as u64) * MAX_REPLAY_INFLATION < 16 << 20);
    let refused = unpack(packed).expect_err("a bomb");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert!(refused.to_string().contains("a bomb"), "{refused}");
    // An honest stream of the same bytes as a replay holds them unpacks.
    let varied: Vec<u8> = (0..1u32 << 20).flat_map(u32::to_le_bytes).collect();
    let packed = compress_to_vec(&varied[..], CompressionLevel::Fastest);
    assert_eq!(unpack(packed).expect("an honest stream"), varied);
}

#[test]
fn a_stream_asking_for_a_window_above_the_bound_is_refused_before_any_byte() {
    // A frame header: no single segment, a window of 2^(10 + 20) bytes.
    let mut packed = ZSTD_MAGIC.to_vec();
    packed.extend([0x00, 20 << 3]);
    packed.extend([0u8; 64]);
    let refused = unpack(packed).expect_err("a window of a gibibyte");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert!(refused.to_string().contains("does not open"), "{refused}");
}

#[test]
fn bytes_after_the_stream_are_refused() {
    let mut packed = compress_to_vec(&b"a whole stream"[..], CompressionLevel::Fastest);
    packed.push(0);
    let refused = unpack(packed).expect_err("a trailing byte");
    assert!(refused.to_string().contains("after the end"), "{refused}");
}

/// A skippable frame after the stream (the trailer a replay carries its metadata in) is skipped;
/// anything else after it is refused.
#[test]
fn a_skippable_frame_after_the_stream_is_skipped_and_other_bytes_are_not() {
    let stream = compress_to_vec(&b"a whole stream"[..], CompressionLevel::Fastest);
    let skippable = |magic: u32, payload: &[u8]| {
        let mut frame = magic.to_le_bytes().to_vec();
        frame.extend((payload.len() as u32).to_le_bytes());
        frame.extend(payload);
        frame
    };
    let with = |tail: Vec<u8>| [stream.clone(), tail].concat();
    assert_eq!(
        unpack(with(skippable(0x184D_2A50, &[1, 2, 3]))).expect("a trailer"),
        b"a whole stream"
    );
    assert_eq!(
        unpack(with(skippable(0x184D_2A5F, &[]))).expect("an empty one"),
        b"a whole stream"
    );
    for refused in [
        skippable(0x184D_2A60, &[1]),
        skippable(0x184D_2A50, &[1])[..7].to_vec(),
        skippable(0x184D_2A50, &[1, 2])[..9].to_vec(),
        [skippable(0x184D_2A50, &[1]), vec![0]].concat(),
        skippable(0x184D_2A50, &vec![0; MAX_TRAILER_BYTES + 1]),
    ] {
        let error = unpack(with(refused)).expect_err("not a trailer");
        assert!(error.to_string().contains("after the end"), "{error}");
    }
}

/// A Zstandard frame laid out by hand, the way a hostile file is: its blocks are the test's own,
/// so a stream of any size takes no compressor.
struct Crafted(Vec<u8>);

/// The most a block may regenerate: the largest window the header below declares.
const BLOCK: usize = 128 << 10;

impl Crafted {
    fn new() -> Crafted {
        // No single segment, no checksum, a window of 2^17 bytes.
        let mut bytes = ZSTD_MAGIC.to_vec();
        bytes.extend([0x00, 7 << 3]);
        Crafted(bytes)
    }

    fn block(&mut self, kind: u32, size: usize, last: bool) {
        let header = u32::from(last) | kind << 1 | (size as u32) << 3;
        self.0.extend(&header.to_le_bytes()[..3]);
    }

    /// Bytes stored as they are: each costs the file one byte.
    fn raw(&mut self, size: usize, last: bool) {
        self.block(0, size, last);
        self.0.resize(self.0.len() + size, 0xA5);
    }

    /// One byte repeated `size` times: four bytes of file give up to a block.
    fn repeated(&mut self, size: usize, last: bool) {
        self.block(1, size, last);
        self.0.push(7);
    }

    fn skippable(&mut self, size: u32) {
        self.0.extend(0x184D_2A50u32.to_le_bytes());
        self.0.extend(size.to_le_bytes());
        self.0.resize(self.0.len() + size as usize, 0);
    }
}

/// How much of the stream a reader gets, and how it ended; reads in small pieces, holding none.
fn drain(packed: Vec<u8>) -> (u64, std::io::Result<()>) {
    let mut replay = UnpackedReplay::new(std::io::Cursor::new(packed));
    let mut chunk = vec![0u8; 64 << 10];
    let mut total = 0u64;
    loop {
        match replay.read(&mut chunk) {
            Ok(0) => return (total, Ok(())),
            Ok(n) => total += n as u64,
            Err(error) => return (total, Err(error)),
        }
    }
}

#[test]
fn a_replay_unpacking_past_the_absolute_ceiling_is_refused_however_few_times_it_inflates() {
    // A mebibyte stored as it is buys the file an inflation allowance past a gibibyte, which
    // a run of repeated blocks then spends.
    let mut file = Crafted::new();
    for _ in 0..8 {
        file.raw(BLOCK, false);
    }
    let repeats = MAX_REPLAY_UNPACKED_BYTES as usize / BLOCK;
    for repeat in 0..=repeats {
        file.repeated(BLOCK, repeat == repeats);
    }
    assert!(
        (file.0.len() as u64) * MAX_REPLAY_INFLATION > MAX_REPLAY_UNPACKED_BYTES,
        "the inflation bound alone lets this file through"
    );
    let (total, ended) = drain(file.0);
    let refused = ended.expect_err("a replay past the unpacked ceiling");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!("the replay unpacks past {MAX_REPLAY_UNPACKED_BYTES} bytes"),
    );
    assert!(
        total <= MAX_REPLAY_UNPACKED_BYTES,
        "{total} bytes were given"
    );
}

#[test]
fn a_replay_file_past_the_size_ceiling_is_refused() {
    let mut file = Crafted::new();
    for _ in 0..=MAX_REPLAY_FILE_BYTES as usize / BLOCK {
        file.raw(BLOCK, false);
    }
    file.raw(0, true);
    let (_, ended) = drain(file.0);
    let refused = ended.expect_err("a replay file past its ceiling");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!("the replay file is past {MAX_REPLAY_FILE_BYTES} bytes"),
    );
}

#[test]
fn a_trailer_of_more_frames_than_a_replay_carries_is_refused() {
    let mut file = Crafted::new();
    file.raw(4, true);
    for _ in 0..=MAX_TRAILER_FRAMES {
        file.skippable(0);
    }
    let (total, ended) = drain(file.0);
    assert_eq!(total, 4, "the stream itself was whole");
    let refused = ended.expect_err("a trailer of many frames");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!(
            "bytes after the end of the replay's stream: \
             the trailer holds more than {MAX_TRAILER_FRAMES} frames"
        ),
    );
}

#[test]
fn a_trailer_of_more_bytes_than_a_replay_carries_is_refused_however_it_is_split() {
    let half = MAX_TRAILER_BYTES / 2 + 1;
    let mut file = Crafted::new();
    file.raw(4, true);
    file.skippable(half as u32);
    file.skippable(half as u32);
    let (total, ended) = drain(file.0);
    assert_eq!(total, 4, "the stream itself was whole");
    let refused = ended.expect_err("a trailer past its bytes");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!(
            "bytes after the end of the replay's stream: \
             the trailer holds more than {MAX_TRAILER_BYTES} bytes"
        ),
    );
}
