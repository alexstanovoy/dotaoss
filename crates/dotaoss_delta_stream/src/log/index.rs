//! Where the chunks of a log are. It holds their lengths alone: each begins where the one before ends, so that no two can share a
//! byte, and together they must fill the space between the header and the index.

use super::{CHUNK_HEADER_BYTES, INDEX_MAGIC, MAX_CHUNKS};
use crate::StreamError;
use crate::varint::{Reader, write_u32, write_u64};

/// Most bytes of an index without its tail.
pub(super) const MAX_INDEX_BYTES: usize = NUMBER_BYTES * (2 + 2 * MAX_CHUNKS);
/// Most bytes of each of its numbers.
pub(super) const NUMBER_BYTES: usize = crate::varint::MAX_U32_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChunkEntry {
    pub first_tick: u32,
    /// Where its header starts in the file.
    pub offset: u64,
    /// How long it is, with its header.
    pub bytes: u32,
}

/// The index with its tail.
pub(super) fn encode(chunks: &[ChunkEntry], last_tick: u32) -> Result<Vec<u8>, StreamError> {
    let mut out = Vec::new();
    write_u64(&mut out, chunks.len() as u64);
    let mut before = 0;
    for chunk in chunks {
        write_u32(&mut out, chunk.first_tick.saturating_sub(before));
        write_u32(&mut out, chunk.bytes);
        before = chunk.first_tick;
    }
    write_u32(&mut out, last_tick);
    let length = u32::try_from(out.len()).map_err(|_| StreamError::TooLarge("the index"))?;
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&INDEX_MAGIC);
    Ok(out)
}

/// The chunks between `start` and `end`, and the last tick of the log. `body` is the index without its tail.
pub(super) fn decode(
    body: &[u8],
    start: u64,
    end: u64,
) -> Result<(Vec<ChunkEntry>, u32), StreamError> {
    let mut reader = Reader::new(body);
    let count = reader.length(MAX_CHUNKS, "the number of chunks")?;
    let mut chunks = Vec::with_capacity(count);
    let (mut offset, mut tick) = (start, 0u32);
    for _ in 0..count {
        tick = tick
            .checked_add(reader.u32()?)
            .ok_or(StreamError::OutOfRange)?;
        let bytes = reader.u32()?;
        if bytes as usize <= CHUNK_HEADER_BYTES {
            return Err(StreamError::OutOfRange);
        }
        chunks.push(ChunkEntry {
            first_tick: tick,
            offset,
            bytes,
        });
        offset = offset
            .checked_add(u64::from(bytes))
            .filter(|next| *next <= end)
            .ok_or(StreamError::Gap)?;
    }
    let last_tick = reader.u32()?;
    reader.end()?;
    if offset != end {
        return Err(StreamError::Gap);
    }
    // What a chunk holds is held against this when it is read. Without a chunk there is no tick at all.
    if last_tick < tick || (chunks.is_empty() && last_tick != 0) {
        return Err(StreamError::OutOfRange);
    }
    Ok((chunks, last_tick))
}
