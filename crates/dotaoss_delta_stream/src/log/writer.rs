use std::io::{self, Write};
use std::sync::Arc;

use zstd::stream::write::Encoder;

use super::cap::Cap;
use super::{
    CHUNK_TICKS, ChunkEntry, FULL_CHUNK_BYTES, INDEX_MAGIC, MAX_CHUNK_BYTES, MAX_LOG_BYTES,
    MAX_STATE_BYTES, MAX_TRAILER_BYTES, MAX_USER_HEADER_BYTES, ORIGIN, Sum, TRAILER_MAGIC, Trailer,
    chunk_header, header, index,
};
use crate::StreamError;
use crate::chain::{Mark, Steps};
use crate::codec::Codec;
use crate::frame::{Frame, FrameLimits, Sideband};
use crate::varint::write_u64;

/// The window of a chunk, as a power of two: 2 MiB, more than most chunks unpack to.
const WINDOW_LOG: u32 = 21;

#[derive(Clone, Copy, Debug)]
pub struct LogConfig {
    pub limits: FrameLimits,
    pub chunk_ticks: u32,
    /// The level of Zstandard.
    pub level: i32,
    /// The file never grows past this.
    pub max_file_bytes: u64,
    /// The room for the trailer that [`LogWriter::finish`] may be given.
    pub trailer_reserve: u32,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            limits: FrameLimits::default(),
            chunk_ticks: CHUNK_TICKS,
            level: 3,
            max_file_bytes: MAX_LOG_BYTES,
            trailer_reserve: 0,
        }
    }
}

/// What became of what was given to the writer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Written {
    /// It is in the log, or changes nothing in it.
    Recorded,
    /// It starts a new chunk. Who reads from here on knows nothing of the sidebands before: what they must know of them is to be
    /// written again now.
    StartsChunk,
    /// There is no room for it nor for anything after it. What came before is whole.
    Full,
}

/// A finished log.
#[derive(Clone, Copy, Debug)]
pub struct Finished<W> {
    pub output: W,
    /// How long it is.
    pub bytes: u64,
    /// Whether the end of what was given is missing, for want of room.
    pub truncated: bool,
    /// Whether the trailer was left out, because it is larger than what was kept for it.
    pub trailer_left_out: bool,
}

/// Counts what goes to the output.
struct Counted<W> {
    output: W,
    bytes: u64,
}

impl<W: Write> Write for Counted<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let written = self.output.write(bytes)?;
        self.bytes = self.bytes.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

/// Where the next bytes go.
enum Sink<W: Write> {
    /// Between two chunks.
    Plain(Counted<W>),
    Chunk(Encoder<'static, Counted<W>>),
    /// Writing failed.
    Lost,
}

struct Open {
    first_tick: u32,
    offset: u64,
    /// What its records come to, not packed.
    unpacked: usize,
    sum: Sum,
}

/// Writes a log. After an error of the output nothing more can be written, which every later call says, and [`LogReader`](super::LogReader) reads what is there.
pub struct LogWriter<C: Codec, W: Write> {
    steps: Steps<C>,
    config: LogConfig,
    sink: Sink<W>,
    cap: Cap,
    chunks: Vec<ChunkEntry>,
    open: Option<Open>,
    /// The newest tick of a state or a sideband.
    tick: u32,
    full: bool,
    record: Vec<u8>,
}

impl<C: Codec, W: Write> LogWriter<C, W> {
    /// Starts a log. Limits that let a state or a step pass [`MAX_STATE_BYTES`] are refused: no reader would take it.
    pub fn new(
        codec: C,
        mut output: W,
        user_header: &[u8],
        config: LogConfig,
    ) -> Result<Self, StreamError> {
        let length = u32::try_from(user_header.len()).unwrap_or(u32::MAX);
        if user_header.len() > MAX_USER_HEADER_BYTES {
            return Err(StreamError::TooLarge("the user header"));
        }
        if config.trailer_reserve as usize > MAX_TRAILER_BYTES {
            return Err(StreamError::TooLarge("the trailer"));
        }
        if config.limits.max_snapshot_bytes > MAX_STATE_BYTES {
            return Err(StreamError::TooLarge("the largest snapshot"));
        }
        if config.limits.max_delta_bytes > MAX_STATE_BYTES {
            return Err(StreamError::TooLarge("the largest step"));
        }
        let fixed = header(length);
        let bytes = (fixed.len() as u64).saturating_add(u64::from(length));
        let limit = config.max_file_bytes.min(MAX_LOG_BYTES);
        let cap = Cap::new(limit, u64::from(config.trailer_reserve), bytes)
            .ok_or(StreamError::TooLarge("an empty log"))?;
        output.write_all(&fixed)?;
        output.write_all(user_header)?;
        Ok(Self {
            steps: Steps::new(codec, ORIGIN, config.limits),
            config,
            sink: Sink::Plain(Counted { output, bytes }),
            cap,
            chunks: Vec::new(),
            open: None,
            tick: 0,
            full: false,
            record: Vec::new(),
        })
    }

    /// Writes the state of a tick, which may be the last one again. If the codec refuses it, everything is as it was before.
    pub fn push(&mut self, tick: u32, state: Arc<C::State>) -> Result<Written, StreamError> {
        self.check_output()?;
        if self.full {
            return Ok(Written::Full);
        }
        self.check_tick(tick)?;
        let before = self.steps.mark();
        let due = self.open.as_ref().is_none_or(|open| {
            tick.saturating_sub(open.first_tick) >= self.config.chunk_ticks
                || open.unpacked >= FULL_CHUNK_BYTES
        });
        let mut frame = if due {
            self.steps.whole(tick, state)?
        } else {
            match self.steps.next(tick, state)? {
                Some(frame) => frame,
                None => {
                    self.tick = tick;
                    return Ok(Written::Recorded);
                }
            }
        };
        // A whole state starts a chunk, but for the first one: that stays in the chunk of the sidebands before it.
        let starts = due || (before.is_some() && matches!(frame, Frame::Snapshot(_)));
        if let Some(open) = self.open.as_ref().filter(|_| !starts) {
            open.sum.cover(&mut frame);
        }
        write_record(&mut self.record, &frame);
        self.write(tick, starts, before.as_ref())
    }

    /// Writes something beside the states. `tick` must not be before what was written last.
    pub fn sideband(&mut self, tick: u32, tag: u16, bytes: &[u8]) -> Result<Written, StreamError> {
        self.check_output()?;
        if self.full {
            return Ok(Written::Full);
        }
        self.check_tick(tick)?;
        if bytes.len() > self.config.limits.max_snapshot_bytes {
            return Err(StreamError::TooLarge("a sideband"));
        }
        write_record(
            &mut self.record,
            &Frame::Sideband(Sideband { tick, tag, bytes }),
        );
        let unpacked = self.open.as_ref().map_or(0, |open| open.unpacked);
        if unpacked.saturating_add(self.record.len()) > MAX_CHUNK_BYTES - 64 {
            return Err(StreamError::TooLarge("a chunk"));
        }
        let before = self.steps.mark();
        self.write(tick, self.open.is_none(), before.as_ref())
    }

    /// How many bytes the output was given.
    pub fn bytes(&self) -> u64 {
        match &self.sink {
            Sink::Plain(output) => output.bytes,
            Sink::Chunk(encoder) => encoder.get_ref().bytes,
            Sink::Lost => 0,
        }
    }

    /// Hands everything written so far to the output. What is lost when the process ends is what came after.
    pub fn flush(&mut self) -> Result<(), StreamError> {
        let flushed = match &mut self.sink {
            Sink::Chunk(encoder) if self.cap.holds() => {
                encoder.flush().map(|()| Some(encoder.get_ref().bytes))
            }
            Sink::Chunk(encoder) => encoder.get_mut().flush().map(|()| None),
            Sink::Plain(output) => output.flush().map(|()| None),
            Sink::Lost => return Err(StreamError::Closed),
        };
        match flushed {
            Ok(Some(bytes)) => self.cap.settle(bytes),
            Ok(None) => {}
            Err(error) => return Err(self.lose(error)),
        }
        Ok(())
    }

    /// Ends the log with its index and a trailer.
    pub fn finish(mut self, trailer: Option<&Trailer>) -> Result<Finished<W>, StreamError> {
        let last = self.steps.mark();
        self.close_chunk(last.as_ref())?;
        let Sink::Plain(mut output) = self.sink else {
            return Err(StreamError::Closed);
        };
        let mut end = index::encode(&self.chunks, self.tick);
        let length = u32::try_from(end.len()).map_err(|_| StreamError::TooLarge("the index"))?;
        end.extend_from_slice(&length.to_le_bytes());
        end.extend_from_slice(&INDEX_MAGIC);
        let reserve = self.config.trailer_reserve;
        let length = |trailer: &Trailer| u32::try_from(trailer.bytes.len()).ok();
        let fits = trailer.and_then(|trailer| {
            Some((
                trailer,
                length(trailer).filter(|length| *length <= reserve)?,
            ))
        });
        if let Some((trailer, length)) = fits {
            end.extend_from_slice(&trailer.bytes);
            end.extend_from_slice(&trailer.tag);
            end.extend_from_slice(&length.to_le_bytes());
            end.extend_from_slice(&TRAILER_MAGIC);
        }
        output.write_all(&end)?;
        output.flush()?;
        Ok(Finished {
            output: output.output,
            bytes: output.bytes,
            truncated: self.full,
            trailer_left_out: trailer.is_some() && fits.is_none(),
        })
    }

    const fn check_output(&self) -> Result<(), StreamError> {
        match self.sink {
            Sink::Lost => Err(StreamError::Closed),
            _ => Ok(()),
        }
    }

    fn check_tick(&self, next: u32) -> Result<(), StreamError> {
        let last = self.tick;
        if next < last {
            return Err(StreamError::TickWentBack { last, next });
        }
        Ok(())
    }

    /// Writes the record that was made, in a new chunk if it `starts` one. `before` is the last state without it.
    fn write(
        &mut self,
        tick: u32,
        starts: bool,
        before: Option<&Mark<C::State>>,
    ) -> Result<Written, StreamError> {
        let length = self.record.len() as u64;
        if starts {
            self.close_chunk(before)?;
            if !self.cap.admits_chunk(length) {
                self.full = true;
                return Ok(Written::Full);
            }
            self.open_chunk(tick)?;
        } else if !self.cap.admits(length) {
            // What is held may pack better than the cap has to fear.
            self.flush()?;
            if !self.cap.admits(length) {
                self.close_chunk(before)?;
                self.full = true;
                return Ok(Written::Full);
            }
        }
        self.put()?;
        self.tick = tick;
        Ok(if starts {
            Written::StartsChunk
        } else {
            Written::Recorded
        })
    }

    fn open_chunk(&mut self, first_tick: u32) -> Result<(), StreamError> {
        let Sink::Plain(mut output) = std::mem::replace(&mut self.sink, Sink::Lost) else {
            return Err(StreamError::Closed);
        };
        let offset = output.bytes;
        output.write_all(&chunk_header(first_tick))?;
        let mut encoder = Encoder::new(output, self.config.level)?;
        encoder.window_log(WINDOW_LOG)?;
        encoder.include_checksum(false)?;
        self.sink = Sink::Chunk(encoder);
        self.cap.open_chunk();
        self.open = Some(Open {
            first_tick,
            offset,
            unpacked: 0,
            sum: Sum::default(),
        });
        Ok(())
    }

    /// Ends the chunk that is open, if one is, with a hash that covers all of it. The cap has kept the room for it.
    fn close_chunk(&mut self, last: Option<&Mark<C::State>>) -> Result<(), StreamError> {
        let Some(open) = &self.open else {
            return Ok(());
        };
        let (first_tick, offset) = (open.first_tick, open.offset);
        let mut closing = self.steps.closing(last, self.tick);
        open.sum.cover(&mut closing);
        let record = std::mem::take(&mut self.record);
        write_record(&mut self.record, &closing);
        let put = self.put();
        self.record = record;
        put?;
        let Sink::Chunk(encoder) = std::mem::replace(&mut self.sink, Sink::Lost) else {
            return Err(StreamError::Closed);
        };
        self.open = None;
        let output = encoder.finish()?;
        let bytes = u32::try_from(output.bytes.saturating_sub(offset))
            .map_err(|_| StreamError::TooLarge("a chunk"))?;
        self.cap.settle(output.bytes);
        self.sink = Sink::Plain(output);
        self.chunks.push(ChunkEntry {
            first_tick,
            offset,
            bytes,
        });
        Ok(())
    }

    /// Gives the record to the packer.
    fn put(&mut self) -> Result<(), StreamError> {
        let Sink::Chunk(encoder) = &mut self.sink else {
            return Err(StreamError::Closed);
        };
        if let Err(error) = encoder.write_all(&self.record) {
            return Err(self.lose(error));
        }
        self.cap.hold(self.record.len() as u64);
        if let Some(open) = &mut self.open {
            open.unpacked = open.unpacked.saturating_add(self.record.len());
            open.sum.add(&self.record);
        }
        Ok(())
    }

    fn lose(&mut self, error: io::Error) -> StreamError {
        self.sink = Sink::Lost;
        error.into()
    }
}

/// A frame behind its length.
fn write_record(record: &mut Vec<u8>, frame: &Frame<'_>) {
    let mut bytes = Vec::new();
    frame.encode(&mut bytes);
    record.clear();
    write_u64(record, bytes.len() as u64);
    record.extend_from_slice(&bytes);
}
