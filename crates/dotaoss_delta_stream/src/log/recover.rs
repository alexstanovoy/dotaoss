//! Finds the chunks of a log that was never finished, which has no index to say where they are. Its end may be missing, and no more
//! than that: whatever else cannot be read is damage. That costs the chunk in which it is, and whoever reads the log is told.

use std::io::{Read, Seek};

use super::reader::{first_tick_of, newest_tick_of, read_at};
use super::{
    CHUNK_HEADER_BYTES, CHUNK_MAGIC, ChunkEntry, INDEX_MAGIC, MAX_CHUNK_BYTES, MAX_CHUNKS,
    MAX_TRAILER_BYTES, TRAILER_TAIL_BYTES, index, read_chunk_header,
};
use crate::StreamError;
use crate::frame::FrameLimits;
use crate::unpack::{self, MAX_BLOCKS, Part, Room};

/// Bytes that are read at once.
const PIECE_BYTES: usize = 8 * 1024;

/// The bytes that every chunk starts with; those of its first tick are left open.
const START: [Option<u8>; START_BYTES] = {
    let [a, b, c, d] = CHUNK_MAGIC;
    let [e, f, g, h] = unpack::MAGIC;
    let zero = Some(0);
    [
        Some(a),
        Some(b),
        Some(c),
        Some(d),
        None,
        None,
        None,
        None,
        zero,
        zero,
        zero,
        zero,
        Some(e),
        Some(f),
        Some(g),
        Some(h),
    ]
};
const START_BYTES: usize = CHUNK_HEADER_BYTES + 4;
/// So many of its twelve known bytes make the start of a chunk, if a damaged one.
const ENOUGH_KNOWN_BYTES: usize = 8;

pub(super) struct Recovered {
    pub chunks: Vec<ChunkEntry>,
    pub last_tick: u32,
    /// Whether the last chunk was being written, so that it may end anywhere.
    pub cut: bool,
}

/// The chunks between `start` and `end`. Of their contents it unpacks no more than those of two chunks and a few first blocks.
pub(super) fn recover<R: Read + Seek>(
    source: &mut R,
    start: u64,
    end: u64,
    limits: &FrameLimits,
) -> Result<Recovered, StreamError> {
    let Found {
        mut chunks,
        cut,
        rest,
    } = find_chunks(source, start, end)?;
    check_ticks(source, &mut chunks)?;
    let mut chunks = in_order(&chunks);
    let mut cut = cut.is_some() && chunks.last().map(|last| last.offset) == cut;
    let last_tick = loop {
        let Some(&last) = chunks.last() else {
            break 0;
        };
        match newest_tick_of(source, last, limits)? {
            Some(tick) => break tick,
            // It was cut before its first record. No other chunk may be without one.
            None if cut => {
                chunks.pop();
                cut = false;
            }
            None => break last.first_tick,
        }
    };
    if let Some(rest) = rest
        && !is_end_of_writing(source, rest, end, &chunks, last_tick)?
    {
        // A reader takes what follows the end of a chunk for an error, once it has read the chunk.
        let whole = chunks.pop().unwrap_or(entry(0, rest, end));
        chunks.push(entry(whole.first_tick, whole.offset, end));
    }
    Ok(Recovered {
        chunks,
        last_tick,
        cut,
    })
}

/// A chunk, if only by its place.
struct Chunk {
    entry: ChunkEntry,
    /// Whether its header and its first record name the same tick, or only that of the record can be right.
    sure: bool,
}

impl Chunk {
    fn new(first_tick: u32, offset: u64, stop: u64) -> Self {
        Self {
            entry: entry(first_tick, offset, stop),
            sure: false,
        }
    }
}

struct Found {
    chunks: Vec<Chunk>,
    /// Where the last chunk starts, if it does not end.
    cut: Option<u64>,
    /// Where bytes start that belong to no chunk.
    rest: Option<u64>,
}

/// Goes from chunk to chunk. Where one does not end, or none starts, it searches for the next.
fn find_chunks<R: Read + Seek>(source: &mut R, start: u64, end: u64) -> Result<Found, StreamError> {
    let mut search = Search {
        source,
        end,
        piece: Vec::new(),
        piece_at: start,
    };
    let mut chunks: Vec<Chunk> = Vec::new();
    let (mut offset, mut cut) = (start, None);
    // Chunks that end share no block, but those that do not might all lead through the same ones.
    let (mut spare_blocks, mut seen) = (MAX_BLOCKS, 0);
    while offset < end && spare_blocks > 0 && chunks.len() < MAX_CHUNKS {
        let front = &search.bytes(offset, START_BYTES)?.to_vec();
        let last = chunks.last().map(|last| last.entry);
        let before = last.map_or(0, |last| last.first_tick);
        if known_bytes(front) < ENOUGH_KNOWN_BYTES {
            if is_cut_end(&mut search, offset, &chunks, before)? {
                break;
            }
            // Nothing starts here, so this is not the end of the chunk before. The next one may even start in front of it.
            let from = last.map_or(offset, |last| last.offset);
            let Some(next) = search.next_chunk(from.saturating_add(1), before)? else {
                break;
            };
            chunks.pop_if(|_| last.is_some());
            chunks.push(Chunk::new(before, from, next));
            spare_blocks = spare_blocks.saturating_sub(std::mem::take(&mut seen));
            offset = next;
            continue;
        }
        let header = front.first_chunk().copied().map(read_chunk_header);
        let good = header.is_some_and(|header| header.is_ok());
        let mut next = None;
        if good {
            let first_block = offset.saturating_add(CHUNK_HEADER_BYTES as u64);
            (next, seen) = search.end_of_frame(first_block)?;
        }
        if next.is_none() {
            spare_blocks = spare_blocks.saturating_sub(std::mem::take(&mut seen));
            next = search.next_chunk(offset.saturating_add(1), before)?;
            cut = (good && next.is_none()).then_some(offset);
        }
        let stop = next.unwrap_or(end);
        chunks.push(Chunk::new(first_tick(front), offset, stop));
        offset = stop;
    }
    Ok(Found {
        chunks,
        cut,
        rest: (offset < end).then_some(offset),
    })
}

/// Looks at a log from front to back.
struct Search<'a, R> {
    source: &'a mut R,
    end: u64,
    /// What was read last, and where it stands.
    piece: Vec<u8>,
    piece_at: u64,
}

impl<R: Read + Seek> Search<'_, R> {
    /// `count` bytes from `at` on, or as many as there are. More than that is read at once, for the headers of small blocks stand
    /// close together.
    fn bytes(&mut self, at: u64, count: usize) -> Result<&[u8], StreamError> {
        let left = usize::try_from(self.end.saturating_sub(at)).unwrap_or(usize::MAX);
        let count = count.min(left);
        if self.read_already(at).len() < count {
            self.piece.resize(left.min(PIECE_BYTES), 0);
            read_at(self.source, at, &mut self.piece)?;
            self.piece_at = at;
        }
        Ok(self.read_already(at).get(..count).unwrap_or_default())
    }

    /// The bytes from `at` on that need no reading.
    fn read_already(&self, at: u64) -> &[u8] {
        let from = at.checked_sub(self.piece_at);
        let from = from.and_then(|from| usize::try_from(from).ok());
        let bytes = from.and_then(|from| self.piece.get(from..));
        bytes.unwrap_or_default()
    }

    /// Where the Zstandard frame at `from` ends, by the headers of its blocks, and how many they are. None if it does not end here.
    fn end_of_frame(&mut self, from: u64) -> Result<(Option<u64>, usize), StreamError> {
        let (mut at, mut part) = (from, Part::Header);
        for seen in 0..MAX_BLOCKS {
            // The first bytes of a part tell how long it is.
            let wanted = match part {
                Part::Header => 5,
                Part::Block => 3,
                Part::End => return Ok((Some(at), seen)),
            };
            let front = self.bytes(at, wanted)?;
            let (Ok(length), Ok(following)) = (part.length(front), part.following(front)) else {
                return Ok((None, seen));
            };
            let next = at.saturating_add(length as u64);
            if front.len() < wanted || next > self.end {
                return Ok((None, seen));
            }
            (at, part) = (next, following);
        }
        Ok((None, MAX_BLOCKS))
    }

    /// Where the next chunk starts from `from` on, one that is no earlier than the tick `before`.
    fn next_chunk(&mut self, from: u64, before: u32) -> Result<Option<u64>, StreamError> {
        let mut at = from;
        while self.bytes(at, START_BYTES)?.len() == START_BYTES {
            for front in self.read_already(at).windows(START_BYTES) {
                if front.starts_with(&CHUNK_MAGIC) && is_start(front) && first_tick(front) >= before
                {
                    return Ok(Some(at));
                }
                at = at.saturating_add(1);
            }
        }
        Ok(None)
    }
}

/// How many bytes are those with which a chunk starts.
fn known_bytes(front: &[u8]) -> usize {
    let known = front.iter().zip(START);
    known
        .filter(|(byte, known)| Some(**byte) == *known)
        .fold(0usize, |count, _| count.saturating_add(1))
}

/// Whether a chunk may start with these bytes, as far as they go.
fn is_start(front: &[u8]) -> bool {
    let mut known = front.iter().zip(START);
    known.all(|(byte, known)| known.is_none_or(|known| known == *byte))
}

/// The first tick of a chunk as its header names it.
fn first_tick(front: &[u8]) -> u32 {
    let tick = front.get(4..).and_then(<[u8]>::first_chunk);
    tick.map_or(0, |tick| u32::from_le_bytes(*tick))
}

fn entry(first_tick: u32, offset: u64, stop: u64) -> ChunkEntry {
    ChunkEntry {
        first_tick,
        offset,
        bytes: u32::try_from(stop.saturating_sub(offset)).unwrap_or(u32::MAX),
    }
}

/// Nothing protects the tick in the header of a chunk, but its first record has it too, and that is covered by a hash. So where the
/// chunks are not equally far apart, as they are in most logs, the record is asked. Of all the chunks together that may unpack as
/// much as one chunk does.
fn check_ticks<R: Read + Seek>(source: &mut R, chunks: &mut [Chunk]) -> Result<(), StreamError> {
    let mut room = Room::of(MAX_CHUNK_BYTES);
    let mut before = None;
    for nth in 0..chunks.len() {
        let after = chunks.get(nth.saturating_add(1));
        let after = after.map(|chunk| chunk.entry.first_tick);
        let Some(Chunk { entry, sure }) = chunks.get_mut(nth) else {
            break;
        };
        let tick = entry.first_tick;
        let way = before.and_then(|before| tick.checked_sub(before));
        let regular = way.is_some() && way == after.and_then(|after| after.checked_sub(tick));
        if !regular
            && room.holds_a_block()
            && let Some(told) = first_tick_of(source, *entry, &mut room)?
        {
            let fits = before <= Some(told) && after.is_none_or(|after| told <= after);
            if told == tick || fits {
                *sure = true;
                entry.first_tick = told;
            }
        }
        before = Some(entry.first_tick);
    }
    Ok(())
}

/// The chunks in the order of their ticks, in which alone a tick can be sought. One that has none of its own to stand there counts
/// as damage at the end of the chunk before it.
fn in_order(found: &[Chunk]) -> Vec<ChunkEntry> {
    let mut chunks: Vec<ChunkEntry> = Vec::with_capacity(found.len());
    let after = found.iter().skip(1).map(Some).chain([None]);
    for (Chunk { entry, sure }, after) in found.iter().zip(after) {
        let after = after.map_or(u32::MAX, |after| after.entry.first_tick);
        let late = !sure && after < entry.first_tick;
        match chunks.last_mut() {
            Some(last) if late || entry.first_tick < last.first_tick => {
                last.bytes = last.bytes.saturating_add(entry.bytes);
            }
            Some(_) => chunks.push(*entry),
            None => chunks.push(ChunkEntry {
                first_tick: if late { after } else { entry.first_tick },
                ..*entry
            }),
        }
    }
    chunks
}

/// Whether bytes at `offset` behind the last whole chunk are a cut next-chunk header or a cut index/trailer.
/// Checking this before scanning backwards avoids matching chunk-like bytes inside the last whole chunk's payload,
/// and streaming entry-by-entry stops at the first differing byte without allocating the whole table.
fn is_cut_end<R: Read + Seek>(
    search: &mut Search<'_, R>,
    offset: u64,
    chunks: &[Chunk],
    before: u32,
) -> Result<bool, StreamError> {
    let left = usize::try_from(search.end.saturating_sub(offset)).unwrap_or(usize::MAX);
    if left < CHUNK_HEADER_BYTES && is_start(search.bytes(offset, left)?) {
        return Ok(true);
    }
    if chunks.is_empty() {
        return Ok(false);
    }
    let index_tail_bytes = 4usize.saturating_add(INDEX_MAGIC.len());
    let max_tail = index::NUMBER_BYTES
        .saturating_add(index_tail_bytes)
        .saturating_add(MAX_TRAILER_BYTES)
        .saturating_add(TRAILER_TAIL_BYTES);
    let max_entries =
        index::NUMBER_BYTES.saturating_mul(chunks.len().saturating_mul(2).saturating_add(1));
    if left > max_entries.saturating_add(max_tail) {
        return Ok(false);
    }
    let mut at = offset;
    let mut encoded = Vec::with_capacity(index::NUMBER_BYTES.saturating_mul(2));
    crate::varint::write_u64(&mut encoded, chunks.len() as u64);
    let Some(matched) = match_prefix(search, &mut at, &encoded)? else {
        return Ok(true);
    };
    if !matched {
        return Ok(false);
    }
    let mut prev = 0u32;
    for chunk in chunks {
        encoded.clear();
        let entry = chunk.entry;
        crate::varint::write_u32(&mut encoded, entry.first_tick.saturating_sub(prev));
        crate::varint::write_u32(&mut encoded, entry.bytes);
        prev = entry.first_tick;
        let Some(matched) = match_prefix(search, &mut at, &encoded)? else {
            return Ok(true);
        };
        if !matched {
            return Ok(false);
        }
    }
    let rest_len = usize::try_from(search.end.saturating_sub(at)).unwrap_or(usize::MAX);
    let want = rest_len.min(index::NUMBER_BYTES.saturating_add(index_tail_bytes));
    let rest = search.bytes(at, want)?.to_vec();
    let mut reader = crate::varint::Reader::new(&rest);
    let Ok(last_tick) = reader.u32() else {
        return Ok(rest.len() < index::NUMBER_BYTES && rest.iter().all(|byte| byte & 0x80 != 0));
    };
    if last_tick < before {
        return Ok(false);
    }
    let after = reader.rest();
    let prefix_len = usize::try_from(at.saturating_sub(offset)).unwrap_or(usize::MAX);
    let body_len = prefix_len.saturating_add(rest.len().saturating_sub(after.len()));
    let Ok(length) = u32::try_from(body_len) else {
        return Ok(false);
    };
    let mut tail = Vec::with_capacity(index_tail_bytes);
    tail.extend_from_slice(&length.to_le_bytes());
    tail.extend_from_slice(&INDEX_MAGIC);
    if after.len() < tail.len() {
        return Ok(tail.starts_with(after));
    }
    let trailer = left.saturating_sub(body_len.saturating_add(tail.len()));
    Ok(after.starts_with(&tail) && trailer < MAX_TRAILER_BYTES.saturating_add(TRAILER_TAIL_BYTES))
}

/// Compares `expected` against the bytes at `*at`, advancing `*at` on a full match.
/// Returns `Ok(None)` when EOF ends mid-prefix with all remaining bytes matching.
fn match_prefix<R: Read + Seek>(
    search: &mut Search<'_, R>,
    at: &mut u64,
    expected: &[u8],
) -> Result<Option<bool>, StreamError> {
    let found = search.bytes(*at, expected.len())?;
    if found.len() < expected.len() {
        return Ok(if expected.starts_with(found) {
            None
        } else {
            Some(false)
        });
    }
    if found != expected {
        return Ok(Some(false));
    }
    *at = at.saturating_add(expected.len() as u64);
    Ok(Some(true))
}

/// Whether a writer that was stopped leaves this behind its last whole chunk: the start of the header of the next one, or that of
/// the index, behind which a part of the trailer may stand.
fn is_end_of_writing<R: Read + Seek>(
    source: &mut R,
    rest: u64,
    end: u64,
    chunks: &[ChunkEntry],
    last_tick: u32,
) -> Result<bool, StreamError> {
    let index = index::encode(chunks, last_tick)?;
    let left = usize::try_from(end.saturating_sub(rest)).unwrap_or(usize::MAX);
    let mut found = vec![0; left.min(index.len())];
    read_at(source, rest, &mut found)?;
    let trailer = left.saturating_sub(found.len());
    let is_header = left < CHUNK_HEADER_BYTES && is_start(&found);
    let is_index =
        index.starts_with(&found) && trailer < MAX_TRAILER_BYTES.saturating_add(TRAILER_TAIL_BYTES);
    Ok(is_header || is_index)
}
