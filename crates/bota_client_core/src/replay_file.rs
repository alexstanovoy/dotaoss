//! The frames of a `.brp` file a server wrote: one Zstandard stream, read
//! back by a pure-Rust decoder (in the browser too). A replay is untrusted
//! input, so what it may make a player hold and do is bounded.

use std::error::Error as _;
use std::io::{self, ErrorKind, Read};

use bota_proto::MAX_PAYLOAD_LEN;
use ruzstd::decoding::{FrameDecoder, StreamingDecoder};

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
/// recorder's default unpacked ceiling (`bota_replay::limits::DEFAULT_REPLAY_MAX_UNPACKED_BYTES`),
/// covering `MAX_REPLAY_TICKS` (6 hours + 90 s pregame = 650,700 ticks) at
/// `REPLAY_BYTES_PER_TICK_BUDGET` (24 KiB/tick, ~14.89 GiB) with headroom for match setup, chat
/// and heavy teamfight ticks.
pub const MAX_REPLAY_UNPACKED_BYTES: u64 = bota_replay::limits::DEFAULT_REPLAY_MAX_UNPACKED_BYTES;

/// A replay file is read to at most this many bytes, the trailer included: matches the server
/// recorder's default file cap (`bota_replay::limits::DEFAULT_REPLAY_MAX_BYTES`, 256 MiB).
pub const MAX_REPLAY_FILE_BYTES: u64 = bota_replay::limits::DEFAULT_REPLAY_MAX_BYTES;

/// The frames of a packed replay, unpacked as they are read.
pub struct UnpackedReplay<R: Read = Box<dyn Read>> {
    state: State<R>,
}

enum State<R: Read> {
    /// Nothing read yet: the stream's header is read with the first read.
    Fresh(R),
    Open(Box<StreamingDecoder<Counted<R>, FrameDecoder>>),
    /// The stream is spent, or broke: nothing more comes.
    Ended,
}

/// The file under the decoder, counting what the decoder took of it.
struct Counted<R> {
    file: R,
    taken: u64,
    /// Bytes unpacked so far, against the bomb bound.
    unpacked: u64,
    /// Whether the underlying file has returned EOF (`Ok(0)`).
    ended: bool,
}

/// Most bytes of a trailer a replay may carry after its stream, all its frames together.
pub const MAX_TRAILER_BYTES: usize = 2 * 1024 * 1024;

/// Most frames of a trailer: a server writes one (its metadata); a few more leave room for a
/// replay tagged again by hand.
pub const MAX_TRAILER_FRAMES: usize = 4;

// The reader's ceilings must never sit below what the server's default recorder writes.
const _: () = {
    assert!(MAX_REPLAY_UNPACKED_BYTES >= bota_replay::limits::DEFAULT_REPLAY_MAX_UNPACKED_BYTES);
    assert!(
        MAX_REPLAY_UNPACKED_BYTES
            >= bota_replay::limits::MAX_REPLAY_TICKS
                * bota_replay::limits::REPLAY_BYTES_PER_TICK_BUDGET
    );
    assert!(MAX_REPLAY_FILE_BYTES >= bota_replay::limits::DEFAULT_REPLAY_MAX_BYTES);
    assert!(
        MAX_TRAILER_BYTES
            >= bota_replay::limits::MAX_META_BYTES
                + bota_replay::limits::END_RESERVE_BYTES
                + bota_replay::trailer::OVERHEAD
    );
};

impl<R: Read> Counted<R> {
    fn check_file_size(&self) -> io::Result<()> {
        if self.taken > MAX_REPLAY_FILE_BYTES {
            return Err(invalid(format!(
                "the replay file is past {MAX_REPLAY_FILE_BYTES} bytes"
            )));
        }
        Ok(())
    }

    /// Why something other than a trailer follows the stream, if it does. A trailer is nothing
    /// but at most [`MAX_TRAILER_FRAMES`] skippable frames (RFC 8878: magic
    /// `0x184D2A50..=0x184D2A5F`, a length, that many bytes) of [`MAX_TRAILER_BYTES`] together,
    /// which a decoder ignores. The metadata a replay carries is one (see
    /// `bota_replay::trailer`).
    fn why_not_a_trailer(&mut self) -> io::Result<Option<String>> {
        let mut bytes_left = MAX_TRAILER_BYTES as u64;
        for frame in 0..=MAX_TRAILER_FRAMES {
            let mut head = [0u8; 8];
            let got = read_up_to(self, &mut head)?;
            if got == 0 {
                return Ok(None);
            }
            let magic = u32::from_le_bytes(head[..4].try_into().expect("four bytes"));
            if got < head.len() || magic & 0xFFFF_FFF0 != 0x184D_2A50 {
                return Ok(Some("not a skippable frame".to_owned()));
            }
            if frame == MAX_TRAILER_FRAMES {
                return Ok(Some(format!(
                    "the trailer holds more than {MAX_TRAILER_FRAMES} frames"
                )));
            }
            let size = u64::from(u32::from_le_bytes(
                head[4..].try_into().expect("four bytes"),
            ));
            if size > bytes_left {
                return Ok(Some(format!(
                    "the trailer holds more than {MAX_TRAILER_BYTES} bytes"
                )));
            }
            bytes_left -= size;
            let skipped = io::copy(&mut Read::by_ref(self).take(size), &mut io::sink())?;
            if skipped < size {
                return Ok(Some("a frame cut short".to_owned()));
            }
        }
        unreachable!("the loop returns on the frame past MAX_TRAILER_FRAMES")
    }
}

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

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = read_capped(&mut self.file, &mut self.taken, buf)?;
        self.ended |= read == 0 && !buf.is_empty();
        Ok(read)
    }
}

/// A replay reader capped at [`MAX_REPLAY_FILE_BYTES`], used for plain-frame replays that do not
/// pass through [`UnpackedReplay`].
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
        Self {
            state: State::Fresh(file),
        }
    }

    fn open(file: R) -> io::Result<State<R>> {
        let counted = Counted {
            file,
            taken: 0,
            unpacked: 0,
            ended: false,
        };
        let decoder = StreamingDecoder::new_with_max_window_size(counted, MAX_REPLAY_WINDOW)
            .map_err(|error| invalid(format!("the replay's stream does not open: {error}")))?;
        Ok(State::Open(Box::new(decoder)))
    }
}

/// Checks unpacked byte bounds after reading `read` bytes from the decoder.
fn check_unpacked_bounds(counted: &mut Counted<impl Read>, read: usize) -> io::Result<()> {
    counted.unpacked += read as u64;
    let most = counted
        .taken
        .saturating_mul(MAX_REPLAY_INFLATION)
        .saturating_add(MAX_PAYLOAD_LEN as u64);
    if counted.unpacked > most {
        return Err(invalid(format!(
            "the replay unpacks past {MAX_REPLAY_INFLATION} times its size: a bomb"
        )));
    }
    if counted.unpacked > MAX_REPLAY_UNPACKED_BYTES {
        return Err(invalid(format!(
            "the replay unpacks past {MAX_REPLAY_UNPACKED_BYTES} bytes"
        )));
    }
    counted.check_file_size()
}

/// Whether `error` came from hitting EOF while reading stream bytes (a truncated stream) rather
/// than corrupt data rejected by the decoder (a bad checksum, reserved block, invalid FSE/Huffman
/// table, etc.).
fn is_eof_decode_error(error: &io::Error) -> bool {
    if error.kind() == ErrorKind::UnexpectedEof {
        return true;
    }
    let mut current: Option<&(dyn std::error::Error + 'static)> = error
        .get_ref()
        .map(|inner| inner as _)
        .or_else(|| error.source());
    while let Some(source) = current {
        if let Some(io_err) = source.downcast_ref::<io::Error>()
            && io_err.kind() == ErrorKind::UnexpectedEof
        {
            return true;
        }
        current = source.source();
    }
    false
}

/// Classifies a decoder error: only a stream whose underlying file hit EOF AND whose decoder
/// failed with an EOF I/O error is `UnexpectedEof` ("cut short"); any decoder rejection (even
/// after EOF was observed) is `InvalidData`.
fn classify_decode_error(ended: bool, error: &io::Error) -> io::Error {
    if ended && is_eof_decode_error(error) {
        io::Error::new(
            ErrorKind::UnexpectedEof,
            format!("the replay's stream is cut short: {error}"),
        )
    } else {
        invalid(format!("the replay's stream is broken: {error}"))
    }
}

/// Reads from an open stream, within the bomb bound; at its end, refuses
/// bytes after it.
fn read_open(
    decoder: &mut StreamingDecoder<Counted<impl Read>, FrameDecoder>,
    buf: &mut [u8],
) -> io::Result<usize> {
    let read = match decoder.read(buf) {
        Ok(read) => read,
        Err(error) => {
            let counted = decoder.get_mut();
            counted.check_file_size()?;
            return Err(classify_decode_error(counted.ended, &error));
        }
    };
    let counted = decoder.get_mut();
    check_unpacked_bounds(counted, read)?;
    if read == 0 && !buf.is_empty() {
        if let Some(why) = counted.why_not_a_trailer()? {
            return Err(invalid(format!(
                "bytes after the end of the replay's stream: {why}"
            )));
        }
        counted.check_file_size()?;
    }
    Ok(read)
}

impl<R: Read> Read for UnpackedReplay<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let State::Fresh(_) = self.state {
            let State::Fresh(file) = std::mem::replace(&mut self.state, State::Ended) else {
                unreachable!("the state was fresh");
            };
            self.state = Self::open(file)?;
        }
        let read = match &mut self.state {
            State::Fresh(_) => unreachable!("opened above"),
            State::Open(decoder) => read_open(decoder, buf),
            State::Ended => Ok(0),
        };
        if read
            .as_ref()
            .is_err_and(|error| error.kind() != ErrorKind::Interrupted)
        {
            self.state = State::Ended;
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
