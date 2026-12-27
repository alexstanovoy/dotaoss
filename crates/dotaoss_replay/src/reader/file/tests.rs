//! A packed replay is untrusted: what it may make a player hold and do is
//! bounded, and a stream that asks for more is refused up front.

use std::io::{Cursor, ErrorKind, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use ruzstd::encoding::{CompressionLevel, compress_to_vec};

use super::{
    MAX_REPLAY_FILE_BYTES, MAX_REPLAY_INFLATION, MAX_REPLAY_UNPACKED_BYTES, MAX_TRAILER_BYTES,
    MAX_TRAILER_FRAMES, UnpackedReplay, ZSTD_MAGIC,
};

fn unpack(packed: Vec<u8>) -> std::io::Result<Vec<u8>> {
    let mut unpacked = Vec::new();
    UnpackedReplay::with_reader_at(std::io::Cursor::new(packed), 0).read_to_end(&mut unpacked)?;
    Ok(unpacked)
}

#[test]
fn unpacked_replay_validates_raw_56_byte_header_before_zstd() {
    use dotaoss_proto::{
        REPLAY_HEADER_LEN, ReplayHeader, ReplayIdCounts, WireRevision, encode_replay_header,
    };

    let body = compress_to_vec(&b"hello replay"[..], CompressionLevel::Fastest);
    let mut valid = encode_replay_header(ReplayHeader::current(dotaoss_core::BUILD_ID)).to_vec();
    valid.extend_from_slice(&body);
    let mut out = Vec::new();
    UnpackedReplay::new(Cursor::new(valid))
        .read_to_end(&mut out)
        .expect("valid header unpacks");
    assert_eq!(out, b"hello replay");

    // Different build_id with compatible WireRevision and ReplayIdCounts STILL opens and plays!
    let mut other_build = dotaoss_core::BUILD_ID;
    other_build[0] ^= 1;
    let mut different_build = encode_replay_header(ReplayHeader::current(other_build)).to_vec();
    different_build.extend_from_slice(&body);
    let mut out2 = Vec::new();
    UnpackedReplay::new(Cursor::new(different_build))
        .read_to_end(&mut out2)
        .expect("compatible header from another build unpacks");
    assert_eq!(out2, b"hello replay");

    // Newer minor revision is refused cleanly.
    let newer_rev = WireRevision {
        epoch: WireRevision::CURRENT.epoch,
        minor: WireRevision::CURRENT.minor + 1,
    };
    let mut mismatched_rev = encode_replay_header(ReplayHeader {
        revision: newer_rev,
        ..ReplayHeader::current(dotaoss_core::BUILD_ID)
    })
    .to_vec();
    mismatched_rev.extend_from_slice(&body);
    let err = UnpackedReplay::new(Cursor::new(mismatched_rev))
        .read_to_end(&mut Vec::new())
        .expect_err("newer minor rev must fail");
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(
        err.get_ref()
            .and_then(|e| e.downcast_ref::<super::ReplayRefusal>()),
        Some(&super::ReplayRefusal::IncompatibleRevision {
            reader: WireRevision::CURRENT,
            file: newer_rev,
        })
    );

    // Larger ID table counts are refused cleanly.
    let bigger_ids = ReplayIdCounts {
        heroes: ReplayIdCounts::CURRENT.heroes + 1,
        ..ReplayIdCounts::CURRENT
    };
    let mut mismatched_ids = encode_replay_header(ReplayHeader {
        ids: bigger_ids,
        ..ReplayHeader::current(dotaoss_core::BUILD_ID)
    })
    .to_vec();
    mismatched_ids.extend_from_slice(&body);
    let err = UnpackedReplay::new(Cursor::new(mismatched_ids))
        .read_to_end(&mut Vec::new())
        .expect_err("unknown ids must fail");
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(
        err.get_ref()
            .and_then(|e| e.downcast_ref::<super::ReplayRefusal>()),
        Some(&super::ReplayRefusal::UnknownIds {
            reader: ReplayIdCounts::CURRENT,
            file: bigger_ids,
        })
    );

    let err = UnpackedReplay::new(Cursor::new(body.clone()))
        .read_to_end(&mut Vec::new())
        .expect_err("truncated header must fail");
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(
        err.get_ref()
            .and_then(|e| e.downcast_ref::<super::ReplayRefusal>()),
        Some(&super::ReplayRefusal::NoHeader)
    );

    let err = crate::reader::scan_keyframes(&mut Cursor::new(body))
        .expect_err("scan_keyframes on short file must refuse with NoHeader");
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(
        err.get_ref()
            .and_then(|e| e.downcast_ref::<super::ReplayRefusal>()),
        Some(&super::ReplayRefusal::NoHeader)
    );

    let err = UnpackedReplay::new(Cursor::new(vec![0u8; REPLAY_HEADER_LEN + 8]))
        .read_to_end(&mut Vec::new())
        .expect_err("bad magic must fail");
    assert_eq!(err.kind(), ErrorKind::InvalidData);
    assert_eq!(
        err.get_ref()
            .and_then(|e| e.downcast_ref::<super::ReplayRefusal>()),
        Some(&super::ReplayRefusal::NotDotaOSS)
    );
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
    let mut replay = UnpackedReplay::with_reader_at(reader, 0);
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

fn stream_unpacking_to(target: u64) -> (RawBlockStream, u64) {
    let block = BLOCK as u64;
    let raw_blocks = (target / MAX_REPLAY_INFLATION).div_ceil(block) + 1;
    let rem = target - raw_blocks * block;
    let full_repeats = rem / block;
    let extra = (rem % block) as usize;
    let repeat_count = full_repeats + u64::from(extra > 0);
    let mut tail = Vec::with_capacity(usize::try_from(repeat_count * 4).expect("fits"));
    for repeat in 0..full_repeats {
        let last = extra == 0 && repeat + 1 == full_repeats;
        let header = u32::from(last) | (1u32 << 1) | ((BLOCK as u32) << 3);
        tail.extend(&header.to_le_bytes()[..3]);
        tail.push(7);
    }
    if extra > 0 {
        let header = 1u32 | (1u32 << 1) | ((extra as u32) << 3);
        tail.extend(&header.to_le_bytes()[..3]);
        tail.push(7);
    }
    let file_size = 6 + raw_blocks * (3 + block) + tail.len() as u64;
    (RawBlockStream::new(raw_blocks, tail), file_size)
}

fn raw_stream_of_file_len(target: u64, trailing: &[u8]) -> RawBlockStream {
    let block_file_len = 3 + BLOCK as u64;
    let stream_target = target - trailing.len() as u64;
    // Leave at least 3 bytes for the final raw block header and at most BLOCK bytes of payload.
    let mut raw_blocks = (stream_target - 6 - 3) / block_file_len;
    let mut rem = stream_target - 6 - raw_blocks * block_file_len;
    if rem > 3 + BLOCK as u64 {
        raw_blocks += 1;
        rem -= block_file_len;
    }
    let pad_raw = usize::try_from(rem - 3).expect("fits in one block");
    let mut tail = Vec::with_capacity(3 + pad_raw + trailing.len());
    let header = 1u32 | ((pad_raw as u32) << 3);
    tail.extend(&header.to_le_bytes()[..3]);
    tail.resize(tail.len() + pad_raw, 0xA5);
    tail.extend_from_slice(trailing);
    assert_eq!(6 + raw_blocks * block_file_len + tail.len() as u64, target);
    RawBlockStream::new(raw_blocks, tail)
}

#[test]
fn a_replay_unpacking_past_the_absolute_ceiling_is_refused_however_few_times_it_inflates() {
    // Exactly MAX_REPLAY_UNPACKED_BYTES unpacks cleanly.
    let (exact_stream, exact_size) = stream_unpacking_to(MAX_REPLAY_UNPACKED_BYTES);
    assert!(exact_size <= MAX_REPLAY_FILE_BYTES);
    assert!(exact_size * MAX_REPLAY_INFLATION > MAX_REPLAY_UNPACKED_BYTES);
    let (total, ended) = drain_reader(exact_stream);
    ended.expect("exact unpacked ceiling must succeed");
    assert_eq!(total, MAX_REPLAY_UNPACKED_BYTES);

    // Exactly MAX_REPLAY_UNPACKED_BYTES + 1 is refused.
    let (over_stream, over_size) = stream_unpacking_to(MAX_REPLAY_UNPACKED_BYTES + 1);
    assert!(over_size <= MAX_REPLAY_FILE_BYTES);
    assert!(
        over_size * MAX_REPLAY_INFLATION > MAX_REPLAY_UNPACKED_BYTES,
        "the inflation bound alone lets this file through"
    );
    let (total, ended) = drain_reader(over_stream);
    let refused = ended.expect_err("a replay one byte past the unpacked ceiling");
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
    // Pure stream: exact MAX_REPLAY_FILE_BYTES succeeds; MAX_REPLAY_FILE_BYTES + 1 is refused.
    let (_, exact_ended) = drain_reader(raw_stream_of_file_len(MAX_REPLAY_FILE_BYTES, &[]));
    exact_ended.expect("exact file size ceiling must succeed");

    let (_, over_ended) = drain_reader(raw_stream_of_file_len(MAX_REPLAY_FILE_BYTES + 1, &[]));
    let refused = over_ended.expect_err("a replay file one byte past its ceiling");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!("the replay file is past {MAX_REPLAY_FILE_BYTES} bytes"),
    );

    // Across stream + trailer boundary: exact N succeeds, exact N + 1 is refused.
    let skippable = |payload_len: usize| {
        let mut frame = Vec::with_capacity(8 + payload_len);
        frame.extend(0x184D_2A50u32.to_le_bytes());
        frame.extend((payload_len as u32).to_le_bytes());
        frame.resize(8 + payload_len, 0);
        frame
    };
    let trailer_ok = skippable(1016);
    let (_, exact_with_trailer) =
        drain_reader(raw_stream_of_file_len(MAX_REPLAY_FILE_BYTES, &trailer_ok));
    exact_with_trailer.expect("exact file size ceiling across stream + trailer must succeed");

    let trailer_over = skippable(1017);
    let (_, over_with_trailer) = drain_reader(raw_stream_of_file_len(
        MAX_REPLAY_FILE_BYTES + 1,
        &trailer_over,
    ));
    let refused = over_with_trailer
        .expect_err("a replay file one byte past its ceiling with trailer must be refused");
    assert_eq!(refused.kind(), ErrorKind::InvalidData);
    assert_eq!(
        refused.to_string(),
        format!("the replay file is past {MAX_REPLAY_FILE_BYTES} bytes"),
    );
}

#[test]
fn a_trailer_of_more_frames_than_a_replay_carries_is_refused() {
    // Exact MAX_TRAILER_FRAMES succeeds.
    let mut exact = Crafted::new();
    exact.raw(4, true);
    for _ in 0..MAX_TRAILER_FRAMES {
        exact.skippable(0);
    }
    let (total, ended) = drain(exact.0);
    ended.expect("exact MAX_TRAILER_FRAMES must succeed");
    assert_eq!(total, 4);

    // MAX_TRAILER_FRAMES + 1 is refused on the extra frame's header without copying its payload.
    let mut over = Crafted::new();
    over.raw(4, true);
    let base_len = over.0.len() as u64;
    for _ in 0..MAX_TRAILER_FRAMES {
        over.skippable(0);
    }
    over.skippable(1 << 20);
    let pulled = Arc::new(AtomicU64::new(0));
    let (total, ended) = drain_reader(SpyReader {
        inner: std::io::Cursor::new(over.0),
        pulled: Arc::clone(&pulled),
    });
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
    let seen = pulled.load(Ordering::Relaxed);
    assert!(
        seen <= base_len + ((MAX_TRAILER_FRAMES + 1) * 8) as u64,
        "extra trailer frame payload was copied ({seen} bytes pulled)"
    );
}

#[test]
fn a_trailer_of_more_bytes_than_a_replay_carries_is_refused_however_it_is_split() {
    let first = MAX_TRAILER_BYTES / 2;
    let second = MAX_TRAILER_BYTES - first;

    // Exact MAX_TRAILER_BYTES split across two frames succeeds.
    let mut exact = Crafted::new();
    exact.raw(4, true);
    exact.skippable(first as u32);
    exact.skippable(second as u32);
    let (total, ended) = drain(exact.0);
    ended.expect("exact MAX_TRAILER_BYTES split across frames must succeed");
    assert_eq!(total, 4);

    // Exact MAX_TRAILER_BYTES + 1 split across two frames is refused.
    let mut over = Crafted::new();
    over.raw(4, true);
    over.skippable(first as u32);
    over.skippable((second + 1) as u32);
    let (total, ended) = drain(over.0);
    assert_eq!(total, 4, "the stream itself was whole");
    let refused = ended.expect_err("a trailer one byte past its limit");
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
                let left =
                    (6 + self.total_non_last - self.pos).min((buf.len() - written) as u64) as usize;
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
    let mut replay = UnpackedReplay::with_reader_at(stream, 0);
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

#[test]
fn packed_replay_distinguishes_a_physical_eof_from_a_transport_error() {
    struct BrokenRead;

    impl Read for BrokenRead {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                ErrorKind::UnexpectedEof,
                "broken transport",
            ))
        }
    }

    let mut packed = ZSTD_MAGIC.to_vec();
    // A complete frame header and a partial raw block.
    packed.extend([0, 0, 9, 0]);
    let cut_short = unpack(packed.clone()).unwrap_err();
    assert_eq!(cut_short.kind(), ErrorKind::UnexpectedEof);
    assert!(cut_short.to_string().contains("cut short"));

    let mut decoder = UnpackedReplay::with_reader_at(Cursor::new(packed).chain(BrokenRead), 0);
    let broken = decoder.read(&mut [0; 8]).unwrap_err();
    assert_eq!(broken.kind(), ErrorKind::InvalidData);
    assert!(broken.to_string().contains("broken transport"));
}

#[test]
fn packed_replay_maps_transport_unexpected_eof_in_header_and_trailer_to_invalid_data() {
    struct BrokenRead;

    impl Read for BrokenRead {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                ErrorKind::UnexpectedEof,
                "broken transport",
            ))
        }
    }

    // 1. Transport UnexpectedEof inside the Zstd frame header.
    let mut header_broken =
        UnpackedReplay::with_reader_at(Cursor::new(ZSTD_MAGIC.to_vec()).chain(BrokenRead), 0);
    let err = header_broken.read(&mut [0; 8]).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("broken transport"), "{err}");

    // 2. Transport UnexpectedEof right after a complete Zstd stream while probing for a trailer.
    let stream = compress_to_vec(&b"complete stream"[..], CompressionLevel::Fastest);
    let mut trailer_head =
        UnpackedReplay::with_reader_at(Cursor::new(stream.clone()).chain(BrokenRead), 0);
    let mut out = Vec::new();
    let err = trailer_head.read_to_end(&mut out).unwrap_err();
    assert_eq!(out, b"complete stream");
    assert_eq!(err.kind(), ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("broken transport"), "{err}");

    // 3. Transport UnexpectedEof while skipping a skippable trailer payload.
    let mut with_trailer_head = stream;
    with_trailer_head.extend(0x184D_2A50u32.to_le_bytes());
    with_trailer_head.extend(16u32.to_le_bytes());
    let mut trailer_body =
        UnpackedReplay::with_reader_at(Cursor::new(with_trailer_head).chain(BrokenRead), 0);
    let mut out = Vec::new();
    let err = trailer_body.read_to_end(&mut out).unwrap_err();
    assert_eq!(out, b"complete stream");
    assert_eq!(err.kind(), ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("broken transport"), "{err}");
}

#[cfg(all(feature = "writer", not(target_arch = "wasm32")))]
#[test]
fn packed_replay_unpacks_complete_checksummed_frame_with_trailer() {
    use std::io::Write as _;

    let payload = b"checksummed replay payload repeated several times for compression!".repeat(8);
    let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 1).expect("encoder");
    encoder.include_checksum(true).expect("enable checksum");
    encoder.write_all(&payload).expect("write payload");
    let stream = encoder.finish().expect("finish checksummed stream");

    // Valid checksummed stream + skippable trailer consumes the 4-byte checksum and trailer cleanly.
    let mut with_trailer = stream.clone();
    with_trailer.extend(0x184D_2A50u32.to_le_bytes());
    with_trailer.extend(4u32.to_le_bytes());
    with_trailer.extend([1, 2, 3, 4]);
    assert_eq!(
        unpack(with_trailer).expect("valid checksummed stream with trailer"),
        payload
    );

    // Non-skippable trailing byte right after the 4-byte checksum is still rejected.
    let mut stray = stream;
    stray.push(0xAA);
    let err = unpack(stray).expect_err("stray byte after checksummed stream must fail");
    assert_eq!(err.kind(), ErrorKind::InvalidData, "{err}");
    assert!(err.to_string().contains("after the end"), "{err}");
}
