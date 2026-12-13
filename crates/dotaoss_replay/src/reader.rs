//! Read bounded batches of `.drp` records in file order.
#![allow(
    clippy::float_arithmetic,
    reason = "playback time and the legacy speed setting use fractional ticks"
)]

#[cfg(not(target_arch = "wasm32"))]
use std::fs::File;
use std::io::{self, BufReader, Chain, Cursor, Read, Seek, SeekFrom};
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::time::Duration;

use dotaoss_core::WIRE_FINGERPRINT;
use dotaoss_proto::{
    LEN_PREFIX, MAX_PAYLOAD_LEN, ReplayCamera, ReplayHeader, ReplayRecord, ServerMsg, SideFacts,
    SlotId, decode_payload, fingerprint_to_hex, limits::MAX_SEATS,
};

mod file;
mod meta;

use file::Capped;
pub use file::{
    MAX_REPLAY_FILE_BYTES, MAX_REPLAY_INFLATION, MAX_REPLAY_UNPACKED_BYTES, MAX_REPLAY_WINDOW,
    MAX_TRAILER_BYTES, MAX_TRAILER_FRAMES, UnpackedReplay, ZSTD_MAGIC, replay_frames,
};
pub use meta::{ReplayMeta, meta_in_replay, meta_of_replay, replay_origin};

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
    let mut keyframes = Vec::new();
    let mut offset = 0u64;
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
                ReplayRecord::Keyframe { tick, .. } => keyframes.push((tick, offset)),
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
    let mut frame = file::UnpackedReplay::with_reader(reader.take(KEYFRAME_HEAD_BYTES as u64));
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
    prefix: [u8; LEN_PREFIX],
    prefix_read: usize,
    payload: Vec<u8>,
    payload_read: usize,
    offset: u64,
    records: u64,
    /// Whether the file turned out to be a Zstandard stream, now read
    /// unpacked. A stream inside the stream is not unpacked again.
    unpacked: bool,
    exact_wire: bool,
    /// Whether the stream starts at a keyframe's Zstandard frame, its header read from the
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
    Paused,
    Playing,
}

/// Feeds bounded batches of recorded messages out on the recorded clock.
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
    discard_dt: bool,
    catching_up: bool,
    clock_ticks: f64,
    tick_rate: f64,
    cameras: [Option<ReplayCamera>; MAX_SEATS],
    /// Records of a keyframe's join set still to pass over: a player that read the frames
    /// before it holds what they tell.
    skip: u32,
    /// Whether the player started at a keyframe whose record it has not met yet.
    expect_keyframe: bool,
    /// Whether elapsed time is kept off the clock; records already due still
    /// come out.
    pub paused: bool,
    /// Positive, finite clock multiplier: 1.0 is the recorded pace.
    pub speed: f32,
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
                prefix: [0; LEN_PREFIX],
                prefix_read: 0,
                payload: Vec::new(),
                payload_read: 0,
                offset: 0,
                records: 0,
                unpacked: false,
                exact_wire: false,
                at_keyframe: false,
            },
            pending: None,
            error: None,
            eof: false,
            started: false,
            discard_dt: false,
            catching_up: false,
            clock_ticks: 0.0,
            tick_rate: 30.0,
            cameras: [None; MAX_SEATS],
            skip: 0,
            expect_keyframe: false,
            paused: false,
            speed: 1.0,
        }
    }

    /// Plays the replay from the keyframe whose frame starts at byte `offset` (see
    /// [`crate::meta::MetaRecord::Keyframe`] and [`scan_keyframes`]): the file's header is read
    /// from its start first, then everything comes from the keyframe on, its join set
    /// included, as if the match had been joined at its tick.
    pub fn from_keyframe(
        mut reader: impl Read + Seek + Send + 'static,
        offset: u64,
    ) -> io::Result<Self> {
        reader.seek(SeekFrom::Start(0))?;
        let mut head = Vec::with_capacity(KEYFRAME_HEAD_BYTES);
        (&mut reader)
            .take(KEYFRAME_HEAD_BYTES as u64)
            .read_to_end(&mut head)?;
        let mut header = Self::from_bytes(head);
        while header.stream.records == 0 {
            header.read_through(0);
            if header.stream.records > 0 {
                break;
            }
            if let Some(error) = header.error.take() {
                return Err(error);
            }
            if header.eof {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    ReplayRefusal::NoHeader,
                ));
            }
        }
        reader.seek(SeekFrom::Start(offset))?;
        let mut player = Self::from_reader(reader);
        player.stream.records = 1;
        player.stream.at_keyframe = true;
        player.expect_keyframe = true;
        Ok(player)
    }

    /// Plays packed or plain replay frames held in memory.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self::from_reader(Cursor::new(bytes))
    }

    /// The most recent due camera sample for this seat.
    pub fn camera(&self, seat: SlotId) -> Option<ReplayCamera> {
        self.cameras.get(usize::from(seat.0)).copied().flatten()
    }

    /// Require this build's exact wire before any header has been consumed.
    pub fn require_current_wire(&mut self) -> io::Result<()> {
        if self.stream.records != 0 {
            return Err(io::Error::other(
                "exact replay policy requires an unread header",
            ));
        }
        self.stream.exact_wire = true;
        Ok(())
    }

    /// Advances elapsed seconds and performs at most one batch of replay work.
    ///
    /// Call once per GUI frame. Loading, the first snapshot's render interval,
    /// and budget-limited catch-up do not add elapsed time to the clock.
    /// Already decoded messages are returned even if a later record fails.
    ///
    /// This is the fogless stream, for a viewer of the whole map. A team's view is made from
    /// [`Self::poll_played`] through [`crate::project::TeamProjector::project_record`], which has the side facts.
    pub fn poll(&mut self, dt: f32) -> Vec<ServerMsg> {
        messages_of(self.poll_seconds(f64::from(dt)))
    }

    /// Like [`Self::poll`], with the side facts and camera records needed for projection.
    pub fn poll_played(&mut self, elapsed: Duration) -> Vec<ReplayRecord> {
        self.poll_seconds(elapsed.as_secs_f64())
    }

    fn poll_seconds(&mut self, dt: f64) -> Vec<ReplayRecord> {
        if self.eof || self.error.is_some() {
            return Vec::new();
        }
        if self.started && !self.discard_dt && !self.paused && !self.catching_up {
            let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
            let speed = if self.speed.is_finite() && self.speed > 0.0 {
                self.speed
            } else {
                1.0
            };
            self.advance_ticks(dt * f64::from(speed) * self.tick_rate);
        }
        self.discard_dt = false;
        let loading = !self.started;
        let through = if loading {
            u32::MAX
        } else {
            self.clock_ticks as u32
        };
        let batch = self.read_batch(through, loading);
        for record in &batch {
            match record {
                ReplayRecord::Msg(ServerMsg::MatchStart { info }) => {
                    self.tick_rate = f64::from(info.tick_rate.max(1));
                }
                ReplayRecord::Msg(ServerMsg::Snapshot { view }) if loading => {
                    self.discard_dt = true;
                    self.advance_ticks(f64::from(view.tick));
                }
                _ => {}
            }
        }
        batch
    }

    /// Queues a forward clock jump in ticks, paused or not; performs no I/O.
    pub fn advance_ticks(&mut self, ticks: f64) {
        if !ticks.is_finite() || ticks <= 0.0 {
            return;
        }
        self.clock_ticks = (self.clock_ticks + ticks).min(f64::from(u32::MAX));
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
        } else if self.paused {
            ReplayStatus::Paused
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
        self.read_batch(through, false)
    }

    fn read_batch(&mut self, through: u32, stop_at_first_snapshot: bool) -> Vec<ReplayRecord> {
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
                        self.paused = true;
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
                self.paused = true;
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
                | ReplayRecord::Msg(
                    ServerMsg::Events { tick, .. }
                    | ServerMsg::PauseChanged { tick, .. }
                    | ServerMsg::Orders { tick, .. },
                ) => Some(*tick),
                ReplayRecord::Msg(ServerMsg::WorkshopCastability(view)) => Some(view.tick),
                ReplayRecord::Msg(ServerMsg::Snapshot { view }) => Some(view.tick),
                ReplayRecord::Msg(ServerMsg::MatchOver { stats, .. })
                | ReplayRecord::Msg(ServerMsg::MatchAborted {
                    stats: Some(stats), ..
                }) => Some(stats.duration),
                ReplayRecord::Heard(heard) | ReplayRecord::Msg(ServerMsg::Heard(heard)) => {
                    heard.tick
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
                ReplayRecord::SideFacts(facts) => {
                    due.push(ReplayRecord::SideFacts(facts));
                    continue;
                }
                ReplayRecord::Camera { tick, slot, view } => {
                    let Some(camera) = self.cameras.get_mut(usize::from(slot.0)) else {
                        self.paused = true;
                        self.error = Some(io::Error::new(
                            io::ErrorKind::InvalidData,
                            format!("replay camera at tick {tick} names invalid seat {}", slot.0),
                        ));
                        return due;
                    };
                    *camera = Some(view);
                    due.push(ReplayRecord::Camera { tick, slot, view });
                    continue;
                }
                // The stream takes the one header in before any record comes out.
                ReplayRecord::Header(_)
                | ReplayRecord::Leave { .. }
                | ReplayRecord::SeatName { .. }
                | ReplayRecord::Keyframe { .. } => continue,
            };
            let first_snapshot = !self.started && matches!(message, ServerMsg::Snapshot { .. });
            if first_snapshot {
                self.started = true;
            }
            due.push(ReplayRecord::Msg(message));
            if stop_at_first_snapshot && first_snapshot {
                return due;
            }
        }
        self.catching_up = true;
        due
    }
}

/// Why a replay is refused up front. It is the inner error of the
/// [`io::Error`] the player reports, so a front end can tell the cases
/// apart with `downcast_ref`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayRefusal {
    /// The first record is a header of something else.
    NotDotaOSS,
    /// Recorded with another wire fingerprint than this build plays.
    OtherVersion { recorded: u64, plays: u64 },
    /// The first record is no header this build reads.
    NoHeader,
    /// A header where only the first record may be one.
    SecondHeader,
}

impl std::fmt::Display for ReplayRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotDotaOSS => f.write_str("not a DotaOSS replay"),
            Self::OtherVersion { recorded, plays } => write!(
                f,
                "recorded with wire fingerprint {}; this build plays {}",
                fingerprint_to_hex(*recorded),
                fingerprint_to_hex(*plays)
            ),
            Self::NoHeader => f.write_str(
                "no replay header this build reads: not a DotaOSS replay, or one recorded before \
                 replays had one",
            ),
            Self::SecondHeader => f.write_str("a second replay header"),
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

/// Why a record cannot stand where it does: the first must be this build's
/// header, and no other may be a header.
fn replay_wire_allowed(wire: u64, exact: bool, admitted: bool) -> bool {
    wire == WIRE_FINGERPRINT || (!exact && admitted)
}
#[cfg(test)]
#[test]
fn exact_replay_policy_refuses_even_an_admitted_other_wire() {
    assert!(replay_wire_allowed(WIRE_FINGERPRINT, true, false));
    assert!(!replay_wire_allowed(
        WIRE_FINGERPRINT.wrapping_add(1),
        true,
        true
    ));
    assert!(replay_wire_allowed(
        WIRE_FINGERPRINT.wrapping_add(1),
        false,
        true
    ));
}

fn header_refusal(record: &ReplayRecord, first: bool, exact: bool) -> Option<ReplayRefusal> {
    match (record, first) {
        (ReplayRecord::Header(header), true)
            if header.magic == ReplayHeader::MAGIC
                && replay_wire_allowed(
                    header.wire_fingerprint,
                    exact,
                    dotaoss_core::admits_wire(header.wire_fingerprint),
                ) =>
        {
            None
        }
        (ReplayRecord::Header(header), true) if header.magic != ReplayHeader::MAGIC => {
            Some(ReplayRefusal::NotDotaOSS)
        }
        (ReplayRecord::Header(header), true) => Some(ReplayRefusal::OtherVersion {
            recorded: header.wire_fingerprint,
            plays: WIRE_FINGERPRINT,
        }),
        (_, true) => Some(ReplayRefusal::NoHeader),
        (ReplayRecord::Header(_), false) => Some(ReplayRefusal::SecondHeader),
        (_, false) => None,
    }
}

impl ReplayStream {
    fn poll_record(&mut self, budget: &mut ReadBudget) -> io::Result<RecordPoll> {
        for _ in 0..=MAX_READS_PER_POLL {
            if self.prefix_read == LEN_PREFIX {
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
                    let first = self.records == 0;
                    let record = decode_payload(&self.payload).map_err(|error| {
                        if first {
                            io::Error::new(io::ErrorKind::InvalidData, ReplayRefusal::NoHeader)
                        } else {
                            self.failure(io::ErrorKind::InvalidData, error)
                        }
                    })?;
                    if let Some(refusal) = header_refusal(&record, first, self.exact_wire) {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, refusal));
                    }
                    self.prefix_read = 0;
                    self.payload.clear();
                    self.payload_read = 0;
                    self.records += 1;
                    // The header says what the file is; the match follows it.
                    if !first {
                        return Ok(RecordPoll::Record(Box::new(record)));
                    }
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
        let empty = BudgetedReader {
            reader: Box::new(io::empty()),
            remaining: 0,
        };
        let SourceReader::Plain(packed) = std::mem::replace(
            &mut self.reader,
            SourceReader::Plain(BufReader::new(Capped::new(empty))),
        ) else {
            unreachable!("unpack is called only once on a plain reader");
        };
        let ahead = [&ZSTD_MAGIC[..], packed.buffer()].concat();
        let file = Cursor::new(ahead).chain(packed.into_inner().into_inner());
        self.reader = SourceReader::Unpacked(Box::new(BufReader::with_capacity(
            REPLAY_BUFFER_CAPACITY,
            UnpackedReplay::with_reader(file),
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
        let (target, progress) = if self.prefix_read < LEN_PREFIX {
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
        let start = self.offset - (self.prefix_read + self.payload_read) as u64;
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
