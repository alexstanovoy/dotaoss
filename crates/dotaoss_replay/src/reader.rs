//! Read bounded batches of `.drp` records in file order.

#[cfg(not(target_arch = "wasm32"))]
use std::fs::File;
use std::io::{self, BufReader, Chain, Cursor, Read, Seek, SeekFrom};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use dotaoss_proto::{
    LEN_PREFIX, MAX_PAYLOAD_LEN, REPLAY_HEADER_LEN, ReplayCamera, ReplayHeader, ReplayIdCounts,
    ReplayRecord, ServerMsg, SideFacts, SlotId, Tick, WireRevision, decode_payload,
    limits::MAX_SEATS,
};

mod file;
mod meta;

use file::{Capped, check_replay_preamble};
pub use file::{
    MAX_REPLAY_FILE_BYTES, MAX_REPLAY_INFLATION, MAX_REPLAY_UNPACKED_BYTES, MAX_REPLAY_WINDOW,
    MAX_TRAILER_BYTES, MAX_TRAILER_FRAMES, UnpackedReplay, ZSTD_MAGIC, replay_frames,
};
pub use meta::{
    ReplayMeta, meta_in_replay, meta_of_replay, meta_of_replay_with_rules_identity, replay_origin,
};

/// Maximum decoded records released or inspected in one poll.
pub const MAX_RECORDS_PER_POLL: usize = 64;
/// Maximum framing and payload bytes consumed in one poll.
pub const MAX_BYTES_PER_POLL: usize = 256 * 1024;
/// Maximum reader calls in one poll, including interrupted calls.
pub const MAX_READS_PER_POLL: usize = 128;
/// File read-ahead capacity in bytes.
pub const REPLAY_BUFFER_CAPACITY: usize = 8 * 1024;

const _: () = assert!(REPLAY_BUFFER_CAPACITY <= MAX_BYTES_PER_POLL);
/// Bytes of a replay's start read to check its header before playing from a keyframe: its
/// frame header and first block, which holds the header record, whatever the block's size.
const KEYFRAME_HEAD_BYTES: usize = 256 * 1024;
/// Most Zstandard frames [`scan_keyframes`] walks.
const MAX_SCANNED_FRAMES: usize = 1 << 16;

/// The keyframes of a replay, `(tick, offset)` in file order, found by walking its Zstandard
/// frames by their headers (nothing is unpacked but each keyframe's first record): for a replay
/// whose trailer, which lists them, is missing.
pub fn scan_keyframes(reader: &mut (impl Read + Seek)) -> io::Result<Vec<(u32, u64)>> {
    let end = reader.seek(SeekFrom::End(0))?.min(MAX_REPLAY_FILE_BYTES);
    if end < REPLAY_HEADER_LEN as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            ReplayRefusal::NoHeader,
        ));
    }
    reader.seek(SeekFrom::Start(0))?;
    let mut header = [0u8; REPLAY_HEADER_LEN];
    reader.read_exact(&mut header)?;
    check_replay_preamble(&header)
        .map_err(|refusal| io::Error::new(io::ErrorKind::InvalidData, refusal))?;
    let mut keyframes = Vec::new();
    let mut offset = REPLAY_HEADER_LEN as u64;
    for frame in 0..MAX_SCANNED_FRAMES {
        if offset + 4 > end {
            break;
        }
        reader.seek(SeekFrom::Start(offset))?;
        let mut magic = [0u8; 4];
        reader.read_exact(&mut magic)?;
        if magic != file::ZSTD_MAGIC {
            break;
        }
        if frame > 0 {
            reader.seek(SeekFrom::Start(offset))?;
            match first_record(&mut *reader)? {
                ReplayRecord::Keyframe { tick, .. } => keyframes.push((tick.index(), offset)),
                _ => break,
            }
        }
        reader.seek(SeekFrom::Start(offset + 4))?;
        offset += 4 + file::frame_body_len(&mut *reader)?;
    }
    Ok(keyframes)
}

/// The first record of the Zstandard frame `reader` stands at.
fn first_record(reader: &mut impl Read) -> io::Result<ReplayRecord> {
    let mut frame =
        file::UnpackedReplay::with_reader_at(reader.take(KEYFRAME_HEAD_BYTES as u64), 0);
    let mut prefix = [0u8; LEN_PREFIX];
    frame.read_exact(&mut prefix)?;
    let length = u32::from_le_bytes(prefix) as usize;
    if length == 0 || length > MAX_PAYLOAD_LEN {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a keyframe record of {length} bytes"),
        ));
    }
    let mut payload = vec![0u8; length];
    frame.read_exact(&mut payload)?;
    decode_payload(&payload).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}
const _: () = assert!(MAX_BYTES_PER_POLL <= MAX_PAYLOAD_LEN);

struct ReadBudget {
    bytes: usize,
    calls: usize,
}

enum RecordPoll {
    Pending,
    Record(Box<ReplayRecord>),
    Eof,
}

type ReplayReader = Box<dyn Read + Send>;
type PackedReader = Chain<Cursor<Vec<u8>>, BudgetedReader>;

struct BudgetedReader {
    reader: ReplayReader,
    remaining: usize,
}

impl Read for BudgetedReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or_else(|| io::Error::new(io::ErrorKind::WouldBlock, ReadBudgetExhausted))?;
        self.reader.read(buf)
    }
}

#[derive(Debug)]
struct ReadBudgetExhausted;

impl std::fmt::Display for ReadBudgetExhausted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("replay poll read budget exhausted")
    }
}

impl std::error::Error for ReadBudgetExhausted {}

enum SourceReader {
    /// Plain-frame replay, capped at `MAX_REPLAY_FILE_BYTES`.
    Plain(BufReader<Capped<BudgetedReader>>),
    /// Zstandard-packed replay, bounded by [`UnpackedReplay`].
    Unpacked(Box<BufReader<UnpackedReplay<PackedReader>>>),
}

impl SourceReader {
    fn reset_read_budget(&mut self) {
        let input = match self {
            Self::Plain(reader) => reader.get_mut().get_mut(),
            Self::Unpacked(reader) => reader.get_mut().get_mut().get_mut().1,
        };
        input.remaining = MAX_READS_PER_POLL;
    }
}

impl Read for SourceReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(reader) => reader.read(buf),
            Self::Unpacked(reader) => reader.read(buf),
        }
    }
}

struct ReplayStream {
    reader: SourceReader,
    preamble: [u8; REPLAY_HEADER_LEN],
    preamble_read: usize,
    header: Option<ReplayHeader>,
    prefix: [u8; LEN_PREFIX],
    prefix_read: usize,
    payload: Vec<u8>,
    payload_read: usize,
    offset: u64,
    records: u64,
    /// Whether the file turned out to be a Zstandard stream, now read
    /// unpacked. A stream inside the stream is not unpacked again.
    unpacked: bool,
    /// Whether the stream starts at a keyframe's Zstandard frame, its preamble read from the
    /// file's start beforehand.
    at_keyframe: bool,
}

/// Playback progress, for clients to present in their own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayStatus {
    Error,
    Finished,
    Loading,
    CatchingUp,
    Playing,
}

/// Feeds bounded batches of recorded messages out through caller-supplied integer ticks.
///
/// Snapshots, side facts, camera samples and orders wait for their ticks. Messages between them
/// retain file order. Order records become [`ServerMsg::Orders`], line records
/// [`ServerMsg::Heard`].
pub struct ReplayPlayer {
    stream: ReplayStream,
    pending: Option<ReplayRecord>,
    error: Option<io::Error>,
    eof: bool,
    started: bool,
    catching_up: bool,
    cameras: [Option<ReplayCamera>; MAX_SEATS],
    /// Records of a keyframe's join set still to pass over: a player that read the frames
    /// before it holds what they tell.
    skip: u32,
    /// Whether the player started at a keyframe whose record it has not met yet.
    expect_keyframe: bool,
}

impl ReplayPlayer {
    /// Opens a replay without reading records. Read errors appear in [`Self::error`].
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load(path: &Path) -> io::Result<Self> {
        Ok(Self::from_reader(File::open(path)?))
    }

    /// Creates a player without consuming any bytes from the reader, which
    /// holds the frames packed as a server writes them
    /// ([`UnpackedReplay`]), or as they are.
    pub fn from_reader(reader: impl Read + Send + 'static) -> Self {
        Self {
            stream: ReplayStream {
                reader: SourceReader::Plain(BufReader::with_capacity(
                    REPLAY_BUFFER_CAPACITY,
                    Capped::new(BudgetedReader {
                        reader: Box::new(reader),
                        remaining: 0,
                    }),
                )),
                preamble: [0; REPLAY_HEADER_LEN],
                preamble_read: 0,
                header: None,
                prefix: [0; LEN_PREFIX],
                prefix_read: 0,
                payload: Vec::new(),
                payload_read: 0,
                offset: 0,
                records: 0,
                unpacked: false,
                at_keyframe: false,
            },
            pending: None,
            error: None,
            eof: false,
            started: false,
            catching_up: false,
            cameras: [None; MAX_SEATS],
            skip: 0,
            expect_keyframe: false,
        }
    }

    /// Plays the replay from the keyframe whose frame starts at byte `offset` (see
    /// [`crate::meta::MetaRecord::Keyframe`] and [`scan_keyframes`]): the file's raw 56-byte
    /// replay header is validated from its start first, then everything comes from the keyframe
    /// on, its join set included, as if the match had been joined at its tick.
    pub fn from_keyframe(
        mut reader: impl Read + Seek + Send + 'static,
        offset: u64,
    ) -> io::Result<Self> {
        reader.seek(SeekFrom::Start(0))?;
        let mut header_bytes = [0u8; REPLAY_HEADER_LEN];
        if let Err(err) = reader.read_exact(&mut header_bytes) {
            if err.kind() == io::ErrorKind::UnexpectedEof {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    ReplayRefusal::NoHeader,
                ));
            }
            return Err(err);
        }
        let header = check_replay_preamble(&header_bytes)
            .map_err(|refusal| io::Error::new(io::ErrorKind::InvalidData, refusal))?;
        reader.seek(SeekFrom::Start(offset))?;
        let mut player = Self::from_reader(reader);
        player.stream.header = Some(header);
        player.stream.at_keyframe = true;
        player.expect_keyframe = true;
        Ok(player)
    }

    /// Plays packed or plain replay frames held in memory.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self::from_reader(Cursor::new(bytes))
    }

    /// The decoded 56-byte `.drp` header, once read from the start of the stream.
    pub const fn header(&self) -> Option<ReplayHeader> {
        self.stream.header
    }

    /// The most recent due camera sample for this seat.
    pub fn camera(&self, seat: SlotId) -> Option<ReplayCamera> {
        self.cameras
            .get(usize::from(seat.index()))
            .copied()
            .flatten()
    }

    /// Whether clean EOF was reached after all records were played.
    pub fn finished(&self) -> bool {
        self.eof
    }

    /// Terminal framing, decoding or I/O failure; absent on clean EOF.
    pub fn error(&self) -> Option<&io::Error> {
        self.error.as_ref()
    }

    /// Bytes consumed by the parser, excluding file read-ahead.
    #[cfg(test)]
    pub(crate) fn bytes_read(&self) -> u64 {
        self.stream.offset
    }

    /// Current playback state.
    pub fn status(&self) -> ReplayStatus {
        if self.error.is_some() {
            ReplayStatus::Error
        } else if self.finished() {
            ReplayStatus::Finished
        } else if !self.started {
            ReplayStatus::Loading
        } else if self.catching_up {
            ReplayStatus::CatchingUp
        } else {
            ReplayStatus::Playing
        }
    }

    /// Read one bounded batch of messages for a spectator, through an inclusive tick.
    pub fn read_messages_through(&mut self, tick: u32) -> Vec<ServerMsg> {
        messages_of(self.read_through(tick))
    }

    /// Read one bounded batch through an absolute tick supplied by the consumer.
    /// Repeat with the same tick while catching up. Pass `u32::MAX` for sequential
    /// reads. Side facts and cameras retain their positions in the stream.
    /// A later error leaves earlier records in the returned batch.
    pub fn read_through(&mut self, through: u32) -> Vec<ReplayRecord> {
        if self.eof || self.error.is_some() {
            return Vec::new();
        }
        let mut due = Vec::new();
        self.stream.reader.reset_read_budget();
        let mut budget = ReadBudget {
            bytes: MAX_BYTES_PER_POLL,
            calls: MAX_READS_PER_POLL,
        };
        self.catching_up = false;
        for _ in 0..MAX_RECORDS_PER_POLL {
            let record = match self.pending.take() {
                Some(record) => record,
                None => match self.stream.poll_record(&mut budget) {
                    Ok(RecordPoll::Record(record)) => *record,
                    Ok(RecordPoll::Pending) => {
                        self.catching_up = true;
                        return due;
                    }
                    Ok(RecordPoll::Eof) => {
                        self.eof = true;
                        return due;
                    }
                    Err(error) => {
                        self.error = Some(error);
                        return due;
                    }
                },
            };
            if self.skip > 0 {
                self.skip -= 1;
                continue;
            }
            if let ReplayRecord::Keyframe { records, .. } = record {
                // A player that started here takes the join set in; any other came through it.
                if !std::mem::take(&mut self.expect_keyframe) {
                    self.skip = records;
                }
                continue;
            }
            if self.expect_keyframe {
                self.error = Some(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "the replay holds no keyframe at the offset it was opened at",
                ));
                return due;
            }
            let tick = match &record {
                ReplayRecord::Orders { tick, .. }
                | ReplayRecord::Leave { tick, .. }
                | ReplayRecord::Camera { tick, .. }
                | ReplayRecord::SideFacts(SideFacts { tick, .. })
                | ReplayRecord::InferredOrders { tick, .. }
                | ReplayRecord::Quickbuy { tick, .. }
                | ReplayRecord::Msg(ServerMsg::Orders { tick, .. }) => Some(tick.index()),
                ReplayRecord::Msg(ServerMsg::Tick(rec)) => Some(rec.tick.index()),
                ReplayRecord::Msg(ServerMsg::Spectate(rec)) => Some(rec.tick.index()),
                ReplayRecord::Msg(ServerMsg::WorkshopCastability(view)) => Some(view.tick.index()),
                ReplayRecord::Msg(ServerMsg::MatchOver { stats, .. })
                | ReplayRecord::Msg(ServerMsg::MatchAborted {
                    stats: Some(stats), ..
                }) => Some(stats.duration.count()),
                ReplayRecord::Heard(heard) | ReplayRecord::Msg(ServerMsg::Heard(heard)) => {
                    heard.tick.map(Tick::index)
                }
                _ => None,
            };
            if tick.is_some_and(|tick| tick > through) {
                self.pending = Some(record);
                return due;
            }
            let message = match record {
                ReplayRecord::Orders { tick, orders } => ServerMsg::Orders { tick, orders },
                ReplayRecord::Msg(message) => message,
                ReplayRecord::Heard(heard) => ServerMsg::Heard(heard),
                ReplayRecord::Quickbuy { tick, slot, .. }
                    if usize::from(slot.index()) >= MAX_SEATS =>
                {
                    self.error = Some(invalid_seat("quickbuy", tick, slot));
                    return due;
                }
                record @ (ReplayRecord::SideFacts(_)
                | ReplayRecord::InferredOrders { .. }
                | ReplayRecord::Quickbuy { .. }
                | ReplayRecord::LobbyClock { .. }
                | ReplayRecord::DraftFacts(_)) => {
                    due.push(record);
                    continue;
                }
                ReplayRecord::Camera { tick, slot, view } => {
                    let Some(camera) = self.cameras.get_mut(usize::from(slot.index())) else {
                        self.error = Some(invalid_seat("camera", tick, slot));
                        return due;
                    };
                    *camera = Some(view);
                    due.push(ReplayRecord::Camera { tick, slot, view });
                    continue;
                }
                ReplayRecord::Leave { .. } | ReplayRecord::Keyframe { .. } => continue,
            };
            if !self.started && matches!(message, ServerMsg::Spectate(_) | ServerMsg::Tick(_)) {
                self.started = true;
            }
            due.push(ReplayRecord::Msg(message));
        }
        self.catching_up = true;
        due
    }
}

/// The error of a record about a seat no match has.
fn invalid_seat(of: &str, tick: Tick, slot: SlotId) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "replay {of} at tick {} names invalid seat {}",
            tick.index(),
            slot.index()
        ),
    )
}

/// Why a replay is refused up front. It is the inner error of the
/// [`io::Error`] the player reports, so a front end can tell the cases
/// apart with `downcast_ref`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayRefusal {
    /// The opening magic bytes are not `DOTAOSSR`.
    NotDotaOSS,
    /// Recorded with an incompatible wire epoch or newer minor revision.
    IncompatibleRevision {
        reader: WireRevision,
        file: WireRevision,
    },
    /// Recorded with larger ID tables than this build recognizes.
    UnknownIds {
        reader: ReplayIdCounts,
        file: ReplayIdCounts,
    },
    /// The file ended before its 56-byte raw replay header.
    NoHeader,
}

impl std::fmt::Display for ReplayRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotDotaOSS => f.write_str("not a DotaOSS replay"),
            Self::IncompatibleRevision { reader, file } => write!(
                f,
                "incompatible replay wire revision: file is {}.{}, reader supports {}.0..={}.{}",
                file.epoch, file.minor, reader.epoch, reader.epoch, reader.minor
            ),
            Self::UnknownIds { reader, file } => write!(
                f,
                "replay references newer ID tables ({file:?}) than this build supports ({reader:?})"
            ),
            Self::NoHeader => f.write_str(
                "no replay header this build reads: not a DotaOSS replay, or one recorded before \
                 replays had one",
            ),
        }
    }
}

impl std::error::Error for ReplayRefusal {}

/// The messages among what was played: the side facts, which only a team's view has use for,
/// are left out.
fn messages_of(played: Vec<ReplayRecord>) -> Vec<ServerMsg> {
    played
        .into_iter()
        .filter_map(|record| match record {
            ReplayRecord::Msg(message) => Some(message),
            _ => None,
        })
        .collect()
}

impl ReplayStream {
    fn poll_record(&mut self, budget: &mut ReadBudget) -> io::Result<RecordPoll> {
        for _ in 0..=MAX_READS_PER_POLL {
            if self.header.is_none() && self.preamble_read == REPLAY_HEADER_LEN {
                self.header = Some(
                    check_replay_preamble(&self.preamble)
                        .map_err(|refusal| io::Error::new(io::ErrorKind::InvalidData, refusal))?,
                );
            }
            if self.header.is_some() && self.prefix_read == LEN_PREFIX {
                if (self.records == 0 || self.at_keyframe)
                    && !self.unpacked
                    && self.prefix == ZSTD_MAGIC
                {
                    self.unpack();
                    continue;
                }
                if self.payload.is_empty() {
                    self.prepare_payload()?;
                }
                if self.payload_read == self.payload.len() {
                    let record = decode_payload(&self.payload)
                        .map_err(|error| self.failure(io::ErrorKind::InvalidData, error))?;
                    self.prefix_read = 0;
                    self.payload.clear();
                    self.payload_read = 0;
                    self.records += 1;
                    return Ok(RecordPoll::Record(Box::new(record)));
                }
            }
            if budget.bytes == 0 || budget.calls == 0 {
                return Ok(RecordPoll::Pending);
            }
            match self.read_chunk(budget) {
                Ok(0) => return self.end_of_input(),
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error)
                    if error
                        .get_ref()
                        .is_some_and(|e| e.is::<ReadBudgetExhausted>()) =>
                {
                    return Ok(RecordPoll::Pending);
                }
                Err(error) => return Err(self.failure(error.kind(), error)),
            }
        }
        Ok(RecordPoll::Pending)
    }

    /// Reads the rest of the file, the magic just read and what was read
    /// ahead of it put back in front, as the stream it is.
    fn unpack(&mut self) {
        if !matches!(self.reader, SourceReader::Plain(_)) {
            return;
        }
        let empty = BudgetedReader {
            reader: Box::new(io::empty()),
            remaining: 0,
        };
        let SourceReader::Plain(packed) = std::mem::replace(
            &mut self.reader,
            SourceReader::Plain(BufReader::new(Capped::new(empty))),
        ) else {
            return;
        };
        let ahead = [&ZSTD_MAGIC[..], packed.buffer()].concat();
        let file = Cursor::new(ahead).chain(packed.into_inner().into_inner());
        let base_offset = if self.at_keyframe {
            0
        } else {
            REPLAY_HEADER_LEN as u64
        };
        self.reader = SourceReader::Unpacked(Box::new(BufReader::with_capacity(
            REPLAY_BUFFER_CAPACITY,
            UnpackedReplay::with_reader_at(file, base_offset),
        )));
        self.unpacked = true;
        self.prefix_read = 0;
        self.offset = 0;
    }

    fn prepare_payload(&mut self) -> io::Result<()> {
        let length = u32::from_le_bytes(self.prefix) as usize;
        if length == 0 {
            return Err(self.failure(io::ErrorKind::InvalidData, "empty payload length"));
        }
        if length > MAX_PAYLOAD_LEN {
            return Err(self.failure(
                io::ErrorKind::InvalidData,
                format!("payload length {length} exceeds {MAX_PAYLOAD_LEN} bytes"),
            ));
        }
        self.payload.reserve_exact(length);
        self.payload.resize(length, 0);
        Ok(())
    }

    fn read_chunk(&mut self, budget: &mut ReadBudget) -> io::Result<usize> {
        let (target, progress) = if self.header.is_none() {
            (&mut self.preamble[..], &mut self.preamble_read)
        } else if self.prefix_read < LEN_PREFIX {
            (&mut self.prefix[..], &mut self.prefix_read)
        } else {
            (&mut self.payload[..], &mut self.payload_read)
        };
        let length = (target.len() - *progress).min(budget.bytes);
        budget.calls -= 1;
        let count = self
            .reader
            .read(&mut target[*progress..*progress + length])?;
        budget.bytes -= count;
        *progress += count;
        self.offset += count as u64;
        Ok(count)
    }

    fn end_of_input(&self) -> io::Result<RecordPoll> {
        if self.header.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                ReplayRefusal::NoHeader,
            ));
        }
        if self.prefix_read == 0 {
            if self.records == 0 {
                return Err(
                    self.failure(io::ErrorKind::InvalidData, "no replay records in the file")
                );
            }
            return Ok(RecordPoll::Eof);
        }
        let detail = if self.prefix_read < LEN_PREFIX {
            format!(
                "truncated length prefix: expected {LEN_PREFIX} bytes, got {}",
                self.prefix_read
            )
        } else {
            format!(
                "truncated payload: expected {} bytes, got {}",
                self.payload.len(),
                self.payload_read
            )
        };
        Err(self.failure(io::ErrorKind::UnexpectedEof, detail))
    }

    fn failure(&self, kind: io::ErrorKind, detail: impl std::fmt::Display) -> io::Error {
        let partial = if self.header.is_none() {
            self.preamble_read
        } else {
            self.prefix_read + self.payload_read
        };
        let start = self.offset - partial as u64;
        io::Error::new(
            kind,
            format!(
                "replay record {} at byte {start}: {detail}",
                self.records + 1
            ),
        )
    }
}

#[cfg(test)]
mod tests;
