//! One Zstandard frame, unpacked a block at a time. What it may cost is bounded before any of it is unpacked.

use ruzstd::decoding::{BlockDecodingStrategy, FrameDecoder};

use crate::StreamError;

/// Most bytes unpacked in one call of the live subscriber or of the log reader. A page does nothing else meanwhile.
pub const MAX_UNPACKED_PER_CALL: usize = 256 * 1024;
/// The largest window that a frame may ask for, however large what it unpacks to may be.
pub const MAX_WINDOW_BYTES: usize = 8 * 1024 * 1024;
/// Most bytes of a block, packed or not.
pub const MAX_BLOCK_BYTES: usize = 128 * 1024;
/// Most blocks of a frame: far more than a writer makes that flushes after each record.
pub const MAX_BLOCKS: usize = 1 << 21;
/// A block that comes to less than this counts as so much. Packers make many such, and a call may take several of them.
const SMALL_BLOCK_BYTES: usize = 16 * 1024;

/// What a Zstandard frame starts with.
pub const MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
/// The end of a frame that has lost its own: an empty last block.
pub const EMPTY_LAST_BLOCK: [u8; 3] = [1, 0, 0];

/// What of a frame comes next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Header,
    Block,
    End,
}

impl Part {
    /// How many bytes this part has, as far as its first ones tell: with fewer than that many, ask again when they are there.
    pub fn length(self, start: &[u8]) -> Result<usize, StreamError> {
        match self {
            Self::Header => header_length(start),
            Self::Block => Ok(block(start)?.map_or(3, |(length, _)| length)),
            Self::End => Ok(0),
        }
    }

    /// What follows this part, all of which is in `bytes`.
    pub fn following(self, bytes: &[u8]) -> Result<Self, StreamError> {
        match self {
            Self::Header => Ok(Self::Block),
            Self::Block => match block(bytes)? {
                Some((_, false)) => Ok(Self::Block),
                Some((_, true)) | None => Ok(Self::End),
            },
            Self::End => Ok(Self::End),
        }
    }
}

fn header_length(start: &[u8]) -> Result<usize, StreamError> {
    let Some((magic, [descriptor, ..])) = start.split_first_chunk::<4>() else {
        return Ok(5);
    };
    // The low bits stand for a checksum and a dictionary. No writer of these frames asks for them, and what cannot be checked is
    // not accepted.
    if *magic != MAGIC || descriptor & 0x1F != 0 {
        return Err(StreamError::Unpacking);
    }
    let single_segment = descriptor & 0x20 != 0;
    let size_bytes: usize = match descriptor >> 6 {
        0 => usize::from(single_segment),
        1 => 2,
        2 => 4,
        _ => 8,
    };
    Ok(size_bytes
        .saturating_add(5)
        .saturating_add(usize::from(!single_segment)))
}

/// The length of a block with its header, and whether it is the last.
fn block(start: &[u8]) -> Result<Option<(usize, bool)>, StreamError> {
    let Some(&[low, middle, high]) = start.first_chunk::<3>() else {
        return Ok(None);
    };
    let header = u32::from_le_bytes([low, middle, high, 0]);
    let size = (header >> 3) as usize;
    let body = match (header >> 1) & 3 {
        _ if size > MAX_BLOCK_BYTES => return Err(StreamError::Unpacking),
        // No packer makes an empty block but at the end. A file that ends in zeros would be full of them.
        _ if size == 0 && header & 1 == 0 => return Err(StreamError::Unpacking),
        0 | 2 => size,
        1 => 1,
        _ => return Err(StreamError::Unpacking),
    };
    Ok(Some((body.saturating_add(3), header & 1 != 0)))
}

/// What one call may still unpack.
pub(crate) struct Room(usize);

impl Room {
    pub const fn of(bytes: usize) -> Self {
        Self(bytes)
    }

    pub const fn of_a_call() -> Self {
        Self(MAX_UNPACKED_PER_CALL)
    }

    #[cfg(feature = "log")]
    pub const fn endless() -> Self {
        Self(usize::MAX)
    }

    /// Whether the next block fits, however much it comes to.
    pub const fn holds_a_block(&self) -> bool {
        self.0 >= MAX_BLOCK_BYTES
    }
}

/// Unpacks the parts of a frame as they come.
pub(crate) struct Unpacker {
    decoder: FrameDecoder,
    part: Part,
    unpacked: usize,
    limit: usize,
}

impl Unpacker {
    /// For a frame that may unpack to at most `limit` bytes. Its window is capped by that as well.
    pub fn new(limit: usize) -> Self {
        let window = limit.min(MAX_WINDOW_BYTES).next_power_of_two();
        let mut decoder = FrameDecoder::new();
        decoder.set_max_window_size(window as u64);
        Self {
            decoder,
            part: Part::Header,
            unpacked: 0,
            limit,
        }
    }

    pub const fn part(&self) -> Part {
        self.part
    }

    /// Unpacks the next part, which is `bytes` and nothing else, and appends what is ready to `out`.
    pub fn take(
        &mut self,
        bytes: &[u8],
        room: &mut Room,
        out: &mut Vec<u8>,
    ) -> Result<(), StreamError> {
        let following = self.part.following(bytes)?;
        match self.part {
            Part::Header => self
                .decoder
                .reset(bytes)
                .map_err(|_| StreamError::Unpacking)?,
            Part::Block => {
                let size = self.take_block(bytes);
                room.0 = room.0.saturating_sub(size.unwrap_or(MAX_BLOCK_BYTES));
                size?;
            }
            Part::End => return Err(StreamError::Trailing),
        }
        self.part = following;
        self.collect(out)
    }

    /// Unpacks one block; what it counts as. The decoder does not tell how much a block came to. But when asked for some bytes it
    /// wants a second block, which is not there, if and only if the first one came to less.
    fn take_block(&mut self, bytes: &[u8]) -> Result<usize, StreamError> {
        let before = self.decoder.blocks_decoded();
        if before >= MAX_BLOCKS {
            return Err(StreamError::TooLarge("the number of blocks"));
        }
        let enough = BlockDecodingStrategy::UptoBytes(SMALL_BLOCK_BYTES);
        let wants_more = self.decoder.decode_blocks(bytes, enough).is_err();
        if self.decoder.blocks_decoded() != before.saturating_add(1) {
            return Err(StreamError::Unpacking);
        }
        Ok(if wants_more {
            SMALL_BLOCK_BYTES
        } else {
            MAX_BLOCK_BYTES
        })
    }

    fn collect(&mut self, out: &mut Vec<u8>) -> Result<(), StreamError> {
        let ready = self.decoder.can_collect();
        self.unpacked = self.unpacked.saturating_add(ready);
        if self.unpacked > self.limit {
            return Err(StreamError::TooLarge("what a frame unpacks to"));
        }
        match self.decoder.collect_to_writer(out) {
            Ok(_) => Ok(()),
            Err(_) => Err(StreamError::Unpacking),
        }
    }
}

/// A frame in memory that is unpacked in several calls.
pub(crate) struct Unpacking {
    packed: Vec<u8>,
    at: usize,
    unpacker: Unpacker,
    pub unpacked: Vec<u8>,
}

impl Unpacking {
    pub fn new(packed: Vec<u8>, limit: usize) -> Self {
        Self {
            packed,
            at: 0,
            unpacker: Unpacker::new(limit),
            unpacked: Vec::new(),
        }
    }

    /// Unpacks at most [`MAX_UNPACKED_PER_CALL`] bytes; whether the frame is at its end.
    pub fn proceed(&mut self) -> Result<bool, StreamError> {
        let mut room = Room::of_a_call();
        while room.holds_a_block() && self.unpacker.part() != Part::End {
            let left = self.packed.get(self.at..).unwrap_or_default();
            let taken = step(&mut self.unpacker, left, &mut room, &mut self.unpacked)?;
            self.at = self.at.saturating_add(taken);
        }
        let done = self.unpacker.part() == Part::End;
        if done && self.at != self.packed.len() {
            return Err(StreamError::Trailing);
        }
        Ok(done)
    }
}

/// Unpacks a whole frame, after which nothing may follow.
pub(crate) fn unpack(
    mut packed: &[u8],
    limit: usize,
    out: &mut Vec<u8>,
) -> Result<(), StreamError> {
    let mut unpacker = Unpacker::new(limit);
    let mut room = Room::endless();
    while unpacker.part() != Part::End {
        let taken = step(&mut unpacker, packed, &mut room, out)?;
        packed = packed.get(taken..).unwrap_or_default();
    }
    if packed.is_empty() {
        Ok(())
    } else {
        Err(StreamError::Trailing)
    }
}

/// Unpacks the part at the front of `packed`; how long it was.
fn step(
    unpacker: &mut Unpacker,
    packed: &[u8],
    room: &mut Room,
    out: &mut Vec<u8>,
) -> Result<usize, StreamError> {
    let length = unpacker.part().length(packed)?;
    let part = packed.get(..length).ok_or(StreamError::Truncated)?;
    unpacker.take(part, room, out)?;
    Ok(length)
}
