//! How much room a log has left. The packer holds back what it was given until it has enough for a block, so what is written so far
//! says little about how long the file will be: the cap counts the most that can still come, and the end of the log besides.

use super::index::NUMBER_BYTES;
use super::{CHUNK_HEADER_BYTES, INDEX_TAIL_BYTES, MAX_CHUNKS, TRAILER_TAIL_BYTES};

/// Most bytes of the record that ends a chunk.
pub const CLOSING_BYTES: u64 = 32;

pub struct Cap {
    limit: u64,
    trailer: u64,
    /// The length of the file when the packer last held nothing.
    settled: u64,
    /// What the packer was given since.
    held: u64,
    chunks: u64,
}

/// Most bytes that Zstandard makes of `held` bytes, with the header and the end of its frame. It puts at most three bytes before
/// each block of 128 KiB and stores what does not pack.
fn most(held: u64) -> u64 {
    match held {
        0 => 0,
        _ => held.saturating_add(held / 256).saturating_add(128),
    }
}

impl Cap {
    /// For a file of `written` bytes that may grow to `limit`, with room kept for a trailer of `trailer` bytes. None if it does not
    /// even hold an end.
    pub fn new(limit: u64, trailer: u64, written: u64) -> Option<Self> {
        let cap = Self {
            limit,
            trailer: trailer.saturating_add(TRAILER_TAIL_BYTES as u64),
            settled: written,
            held: 0,
            chunks: 0,
        };
        (cap.longest(0, 0, 0) <= limit).then_some(cap)
    }

    /// The most that the file can come to after `record` more bytes in the chunk that is open, or in a new one.
    fn longest(&self, head: u64, record: u64, chunks: u64) -> u64 {
        let numbers = chunks.saturating_mul(2).saturating_add(2);
        self.settled
            .saturating_add(head)
            .saturating_add(most(self.held.saturating_add(record)))
            .saturating_add(numbers.saturating_mul(NUMBER_BYTES as u64))
            .saturating_add(INDEX_TAIL_BYTES as u64)
            .saturating_add(self.trailer)
    }

    /// Whether a record fits, and after it what ends the chunk and the log.
    pub fn admits(&self, record: u64) -> bool {
        let closing = most(CLOSING_BYTES);
        self.longest(0, record, self.chunks).saturating_add(closing) <= self.limit
    }

    /// Whether a new chunk fits that starts with a record. Nothing may be held.
    pub fn admits_chunk(&self, record: u64) -> bool {
        let chunks = self.chunks.saturating_add(1);
        let closing = most(CLOSING_BYTES);
        let longest = self.longest(CHUNK_HEADER_BYTES as u64, record, chunks);
        chunks <= MAX_CHUNKS as u64 && longest.saturating_add(closing) <= self.limit
    }

    /// The header of a new chunk was written.
    pub fn open_chunk(&mut self) {
        self.chunks = self.chunks.saturating_add(1);
        self.settled = self.settled.saturating_add(CHUNK_HEADER_BYTES as u64);
    }

    /// The packer was given a record.
    pub fn hold(&mut self, record: u64) {
        self.held = self.held.saturating_add(record);
    }

    pub const fn holds(&self) -> bool {
        self.held > 0
    }

    /// The packer holds nothing any more, and the file has `written` bytes.
    pub fn settle(&mut self, written: u64) {
        self.settled = written;
        self.held = 0;
    }

    #[cfg(kani)]
    pub fn any() -> Self {
        Self {
            limit: kani::any(),
            trailer: kani::any(),
            settled: kani::any(),
            held: kani::any(),
            chunks: kani::any(),
        }
    }

    /// Whether the log can be ended within its limit from here.
    #[cfg(kani)]
    pub fn holds_its_bounds(&self, open: bool, most_limit: u64) -> bool {
        let closing = if open { most(CLOSING_BYTES) } else { 0 };
        self.longest(0, 0, self.chunks).saturating_add(closing) <= self.limit
            && self.limit <= most_limit
            && self.chunks <= MAX_CHUNKS as u64
            && (open || !self.holds())
    }

    /// The most that the output can have been given once the packer holds nothing.
    #[cfg(kani)]
    pub fn most_written(&self) -> u64 {
        self.settled.saturating_add(most(self.held))
    }

    #[cfg(kani)]
    pub fn chunks(&self) -> u64 {
        self.chunks
    }
}
