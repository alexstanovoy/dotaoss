//! A packed replay is untrusted: what it may make a player hold and do is
//! bounded, and a stream that asks for more is refused up front.

use std::io::{ErrorKind, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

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
    drain_reader(std::io::Cursor::new(packed))
}

fn drain_reader(reader: impl Read + 'static) -> (u64, std::io::Result<()>) {
    let mut replay = UnpackedReplay::new(reader);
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

/// Streams raw blocks of `BLOCK` bytes without holding the whole file in memory, so tests at
/// multi-hundred-MiB file sizes stay light on RAM and free of 32-bit `usize` truncation.
struct RawBlockStream {
    header: [u8; 6],
    header_pos: usize,
    blocks_left: u64,
    block_pos: usize,
    tail: Vec<u8>,
    tail_pos: usize,
}

impl RawBlockStream {
    fn new(raw_blocks: u64, tail: Vec<u8>) -> Self {
        let mut header = [0u8; 6];
        header[..4].copy_from_slice(&ZSTD_MAGIC);
        header[4] = 0x00;
        header[5] = 7 << 3;
        Self {
            header,
            header_pos: 0,
            blocks_left: raw_blocks,
            block_pos: 0,
            tail,
            tail_pos: 0,
        }
    }
}

impl Read for RawBlockStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.header_pos < self.header.len() {
            let n = buf.len().min(self.header.len() - self.header_pos);
            buf[..n].copy_from_slice(&self.header[self.header_pos..self.header_pos + n]);
            self.header_pos += n;
            return Ok(n);
        }
        if self.blocks_left > 0 {
            let block_hdr = ((BLOCK as u32) << 3).to_le_bytes();
            let block_len = 3 + BLOCK;
            let mut written = 0;
            while written < buf.len() && self.blocks_left > 0 {
                if self.block_pos < 3 {
                    let n = (buf.len() - written).min(3 - self.block_pos);
                    buf[written..written + n]
                        .copy_from_slice(&block_hdr[self.block_pos..self.block_pos + n]);
                    self.block_pos += n;
                    written += n;
                } else {
                    let n = (buf.len() - written).min(block_len - self.block_pos);
                    buf[written..written + n].fill(0xA5);
                    self.block_pos += n;
                    written += n;
                }
                if self.block_pos == block_len {
                    self.block_pos = 0;
                    self.blocks_left -= 1;
                }
            }
            return Ok(written);
        }
        if self.tail_pos < self.tail.len() {
            let n = buf.len().min(self.tail.len() - self.tail_pos);
            buf[..n].copy_from_slice(&self.tail[self.tail_pos..self.tail_pos + n]);
            self.tail_pos += n;
            return Ok(n);
        }
        Ok(0)
    }
}

#[test]
fn a_long_five_on_five_match_replay_over_one_gib_unpacks_cleanly() {
    // A 45-minute 5v5 match at 30 ticks/s is 81,000 ticks; at 16 KiB/tick its unpacked stream is
    // ~1.24 GiB, which must not be refused.
    let target: u64 = 1_280 << 20;
    let block = BLOCK as u64;
    let raw_blocks = (target / MAX_REPLAY_INFLATION).div_ceil(block) + 1;
    let repeat_blocks = target / block - raw_blocks;
    let mut file = Crafted::new();
    for _ in 0..raw_blocks {
        file.raw(BLOCK, false);
    }
    for repeat in 0..repeat_blocks {
        file.repeated(BLOCK, repeat + 1 == repeat_blocks);
    }
    let (total, ended) = drain(file.0);
    ended.expect("a legitimate long 5v5 replay unpacks cleanly");
    assert_eq!(total, target);
}

#[test]
fn a_replay_unpacking_past_the_absolute_ceiling_is_refused_however_few_times_it_inflates() {
    // Raw blocks buy the file an inflation allowance past MAX_REPLAY_UNPACKED_BYTES, which
    // repeated blocks then spend.
    let block = BLOCK as u64;
    let raw_blocks = (MAX_REPLAY_UNPACKED_BYTES / MAX_REPLAY_INFLATION).div_ceil(block) + 1;
    let repeat_blocks = MAX_REPLAY_UNPACKED_BYTES / block - raw_blocks + 1;
    let mut tail = Vec::with_capacity(usize::try_from(repeat_blocks * 4).expect("fits"));
    for repeat in 0..repeat_blocks {
        let last = repeat + 1 == repeat_blocks;
        let header = u32::from(last) | (1u32 << 1) | ((BLOCK as u32) << 3);
        tail.extend(&header.to_le_bytes()[..3]);
        tail.push(7);
    }
    let file_size = 6 + raw_blocks * (3 + block) + tail.len() as u64;
    assert!(
        file_size <= MAX_REPLAY_FILE_BYTES,
        "this test must hit the unpacked ceiling before the file size ceiling"
    );
    assert!(
        file_size * MAX_REPLAY_INFLATION > MAX_REPLAY_UNPACKED_BYTES,
        "the inflation bound alone lets this file through"
    );
    let (total, ended) = drain_reader(RawBlockStream::new(raw_blocks, tail));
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
    let raw_blocks = MAX_REPLAY_FILE_BYTES / (BLOCK as u64) + 1;
    let mut tail = Vec::new();
    let header = 1u32;
    tail.extend(&header.to_le_bytes()[..3]);
    let (_, ended) = drain_reader(RawBlockStream::new(raw_blocks, tail));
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

/// Wraps any reader and records how many bytes were pulled from it.
struct SpyReader<R> {
    inner: R,
    pulled: Arc<AtomicU64>,
}

impl<R: Read> Read for SpyReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.pulled.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// Streams a valid zstd header followed by zero-length non-last raw blocks up to `total_bytes`,
/// then a final empty block: every block produces zero output bytes so a single `decoder.read`
/// consumes the entire stream unless the underlying reader enforces the file cap itself.
struct EmptyBlockStream {
    header: [u8; 6],
    pos: u64,
    total_non_last: u64,
}

impl Read for EmptyBlockStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let end = 6 + self.total_non_last + 3;
        if self.pos >= end {
            return Ok(0);
        }
        let mut written = 0;
        while written < buf.len() && self.pos < end {
            if self.pos < 6 {
                buf[written] = self.header[self.pos as usize];
                self.pos += 1;
                written += 1;
            } else if self.pos < 6 + self.total_non_last {
                let left = (6 + self.total_non_last - self.pos).min((buf.len() - written) as u64)
                    as usize;
                buf[written..written + left].fill(0);
                self.pos += left as u64;
                written += left;
            } else {
                let tail = [1u8, 0, 0];
                let idx = (self.pos - (6 + self.total_non_last)) as usize;
                buf[written] = tail[idx];
                self.pos += 1;
                written += 1;
            }
        }
        Ok(written)
    }
}

#[test]
fn empty_zstd_blocks_cannot_read_past_the_file_size_ceiling_in_one_read() {
    let pulled = Arc::new(AtomicU64::new(0));
    let mut header = [0u8; 6];
    header[..4].copy_from_slice(&ZSTD_MAGIC);
    header[4] = 0x00;
    header[5] = 7 << 3;
    // Align to 3-byte empty raw blocks past MAX_REPLAY_FILE_BYTES by ~1 MiB.
    let total_non_last = ((MAX_REPLAY_FILE_BYTES + (1 << 20)) / 3) * 3;
    let stream = SpyReader {
        inner: EmptyBlockStream {
            header,
            pos: 0,
            total_non_last,
        },
        pulled: Arc::clone(&pulled),
    };
    let mut replay = UnpackedReplay::new(stream);
    let mut buf = [0u8; 64];
    let refused = replay
        .read(&mut buf)
        .expect_err("empty blocks past the file size cap must fail inside the first read");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!("the replay file is past {MAX_REPLAY_FILE_BYTES} bytes"),
    );
    let seen = pulled.load(Ordering::Relaxed);
    assert!(
        seen <= MAX_REPLAY_FILE_BYTES + 1,
        "reader pulled {seen} bytes past the {MAX_REPLAY_FILE_BYTES}-byte ceiling"
    );
}

#[test]
fn a_trailer_crossing_the_file_size_ceiling_stops_without_copying_past_the_cap() {
    // Fill the stream to just below MAX_REPLAY_FILE_BYTES, then append a 1 MiB skippable trailer
    // so the combined file crosses MAX_REPLAY_FILE_BYTES inside the trailer payload.
    let block_file_len = 3 + BLOCK as u64;
    let raw_blocks = (MAX_REPLAY_FILE_BYTES - 6 - 3 - 64) / block_file_len;
    let stream_len_so_far = 6 + raw_blocks * block_file_len;
    let pad_raw = (MAX_REPLAY_FILE_BYTES - 16 - stream_len_so_far - 3) as usize;
    let mut tail = Vec::new();
    let header = 1u32 | ((pad_raw as u32) << 3);
    tail.extend(&header.to_le_bytes()[..3]);
    tail.resize(tail.len() + pad_raw, 0xA5);
    // Skippable frame header (8 bytes) + 1 MiB payload (well under MAX_TRAILER_BYTES = 2 MiB).
    let trailer_payload: u32 = 1 << 20;
    tail.extend(0x184D_2A50u32.to_le_bytes());
    tail.extend(trailer_payload.to_le_bytes());
    tail.resize(tail.len() + trailer_payload as usize, 0);

    let pulled = Arc::new(AtomicU64::new(0));
    let reader = SpyReader {
        inner: RawBlockStream::new(raw_blocks, tail),
        pulled: Arc::clone(&pulled),
    };
    let (_, ended) = drain_reader(reader);
    let refused = ended.expect_err("trailer crossing the file size ceiling must be refused");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!("the replay file is past {MAX_REPLAY_FILE_BYTES} bytes"),
    );
    let seen = pulled.load(Ordering::Relaxed);
    assert!(
        seen <= MAX_REPLAY_FILE_BYTES + 1,
        "trailer walk pulled {seen} bytes past the {MAX_REPLAY_FILE_BYTES}-byte ceiling"
    );
}
