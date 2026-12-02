//! The frames of a `.brp` file a server wrote: one Zstandard stream, read
//! back by a pure-Rust decoder (in the browser too). A replay is untrusted
//! input, so what it may make a player hold and do is bounded.

use std::io::{self, ErrorKind, Read};

use bota_proto::MAX_PAYLOAD_LEN;
use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};

/// The bytes a Zstandard stream starts with. No replay of plain frames
/// starts with them: its first frame is a header of a few bytes, and so
/// its length prefix is small.
pub const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];

/// The largest window a replay's stream may ask a player to keep, in bytes:
/// four times what a server writes with, so a file packed again by hand at
/// a high level still plays.
pub const MAX_REPLAY_WINDOW: u64 = 8 << 20;

/// A replay unpacks to at most this many times the bytes it took from the
/// file, plus one frame: a server's replay unpacks some 87 times, and a
/// file that unpacks far beyond is a bomb.
pub const MAX_REPLAY_INFLATION: u64 = 1024;

/// A replay unpacks to at most this many bytes, whatever its inflation: matches the server
/// recorder's default unpacked ceiling (`crate::limits::DEFAULT_REPLAY_MAX_UNPACKED_BYTES`),
/// covering `MAX_REPLAY_TICKS` (6 hours + 90 s pregame = 650,700 ticks) at
/// `REPLAY_BYTES_PER_TICK_BUDGET` (24 KiB/tick, ~14.89 GiB) with headroom for match setup, chat
/// and heavy teamfight ticks.
pub const MAX_REPLAY_UNPACKED_BYTES: u64 = crate::limits::DEFAULT_REPLAY_MAX_UNPACKED_BYTES;

/// A replay file is read to at most this many bytes, the trailer included: matches the server
/// recorder's default file cap (`crate::limits::DEFAULT_REPLAY_MAX_BYTES`, 256 MiB).
pub const MAX_REPLAY_FILE_BYTES: u64 = crate::limits::DEFAULT_REPLAY_MAX_BYTES;

/// The frames of a packed replay, unpacked as they are read.
pub struct UnpackedReplay<R: Read = Box<dyn Read>> {
    file: Capped<R>,
    decoder: FrameDecoder,
    stage: Stage,
    staged: Vec<u8>,
    staged_read: usize,
    unpacked: u64,
    trailer_frames: usize,
    trailer_bytes: usize,
}

enum Stage {
    FrameHeader,
    Block { checksum: bool },
    Trailer { skip: usize },
    Ended,
}

/// Most bytes of a trailer a replay may carry after its stream, all its frames together.
pub const MAX_TRAILER_BYTES: usize = 2 * 1024 * 1024;

/// Most frames of a trailer: a server writes one (its metadata); a few more leave room for a
/// replay tagged again by hand.
pub const MAX_TRAILER_FRAMES: usize = 4;

// The reader's ceilings must never sit below what the server's default recorder writes.
const _: () = {
    assert!(MAX_REPLAY_UNPACKED_BYTES >= crate::limits::DEFAULT_REPLAY_MAX_UNPACKED_BYTES);
    assert!(
        MAX_REPLAY_UNPACKED_BYTES
            >= crate::limits::MAX_REPLAY_TICKS * crate::limits::REPLAY_BYTES_PER_TICK_BUDGET
    );
    assert!(MAX_REPLAY_FILE_BYTES >= crate::limits::DEFAULT_REPLAY_MAX_BYTES);
    assert!(
        MAX_TRAILER_BYTES
            >= crate::limits::MAX_META_BYTES
                + crate::limits::END_RESERVE_BYTES
                + crate::trailer::OVERHEAD
    );
};

/// Reads until `buf` is full or the reader ends; how many bytes it got.
fn read_up_to(reader: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut got = 0;
    while got < buf.len() {
        match reader.read(&mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(got)
}

/// A replay reader capped at [`MAX_REPLAY_FILE_BYTES`].
pub(crate) struct Capped<R> {
    file: R,
    taken: u64,
}

impl<R> Capped<R> {
    pub(crate) fn new(file: R) -> Self {
        Self { file, taken: 0 }
    }

    pub(crate) fn into_inner(self) -> R {
        self.file
    }

    pub(crate) fn get_mut(&mut self) -> &mut R {
        &mut self.file
    }
}

impl<R: Read> Read for Capped<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        read_capped(&mut self.file, &mut self.taken, buf)
    }
}

fn read_capped(file: &mut impl Read, taken: &mut u64, buf: &mut [u8]) -> io::Result<usize> {
    if buf.is_empty() {
        return Ok(0);
    }
    if *taken >= MAX_REPLAY_FILE_BYTES {
        let mut extra = [0u8; 1];
        let read = file.read(&mut extra)?;
        if read == 0 {
            return Ok(0);
        }
        *taken += read as u64;
        return Err(invalid(format!(
            "the replay file is past {MAX_REPLAY_FILE_BYTES} bytes"
        )));
    }
    let allowed = (MAX_REPLAY_FILE_BYTES - *taken).min(buf.len() as u64) as usize;
    let read = file.read(&mut buf[..allowed])?;
    *taken += read as u64;
    Ok(read)
}

impl UnpackedReplay {
    /// The frames of the stream `file` holds from its first byte on. Nothing
    /// is read until this is.
    pub fn new(file: impl Read + 'static) -> UnpackedReplay {
        Self::with_reader(Box::new(file))
    }
}

impl<R: Read> UnpackedReplay<R> {
    pub(crate) fn with_reader(file: R) -> Self {
        let mut decoder = FrameDecoder::new();
        decoder.set_max_window_size(MAX_REPLAY_WINDOW);
        Self {
            file: Capped::new(file),
            decoder,
            stage: Stage::FrameHeader,
            staged: Vec::new(),
            staged_read: 0,
            unpacked: 0,
            trailer_frames: 0,
            trailer_bytes: 0,
        }
    }

    pub(crate) fn get_mut(&mut self) -> &mut R {
        self.file.get_mut()
    }

    /// Stage a complete header or block before calling the decoder. It uses read_exact
    /// internally and cannot resume when the player yields partway through that read.
    fn fill(&mut self, length: usize) -> io::Result<bool> {
        if self.staged.len() < length {
            self.staged.resize(length, 0);
        }
        while self.staged_read < length {
            match self.file.read(&mut self.staged[self.staged_read..length]) {
                Ok(0) => return Ok(false),
                Ok(n) => self.staged_read += n,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(true)
    }

    fn open(&mut self) -> io::Result<()> {
        let short =
            || invalid("the replay's stream does not open: truncated frame header".to_owned());
        if !self.fill(5)? {
            return Err(short());
        }
        let descriptor = self.staged[4];
        let single_segment = descriptor & 0x20 != 0;
        let dict_length = [0, 1, 2, 4][usize::from(descriptor & 3)];
        let content_length = [usize::from(single_segment), 2, 4, 8][usize::from(descriptor >> 6)];
        let length = 5 + usize::from(!single_segment) + dict_length + content_length;
        if !self.fill(length)? {
            return Err(short());
        }
        self.decoder
            .init(&self.staged[..length])
            .map_err(|error| invalid(format!("the replay's stream does not open: {error}")))?;
        self.staged_read = 0;
        self.stage = Stage::Block {
            checksum: descriptor & 4 != 0,
        };
        Ok(())
    }

    fn decode_block(&mut self, checksum: bool) -> io::Result<()> {
        let short = || {
            io::Error::new(
                ErrorKind::UnexpectedEof,
                "the replay's stream is cut short: truncated block",
            )
        };
        if !self.fill(3).map_err(packed_read_error)? {
            return Err(short());
        }
        let head = u32::from_le_bytes([self.staged[0], self.staged[1], self.staged[2], 0]);
        let kind = (head >> 1) & 3;
        let size = (head >> 3) as usize;
        let body = if kind == 1 { 1 } else { size };
        let footer = if checksum && head & 1 != 0 { 4 } else { 0 };
        let length = if kind == 3 || size > 128 * 1024 {
            // The decoder reports the invalid header before looking for a body.
            3
        } else {
            3 + body + footer
        };
        if !self.fill(length).map_err(packed_read_error)? {
            return Err(short());
        }
        let finished = self
            .decoder
            .decode_blocks(&self.staged[..length], BlockDecodingStrategy::UptoBlocks(1))
            .map_err(|error| invalid(format!("the replay's stream is broken: {error}")))?;
        self.staged_read = 0;
        if finished {
            self.stage = Stage::Trailer { skip: 0 };
        }
        Ok(())
    }

    /// Validate and consume skippable frames, including the metadata trailer, through physical EOF.
    fn read_trailer(&mut self, skip: usize) -> io::Result<()> {
        let bad = |why: &str| invalid(format!("bytes after the end of the replay's stream: {why}"));
        if skip > 0 {
            let mut discard = [0; 8192];
            let limit = skip.min(discard.len());
            match self.file.read(&mut discard[..limit]) {
                Ok(0) => return Err(bad("a frame cut short")),
                Ok(n) => self.stage = Stage::Trailer { skip: skip - n },
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
            return Ok(());
        }
        if !self.fill(8)? && self.staged_read == 0 {
            self.stage = Stage::Ended;
            return Ok(());
        }
        let magic = u32::from_le_bytes(self.staged[..4].try_into().expect("four bytes"));
        if self.staged_read < 8 || magic & 0xFFFF_FFF0 != 0x184D_2A50 {
            return Err(bad("not a skippable frame"));
        }
        if self.trailer_frames == MAX_TRAILER_FRAMES {
            return Err(bad(&format!(
                "the trailer holds more than {MAX_TRAILER_FRAMES} frames"
            )));
        }
        let size = u32::from_le_bytes(self.staged[4..8].try_into().expect("four bytes")) as usize;
        if size > MAX_TRAILER_BYTES - self.trailer_bytes {
            return Err(bad(&format!(
                "the trailer holds more than {MAX_TRAILER_BYTES} bytes"
            )));
        }
        self.trailer_frames += 1;
        self.trailer_bytes += size;
        self.staged_read = 0;
        self.stage = Stage::Trailer { skip: size };
        Ok(())
    }

    fn read_decoded(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.decoder.can_collect() == 0 {
            match self.stage {
                Stage::FrameHeader => self.open()?,
                Stage::Block { checksum } => self.decode_block(checksum)?,
                Stage::Trailer { skip } => self.read_trailer(skip)?,
                Stage::Ended => return Ok(0),
            }
        }
        let read = self.decoder.read(buf)?;
        self.unpacked += read as u64;
        let most = self.file.taken * MAX_REPLAY_INFLATION + MAX_PAYLOAD_LEN as u64;
        if self.unpacked > most {
            return Err(invalid(format!(
                "the replay unpacks past {MAX_REPLAY_INFLATION} times its size: a bomb"
            )));
        }
        if self.unpacked > MAX_REPLAY_UNPACKED_BYTES {
            return Err(invalid(format!(
                "the replay unpacks past {MAX_REPLAY_UNPACKED_BYTES} bytes"
            )));
        }
        Ok(read)
    }
}

/// Only a physical EOF can leave metadata from a partial stream.
fn packed_read_error(error: io::Error) -> io::Error {
    if error.kind() == ErrorKind::UnexpectedEof {
        invalid(format!("the replay's stream is broken: {error}"))
    } else {
        error
    }
}

impl<R: Read> Read for UnpackedReplay<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || matches!(self.stage, Stage::Ended) {
            return Ok(0);
        }
        let read = self.read_decoded(buf);
        if read
            .as_ref()
            .is_err_and(|error| error.kind() != ErrorKind::WouldBlock)
        {
            self.stage = Stage::Ended;
        }
        read
    }
}

/// The frames a replay file holds, from a file that is a Zstandard stream (unpacked as
/// [`UnpackedReplay`] does) or plain frames, as a player reads either. Both are held to the
/// bounds of a replay file.
pub fn replay_frames(mut file: impl Read + 'static) -> io::Result<Box<dyn Read>> {
    let mut magic = [0u8; ZSTD_MAGIC.len()];
    let got = read_up_to(&mut file, &mut magic)?;
    let file = io::Cursor::new(magic[..got].to_vec()).chain(file);
    if got == ZSTD_MAGIC.len() && magic == ZSTD_MAGIC {
        Ok(Box::new(UnpackedReplay::new(file)))
    } else {
        Ok(Box::new(Capped::new(file)))
    }
}

fn invalid(why: String) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, why)
}

#[cfg(test)]
mod tests;
