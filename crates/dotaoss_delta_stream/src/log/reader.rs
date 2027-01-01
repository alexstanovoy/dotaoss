use std::io::{ErrorKind, Read, Seek, SeekFrom};

use super::index::{self, MAX_INDEX_BYTES};
use super::{
    CHUNK_HEADER_BYTES, ChunkEntry, HEADER_BYTES, INDEX_MAGIC, INDEX_TAIL_BYTES, LogError,
    MAX_CHUNK_BYTES, MAX_CHUNKS, MAX_LOG_BYTES, MAX_TRAILER_BYTES, ORIGIN, Place, Sum,
    TRAILER_MAGIC, TRAILER_TAIL_BYTES, read_chunk_header, read_header,
};
use crate::StreamError;
use crate::chain::{Chain, check};
use crate::codec::Codec;
use crate::frame::{Frame, FrameLimits, Lead, Origin, TickSync};
use crate::subscriber::Shown;
use crate::unpack::{EMPTY_LAST_BLOCK, MAX_BLOCKS, Part, Room, Unpacker};
use crate::varint::{MAX_U32_BYTES, Reader};

/// Most records, and most calls of the source, in one [`LogReader::poll`]. A page reads between two pictures.
const MAX_RECORDS_PER_POLL: usize = 64;
const MAX_READS_PER_POLL: usize = 128;
/// Most bytes of a record beside the state, the step or the sideband that it holds.
const RECORD_HEAD_BYTES: usize = 64;

/// What an application puts behind the index. It is read without touching a chunk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trailer {
    pub tag: [u8; 8],
    pub bytes: Vec<u8>,
}

/// What stands at the two ends of a log, which tell of it without a codec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEnds {
    pub user_header: Vec<u8>,
    pub trailer: Option<Trailer>,
    /// The space between them.
    start: u64,
    end: u64,
}

impl LogEnds {
    pub fn read(source: &mut (impl Read + Seek)) -> Result<Self, LogError> {
        let (user_header, start, length) = read_start(source).map_err(at(Place::Header))?;
        let (trailer, end) = read_trailer(source, start, length).map_err(at(Place::Trailer))?;
        Ok(Self {
            user_header,
            trailer,
            start,
            end,
        })
    }
}

/// What a log tells, in the order in which it was written.
#[derive(Debug)]
pub enum LogEvent<S> {
    State(Shown<S>),
    Sideband { tick: u32, tag: u16, bytes: Vec<u8> },
}

/// Whether there is more to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Progress {
    More,
    End,
}

/// Reads a log from any tick on, a little in each call.
pub struct LogReader<C: Codec, R> {
    codec: C,
    limits: FrameLimits,
    source: R,
    ends: LogEnds,
    chunks: Vec<ChunkEntry>,
    last_tick: u32,
    /// Whether the log was finished. In one that was not, the last chunk may end anywhere.
    finished: bool,
    /// The chunk that is read, or that is next.
    chunk: usize,
    open: Option<Open<C::State>>,
    /// The tick that is sought: no state before it is told.
    target: Option<u32>,
    /// The last error, until the caller says where to go on.
    failed: Option<LogError>,
}

impl<C: Codec, R: Read + Seek> LogReader<C, R> {
    /// Opens a log. One that was never finished has no index: then its chunks are found by their headers, and the last one alone is
    /// unpacked. What is wrong in a finished log is an error.
    pub fn open(codec: C, mut source: R, limits: FrameLimits) -> Result<Self, LogError> {
        let ends = LogEnds::read(&mut source)?;
        let index = read_index(&mut source, &ends).map_err(at(Place::Index))?;
        let finished = index.is_some();
        let (chunks, last_tick) = match index {
            Some(index) => index,
            None => recover(&mut source, &ends, &limits)?,
        };
        Ok(Self {
            codec,
            limits,
            source,
            ends,
            chunks,
            last_tick,
            finished,
            chunk: 0,
            open: None,
            target: None,
            failed: None,
        })
    }

    pub const fn ends(&self) -> &LogEnds {
        &self.ends
    }

    pub fn chunks(&self) -> &[ChunkEntry] {
        &self.chunks
    }

    pub fn first_tick(&self) -> Option<u32> {
        self.chunks.first().map(|chunk| chunk.first_tick)
    }

    /// The tick of the last thing in the log; none if it is empty.
    pub fn last_tick(&self) -> Option<u32> {
        (!self.chunks.is_empty()).then_some(self.last_tick)
    }

    /// Whether the log was finished, and not cut short.
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    /// Goes to a tick. What is read next are the sidebands of its chunk up to it, then the state that it had, then everything after
    /// it. A tick before the log stands for its first one and a tick after it for its last.
    pub fn seek(&mut self, tick: u32) {
        let after = self
            .chunks
            .partition_point(|chunk| chunk.first_tick <= tick);
        self.chunk = after.saturating_sub(1);
        self.open = None;
        self.target = Some(tick.min(self.last_tick));
        self.failed = None;
    }

    /// Goes to the next chunk, past the damage of this one. Nothing but what was lost is missing then, for each chunk can be read
    /// alone.
    pub fn skip_chunk(&mut self) {
        self.chunk = self.chunk.saturating_add(1);
        self.open = None;
        self.failed = None;
    }

    /// Reads on, and appends what it finds to `out`, if only what was there before an error. An error stays until [`Self::seek`] or
    /// [`Self::skip_chunk`]. A source that would block is asked again in the next call.
    pub fn poll(&mut self, out: &mut Vec<LogEvent<C::State>>) -> Result<Progress, LogError> {
        if let Some(failed) = self.failed {
            return Err(failed);
        }
        let mut budget = Budget {
            records: MAX_RECORDS_PER_POLL,
            room: Room::of_a_call(),
            reads: MAX_READS_PER_POLL,
        };
        self.read_on(&mut budget, out).map_err(|cause| {
            let first_tick = self
                .chunks
                .get(self.chunk)
                .map_or(0, |chunk| chunk.first_tick);
            let chain = self.open.as_ref().and_then(|open| open.chain.as_ref());
            let place = Place::Chunk {
                chunk: self.chunk,
                tick: chain.map_or(first_tick, |chain| chain.tick),
            };
            let error = LogError { place, cause };
            self.failed = Some(error);
            error
        })
    }

    fn read_on(
        &mut self,
        budget: &mut Budget,
        out: &mut Vec<LogEvent<C::State>>,
    ) -> Result<Progress, StreamError> {
        while let Some(&entry) = self.chunks.get(self.chunk) {
            let next = self.chunks.get(self.chunk.saturating_add(1));
            let bounds = Bounds {
                first: self.chunk == 0,
                newest: next.map_or(self.last_tick, |next| next.first_tick),
                // Only what was never finished may end anywhere, and only at its end.
                cut: !self.finished && next.is_none(),
            };
            let ends_log = next.is_none() && !bounds.cut;
            let mut open = match self.open.take() {
                Some(open) => open,
                None => match Open::new(&mut self.source, entry, bounds) {
                    Err(StreamError::Io(ErrorKind::WouldBlock)) => return Ok(Progress::More),
                    open => open?,
                },
            };
            let read = open.read(&mut self.source, budget, &self.limits);
            let open = self.open.insert(open);
            match read? {
                Found::Record(record) => {
                    budget.records = budget.records.saturating_sub(1);
                    open.play(&self.codec, &self.limits, record, &mut self.target, out)?;
                }
                Found::Pending => return Ok(Progress::More),
                Found::End => {
                    if ends_log && open.tick != self.last_tick {
                        return Err(StreamError::OutOfRange);
                    }
                    if let Some(target) = self.target.take() {
                        open.settle(&self.codec, target, out);
                    }
                    self.open = None;
                    self.chunk = self.chunk.saturating_add(1);
                }
            }
        }
        Ok(Progress::End)
    }
}

/// What one call may still do.
struct Budget {
    records: usize,
    room: Room,
    reads: usize,
}

enum Found {
    Record(Record),
    /// The budget is spent, or the source has nothing yet.
    Pending,
    End,
}

/// How long the next record is, all of which is there.
#[derive(Clone, Copy)]
struct Record {
    /// The bytes that tell the length of the others.
    head: usize,
    frame: usize,
}

/// What a chunk may hold, going by its place in the log.
#[derive(Clone, Copy)]
struct Bounds {
    /// Whether it is the first one, in which alone sidebands may stand before there is a state.
    first: bool,
    /// The first tick of the next chunk, or the last one of the log. Nothing in this chunk is later, or time would go back.
    newest: u32,
    /// Whether it may end anywhere.
    cut: bool,
}

/// A chunk that is being read.
struct Open<S> {
    first_tick: u32,
    bounds: Bounds,
    /// Whether its header was read.
    headed: bool,
    unpacker: Unpacker,
    /// The bytes of the chunk that are not read yet.
    left: u64,
    /// The part of the packed chunk that is read next, as far as it is there.
    part: Vec<u8>,
    part_read: usize,
    /// What is unpacked and not played yet, from `at` on.
    records: Vec<u8>,
    at: usize,
    /// Whether a record was played, and whether the last one had the hash that ends a chunk.
    begun: bool,
    closed: bool,
    sum: Sum,
    chain: Option<Chain<S>>,
    shown: Option<u32>,
    /// The tick of the last record of any kind.
    tick: u32,
}

impl<S> Open<S> {
    fn new<R: Read + Seek>(
        source: &mut R,
        entry: ChunkEntry,
        bounds: Bounds,
    ) -> Result<Self, StreamError> {
        source.seek(SeekFrom::Start(entry.offset))?;
        Ok(Self {
            first_tick: entry.first_tick,
            bounds,
            headed: false,
            unpacker: Unpacker::new(MAX_CHUNK_BYTES),
            left: u64::from(entry.bytes),
            part: Vec::new(),
            part_read: 0,
            records: Vec::new(),
            at: 0,
            begun: false,
            closed: false,
            sum: Sum::default(),
            chain: None,
            shown: None,
            tick: entry.first_tick,
        })
    }

    /// Reads on until the next record is there.
    fn read<R: Read>(
        &mut self,
        source: &mut R,
        budget: &mut Budget,
        limits: &FrameLimits,
    ) -> Result<Found, StreamError> {
        if !self.headed && !self.read_header(source, budget)? {
            return Ok(Found::Pending);
        }
        loop {
            if budget.records == 0 {
                return Ok(Found::Pending);
            }
            match next_record(self.records.get(self.at..).unwrap_or_default(), limits) {
                Ok(record) => return Ok(Found::Record(record)),
                Err(StreamError::Truncated) => {}
                Err(error) => return Err(error),
            }
            if self.unpacker.part() == Part::End {
                let whole = self.closed && self.at == self.records.len() && self.left == 0;
                return if whole || self.bounds.cut {
                    Ok(Found::End)
                } else {
                    Err(StreamError::Truncated)
                };
            }
            if !budget.room.holds_a_block() || !self.fill(source, budget)? {
                return Ok(Found::Pending);
            }
            self.records.drain(..self.at.min(self.records.len()));
            self.at = 0;
            self.unpacker
                .take(&self.part, &mut budget.room, &mut self.records)?;
            self.clear_part();
        }
    }

    fn clear_part(&mut self) {
        self.part.clear();
        self.part_read = 0;
    }

    /// Reads the header of the chunk. False if it has to be asked again.
    fn read_header<R: Read>(
        &mut self,
        source: &mut R,
        budget: &mut Budget,
    ) -> Result<bool, StreamError> {
        while self.part_read < CHUNK_HEADER_BYTES {
            if !self.read_part(source, budget, CHUNK_HEADER_BYTES)? {
                return Ok(false);
            }
        }
        if read_chunk_header(Reader::new(&self.part).array()?)? != self.first_tick {
            return Err(StreamError::Gap);
        }
        self.clear_part();
        self.headed = true;
        Ok(true)
    }

    /// Reads until the next part of the packed chunk is whole. False if it has to be asked again.
    fn fill<R: Read>(&mut self, source: &mut R, budget: &mut Budget) -> Result<bool, StreamError> {
        loop {
            let start = self.part.get(..self.part_read).unwrap_or_default();
            let length = match self.unpacker.part().length(start) {
                // What is no block is what the disk holds behind the end of the writing.
                Err(_) if self.bounds.cut => return self.end_cut(),
                length => length?,
            };
            if self.part_read >= length {
                self.part.truncate(length);
                return Ok(true);
            }
            let missing = length.saturating_sub(self.part_read);
            if missing as u64 > self.left {
                return self.end_cut();
            }
            if !self.read_part(source, budget, length)? {
                return Ok(false);
            }
        }
    }

    /// Asks the source once for what is missing of a part of `length` bytes. False if that has to wait for the next call.
    fn read_part<R: Read>(
        &mut self,
        source: &mut R,
        budget: &mut Budget,
        length: usize,
    ) -> Result<bool, StreamError> {
        if budget.reads == 0 {
            return Ok(false);
        }
        budget.reads = budget.reads.saturating_sub(1);
        self.part.resize(length, 0);
        let room = self.part.get_mut(self.part_read..).unwrap_or_default();
        match source.read(room) {
            Ok(0) => return Err(StreamError::Truncated),
            Ok(read) => {
                self.part_read = self.part_read.saturating_add(read);
                self.left = self.left.saturating_sub(read as u64);
            }
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(false),
            Err(error) => return Err(error.into()),
        }
        Ok(true)
    }

    /// The chunk ends here, within a part or before what is none. If that may be, an end is put in its place.
    fn end_cut(&mut self) -> Result<bool, StreamError> {
        if !self.bounds.cut || self.unpacker.part() != Part::Block {
            return Err(StreamError::Truncated);
        }
        self.left = 0;
        self.part = EMPTY_LAST_BLOCK.to_vec();
        self.part_read = EMPTY_LAST_BLOCK.len();
        Ok(true)
    }

    /// Plays the next record.
    fn play<C: Codec<State = S>>(
        &mut self,
        codec: &C,
        limits: &FrameLimits,
        record: Record,
        target: &mut Option<u32>,
        out: &mut Vec<LogEvent<S>>,
    ) -> Result<(), StreamError> {
        let records = std::mem::take(&mut self.records);
        let (whole, frame) = self.pass(&records, record);
        let played = read_frame(frame, limits).and_then(|mut frame| {
            self.sum.cover(&mut frame);
            self.sum.add(whole);
            self.play_frame(codec, frame, target, out)
        });
        self.records = records;
        played
    }

    /// Goes past a record; its tick.
    fn tick_of(&mut self, record: Record, limits: &FrameLimits) -> Result<u32, StreamError> {
        let records = std::mem::take(&mut self.records);
        let (_, frame) = self.pass(&records, record);
        let tick = read_frame(frame, limits).and_then(|frame| tick_of(&frame));
        self.records = records;
        tick
    }

    /// Goes past a record; its bytes, and those of its frame.
    fn pass<'a>(&mut self, records: &'a [u8], record: Record) -> (&'a [u8], &'a [u8]) {
        let from = self.at;
        let end = from
            .saturating_add(record.head)
            .saturating_add(record.frame);
        self.at = end;
        let whole = records.get(from..end).unwrap_or_default();
        (whole, whole.get(record.head..).unwrap_or_default())
    }

    fn play_frame<C: Codec<State = S>>(
        &mut self,
        codec: &C,
        frame: Frame<'_>,
        target: &mut Option<u32>,
        out: &mut Vec<LogEvent<S>>,
    ) -> Result<(), StreamError> {
        let begins = !std::mem::replace(&mut self.begun, true);
        // Every chunk can be read alone, and only before the first state is there nothing to start from.
        if begins && !self.bounds.first && !matches!(frame, Frame::Snapshot(_)) {
            return Err(StreamError::Gap);
        }
        let tick = tick_of(&frame)?;
        if begins && tick != self.first_tick {
            return Err(StreamError::Gap);
        }
        let last = match frame {
            // The last state may be older than a sideband behind it.
            Frame::TickSync(sync) if sync.seq > 0 => {
                self.chain.as_ref().map_or(0, |chain| chain.tick)
            }
            _ => self.tick,
        };
        if tick < last {
            return Err(StreamError::TickWentBack { last, next: tick });
        }
        if tick > self.bounds.newest {
            let next = self.bounds.newest;
            return Err(StreamError::TickWentBack { last: tick, next });
        }
        self.tick = self.tick.max(tick);
        self.closed = matches!(frame, Frame::TickSync(TickSync { hash: Some(_), .. }));
        // The state that is sought is the one before this record.
        if let Some(sought) = target.filter(|sought| *sought < tick && self.chain.is_some()) {
            self.settle(codec, sought, out);
            *target = None;
        }
        match frame {
            Frame::Sideband(sideband) => {
                out.push(LogEvent::Sideband {
                    tick,
                    tag: sideband.tag,
                    bytes: sideband.bytes.to_vec(),
                });
                return Ok(());
            }
            Frame::Snapshot(snapshot) => {
                if self.chain.is_some() {
                    return Err(StreamError::Gap);
                }
                let state = codec.decode_snapshot(snapshot.state)?;
                check(codec, &state, Some(snapshot.hash))?;
                self.chain = Some(Chain::new(snapshot.seq, tick, state.into()));
            }
            Frame::Delta(_, change) => {
                let chain = self.chain.as_mut().ok_or(StreamError::Gap)?;
                chain.apply(codec, &change)?;
            }
            // The end of a chunk that stands for its records alone, whose sum was taken out of the hash.
            Frame::TickSync(sync) if sync.seq == 0 => {
                return match sync.hash {
                    Some(0) if !begins => Ok(()),
                    _ => Err(StreamError::WrongHash),
                };
            }
            Frame::TickSync(sync) => {
                let chain = self.chain.as_ref().filter(|chain| chain.seq == sync.seq);
                let chain = chain.ok_or(StreamError::Gap)?;
                check(codec, &*chain.at(codec, tick), sync.hash)?;
                // The end of a chunk says again what was told.
                if self.shown.is_some_and(|shown| shown >= tick) {
                    return Ok(());
                }
            }
            Frame::Bundle(_) => return Err(StreamError::UnknownTag(3)),
            Frame::SnapshotPair(_) => return Err(StreamError::UnknownTag(6)),
        }
        if target.is_none_or(|sought| sought <= tick) {
            *target = None;
            self.settle(codec, tick, out);
        }
        Ok(())
    }

    /// Tells the last state as it is at a tick.
    fn settle<C: Codec<State = S>>(&mut self, codec: &C, tick: u32, out: &mut Vec<LogEvent<S>>) {
        if let Some(chain) = &self.chain {
            let tick = tick.max(chain.tick);
            let state = chain.at(codec, tick);
            self.shown = Some(tick);
            out.push(LogEvent::State(Shown { tick, state }));
        }
    }
}

/// The next record, once all of it is there.
fn next_record(records: &[u8], limits: &FrameLimits) -> Result<Record, StreamError> {
    let mut reader = Reader::new(records);
    let most = limits.max_snapshot_bytes.max(limits.max_delta_bytes);
    let frame = reader.length(most.saturating_add(RECORD_HEAD_BYTES), "a record")?;
    if frame == 0 {
        return Err(StreamError::OutOfRange);
    }
    let head = records.len().saturating_sub(reader.left());
    if frame > reader.left() {
        return Err(StreamError::Truncated);
    }
    Ok(Record { head, frame })
}

/// A frame of a log. The chunk is packed as a whole, so none of its frames is.
fn read_frame<'a>(bytes: &'a [u8], limits: &FrameLimits) -> Result<Frame<'a>, StreamError> {
    let (lead, body) = Lead::split(bytes)?;
    if lead.packed {
        return Err(StreamError::Reserved);
    }
    Frame::read(lead, body, limits)
}

/// The tick of a frame that a log may hold, which is of the log's own stream.
fn tick_of(frame: &Frame<'_>) -> Result<u32, StreamError> {
    let (origin, tick): (Origin, u32) = match frame {
        Frame::Snapshot(snapshot) => (snapshot.origin, snapshot.tick),
        Frame::Delta(origin, change) => (*origin, change.tick),
        Frame::TickSync(sync) => (sync.origin, sync.tick),
        Frame::Sideband(sideband) => (ORIGIN, sideband.tick),
        Frame::Bundle(_) => return Err(StreamError::UnknownTag(3)),
        Frame::SnapshotPair(_) => return Err(StreamError::UnknownTag(6)),
    };
    if origin != ORIGIN {
        return Err(StreamError::OutOfRange);
    }
    Ok(tick)
}

fn at(place: Place) -> impl Fn(StreamError) -> LogError {
    move |cause| LogError { place, cause }
}

fn read_at<R: Read + Seek>(
    source: &mut R,
    offset: u64,
    room: &mut [u8],
) -> Result<(), StreamError> {
    source.seek(SeekFrom::Start(offset))?;
    Ok(source.read_exact(room)?)
}

/// The user header, where the chunks start, and how long the file is.
fn read_start<R: Read + Seek>(source: &mut R) -> Result<(Vec<u8>, u64, u64), StreamError> {
    let length = source.seek(SeekFrom::End(0))?;
    if length > MAX_LOG_BYTES {
        return Err(StreamError::TooLarge("the log"));
    }
    if length < HEADER_BYTES as u64 {
        return Err(StreamError::Truncated);
    }
    let mut header = [0; HEADER_BYTES];
    read_at(source, 0, &mut header)?;
    let user_header_bytes = read_header(header)?;
    let start = (HEADER_BYTES as u64).saturating_add(user_header_bytes as u64);
    if start > length {
        return Err(StreamError::Truncated);
    }
    let mut user_header = vec![0; user_header_bytes];
    source.read_exact(&mut user_header)?;
    Ok((user_header, start, length))
}

/// The last `N` bytes before `end`, if they end with a magic word.
fn read_tail<const N: usize, R: Read + Seek>(
    source: &mut R,
    start: u64,
    end: u64,
    magic: [u8; 8],
) -> Result<Option<([u8; N], u64)>, StreamError> {
    let Some(at) = end.checked_sub(N as u64).filter(|at| *at >= start) else {
        return Ok(None);
    };
    let mut tail = [0; N];
    read_at(source, at, &mut tail)?;
    Ok(tail.ends_with(&magic).then_some((tail, at)))
}

/// The `length` bytes before `end`.
fn read_before<R: Read + Seek>(
    source: &mut R,
    start: u64,
    end: u64,
    length: usize,
) -> Result<(Vec<u8>, u64), StreamError> {
    let from = end
        .checked_sub(length as u64)
        .filter(|from| *from >= start)
        .ok_or(StreamError::Truncated)?;
    let mut bytes = vec![0; length];
    read_at(source, from, &mut bytes)?;
    Ok((bytes, from))
}

/// The trailer, if there is one, and where what stands before it ends.
fn read_trailer<R: Read + Seek>(
    source: &mut R,
    start: u64,
    end: u64,
) -> Result<(Option<Trailer>, u64), StreamError> {
    let tail = read_tail::<TRAILER_TAIL_BYTES, R>(source, start, end, TRAILER_MAGIC)?;
    let Some((tail, end)) = tail else {
        return Ok((None, end));
    };
    let mut reader = Reader::new(&tail);
    let tag = reader.array()?;
    let length = u32::from_le_bytes(reader.array()?) as usize;
    if length > MAX_TRAILER_BYTES {
        return Err(StreamError::TooLarge("the trailer"));
    }
    let (bytes, end) = read_before(source, start, end, length)?;
    Ok((Some(Trailer { tag, bytes }), end))
}

type Chunks = (Vec<ChunkEntry>, u32);

fn read_index<R: Read + Seek>(
    source: &mut R,
    ends: &LogEnds,
) -> Result<Option<Chunks>, StreamError> {
    let tail = read_tail::<INDEX_TAIL_BYTES, R>(source, ends.start, ends.end, INDEX_MAGIC)?;
    let Some((tail, end)) = tail else {
        // A trailer is written behind an index alone.
        return match ends.trailer {
            Some(_) => Err(StreamError::Magic),
            None => Ok(None),
        };
    };
    let length = u32::from_le_bytes(Reader::new(&tail).array()?) as usize;
    if length > MAX_INDEX_BYTES {
        return Err(StreamError::TooLarge("the index"));
    }
    let (body, end) = read_before(source, ends.start, end, length)?;
    index::decode(&body, ends.start, end).map(Some)
}

/// The chunks of a log that was never finished. It ends within its last chunk, or within the index that was being written.
fn recover<R: Read + Seek>(
    source: &mut R,
    ends: &LogEnds,
    limits: &FrameLimits,
) -> Result<Chunks, LogError> {
    let mut chunks: Vec<ChunkEntry> = Vec::new();
    let mut offset = ends.start;
    while chunks.len() < MAX_CHUNKS {
        let before = chunks.last().map_or(0, |chunk| chunk.first_tick);
        let place = at(Place::Chunk {
            chunk: chunks.len(),
            tick: before,
        });
        let Some((entry, whole)) = find_chunk(source, offset, ends.end).map_err(&place)? else {
            break;
        };
        if entry.first_tick < before {
            let next = entry.first_tick;
            return Err(place(StreamError::TickWentBack { last: before, next }));
        }
        chunks.push(entry);
        offset = offset.saturating_add(u64::from(entry.bytes));
        if !whole {
            break;
        }
    }
    while let Some(&last) = chunks.last() {
        let place = at(Place::Chunk {
            chunk: chunks.len().saturating_sub(1),
            tick: last.first_tick,
        });
        if let Some(tick) = last_tick_of(source, last, limits).map_err(place)? {
            return Ok((chunks, tick));
        }
        // It was cut before its first record.
        chunks.pop();
    }
    Ok((chunks, 0))
}

/// The chunk at `offset`, by the headers of its blocks, and whether all of it is there. None if no chunk starts there.
fn find_chunk<R: Read + Seek>(
    source: &mut R,
    offset: u64,
    end: u64,
) -> Result<Option<(ChunkEntry, bool)>, StreamError> {
    let mut at = offset.saturating_add(CHUNK_HEADER_BYTES as u64);
    if at > end {
        return Ok(None);
    }
    let mut header = [0; CHUNK_HEADER_BYTES];
    read_at(source, offset, &mut header)?;
    let first_tick = match read_chunk_header(header) {
        Ok(first_tick) => first_tick,
        // The start of an index.
        Err(StreamError::Magic) => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut part = Part::Header;
    let mut blocks = MAX_BLOCKS;
    while part != Part::End {
        // The header takes at most 14 bytes, and the first three of a block tell how long it is.
        let mut start = [0u8; MAX_U32_BYTES];
        let wanted = match part {
            Part::Header => start.len(),
            _ => 3,
        };
        let there = usize::try_from(end.saturating_sub(at)).unwrap_or(usize::MAX);
        if there < wanted || blocks == 0 {
            break;
        }
        blocks = blocks.saturating_sub(1);
        let start = start.get_mut(..wanted).unwrap_or_default();
        read_at(source, at, start)?;
        // Damage ends the chunk as a cut does. Who reads it comes to it and tells.
        let (Ok(length), Ok(following)) = (part.length(start), part.following(start)) else {
            break;
        };
        let next = at.saturating_add(length as u64);
        if next > end {
            break;
        }
        at = next;
        part = following;
    }
    let whole = part == Part::End;
    let stop = if whole { at } else { end };
    let bytes = u32::try_from(stop.saturating_sub(offset)).unwrap_or(u32::MAX);
    let entry = ChunkEntry {
        first_tick,
        offset,
        bytes,
    };
    Ok(Some((entry, whole)))
}

/// The newest tick in a chunk that may be cut short, up to the first damage in it. None if it was cut before its first record.
fn last_tick_of<R: Read + Seek>(
    source: &mut R,
    entry: ChunkEntry,
    limits: &FrameLimits,
) -> Result<Option<u32>, StreamError> {
    let bounds = Bounds {
        first: true,
        newest: u32::MAX,
        cut: true,
    };
    let mut open = Open::<()>::new(source, entry, bounds)?;
    let mut newest = None;
    // The chunk unpacks to no more than its limit, so this ends. A source that blocks cannot be recovered from.
    loop {
        let mut budget = Budget {
            records: usize::MAX,
            room: Room::endless(),
            reads: usize::MAX,
        };
        let tick = match open.read(source, &mut budget, limits) {
            Ok(Found::Record(record)) => open.tick_of(record, limits),
            Ok(Found::End) => return Ok(newest),
            Ok(Found::Pending) => return Err(StreamError::Io(ErrorKind::WouldBlock)),
            // Within the header of the frame there is nothing to save yet.
            Err(StreamError::Truncated) if newest.is_none() => return Ok(None),
            Err(error) => Err(error),
        };
        match tick {
            Ok(tick) if tick >= newest.unwrap_or(entry.first_tick) => newest = Some(tick),
            Err(error @ StreamError::Io(_)) => return Err(error),
            _ => return Ok(Some(newest.unwrap_or(entry.first_tick))),
        }
    }
}
