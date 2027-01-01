//! A file of states that can be read from any tick on.
//!
//! ```text
//! File    = "DSTREAM1" version:u8 0 0 0 user_header_len:u32   (16 bytes)
//!           user_header  chunk*  [index]  [trailer]
//! Chunk   = "DSCH" first_tick:u32 flags:u8 0 0 0               (12 bytes)
//!           one Zstandard frame: { varint(length) Frame }*
//! Index   = varint(chunks) { varint(ticks since the chunk before) varint(bytes) }* varint(last_tick)  len:u32  "DSINDEX1"
//! Trailer = bytes  tag:[u8;8]  len:u32  "DSTRAIL1"
//! ```
//!
//! Numbers of fixed size are little endian, and no flag has a meaning yet. A chunk starts with a whole state, so it can be read
//! alone; only in the first one may a [`Sideband`](crate::Sideband) stand before there is a state. It ends with a
//! [`TickSync`] that has the hash of its last state.
//!
//! The hash of a state says nothing of the ticks between two of them: an event that was damaged is gone when the next hash is due.
//! So in a log every hash covers the records of its chunk before it as well, and where there is no state to hash at the end of a
//! chunk, the hash covers those alone: that `TickSync` has the number zero.

use std::fmt;

use crate::StreamError;
use crate::codec::hash;
use crate::frame::{Change, Frame, Origin, Snapshot, TickSync};

#[cfg(feature = "log-write")]
mod cap;
mod index;
mod reader;
mod recover;
#[cfg(feature = "log-write")]
mod writer;

#[cfg(all(kani, feature = "log-write"))]
pub(crate) use cap::{CLOSING_BYTES, Cap};
pub use index::ChunkEntry;
pub use reader::{LogEnds, LogEvent, LogReader, Progress, Trailer};
#[cfg(feature = "log-write")]
pub use writer::{Finished, LogConfig, LogWriter, Written};

/// Ticks of a chunk: 30 seconds.
pub const CHUNK_TICKS: u32 = 900;
/// Most bytes of a log, all its parts together.
pub const MAX_LOG_BYTES: u64 = 256 * 1024 * 1024;
/// Most chunks of a log. Of 30 seconds each, they are five days.
pub const MAX_CHUNKS: usize = 16 * 1024;
/// Most bytes that a chunk may unpack to.
pub const MAX_CHUNK_BYTES: usize = 16 * 1024 * 1024;
/// A chunk that comes to this much is full before its time. What is left up to its limit is room for the record after that.
#[cfg(feature = "log-write")]
const FULL_CHUNK_BYTES: usize = MAX_CHUNK_BYTES / 2;
/// Most bytes that the limits of a log may allow a whole state or a step: both may be the last that a chunk has room for.
#[cfg(feature = "log-write")]
pub const MAX_STATE_BYTES: usize = FULL_CHUNK_BYTES - 128;
pub const MAX_USER_HEADER_BYTES: usize = 64 * 1024;
pub const MAX_TRAILER_BYTES: usize = 2 * 1024 * 1024;

const MAGIC: [u8; 8] = *b"DSTREAM1";
const VERSION: u8 = 1;
const HEADER_BYTES: usize = 16;
const CHUNK_MAGIC: [u8; 4] = *b"DSCH";
const CHUNK_HEADER_BYTES: usize = 12;
const INDEX_MAGIC: [u8; 8] = *b"DSINDEX1";
const INDEX_TAIL_BYTES: usize = 12;
const TRAILER_MAGIC: [u8; 8] = *b"DSTRAIL1";
const TRAILER_TAIL_BYTES: usize = 20;
/// A log holds one stream of one publisher.
const ORIGIN: Origin = Origin {
    stream: 0,
    incarnation: 1,
};

/// Where in a log something is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Header,
    Index,
    Trailer,
    Chunk {
        /// Counted from zero.
        chunk: usize,
        /// The last good tick in it, or its first one.
        tick: u32,
    },
}

/// What is wrong with a log, and where.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub struct LogError {
    pub place: Place,
    pub cause: StreamError,
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.place {
            Place::Header => f.write_str("in the header of the log")?,
            Place::Index => f.write_str("in the index of the log")?,
            Place::Trailer => f.write_str("in the trailer of the log")?,
            Place::Chunk { chunk, tick } => {
                write!(f, "in chunk {chunk} of the log after tick {tick}")?
            }
        }
        write!(f, ": {}", self.cause)
    }
}

impl std::error::Error for LogError {}

/// The records of a chunk so far.
#[derive(Clone, Copy, Default)]
struct Sum(u64);

impl Sum {
    fn add(&mut self, record: &[u8]) {
        self.0 = (self.0 ^ hash(record)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    /// Puts the sum into the hash of a frame, if it has one, or takes it out again.
    fn cover(self, frame: &mut Frame<'_>) {
        match frame {
            Frame::Snapshot(Snapshot { hash, .. })
            | Frame::Delta(
                _,
                Change {
                    hash: Some(hash), ..
                },
            )
            | Frame::TickSync(TickSync {
                hash: Some(hash), ..
            }) => *hash ^= self.0,
            _ => {}
        }
    }
}

#[cfg(feature = "log-write")]
fn header(user_header_bytes: u32) -> [u8; HEADER_BYTES] {
    let [a, b, c, d, e, f, g, h] = MAGIC;
    let [i, j, k, l] = user_header_bytes.to_le_bytes();
    [a, b, c, d, e, f, g, h, VERSION, 0, 0, 0, i, j, k, l]
}

/// How long the user header is.
fn read_header(header: [u8; HEADER_BYTES]) -> Result<usize, StreamError> {
    let [magic @ .., version, x, y, z, i, j, k, l] = header;
    if magic != MAGIC {
        return Err(StreamError::Magic);
    }
    if version != VERSION {
        return Err(StreamError::Version(version));
    }
    if [x, y, z] != [0; 3] {
        return Err(StreamError::Reserved);
    }
    match u32::from_le_bytes([i, j, k, l]) as usize {
        length @ 0..=MAX_USER_HEADER_BYTES => Ok(length),
        _ => Err(StreamError::TooLarge("the user header")),
    }
}

#[cfg(feature = "log-write")]
fn chunk_header(first_tick: u32) -> [u8; CHUNK_HEADER_BYTES] {
    let [a, b, c, d] = CHUNK_MAGIC;
    let [e, f, g, h] = first_tick.to_le_bytes();
    [a, b, c, d, e, f, g, h, 0, 0, 0, 0]
}

/// The first tick of a chunk.
fn read_chunk_header(header: [u8; CHUNK_HEADER_BYTES]) -> Result<u32, StreamError> {
    let [a, b, c, d, e, f, g, h, flags @ ..] = header;
    if [a, b, c, d] != CHUNK_MAGIC {
        return Err(StreamError::Magic);
    }
    if flags != [0; 4] {
        return Err(StreamError::Reserved);
    }
    Ok(u32::from_le_bytes([e, f, g, h]))
}
