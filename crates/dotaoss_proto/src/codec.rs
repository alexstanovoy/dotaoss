//! Turning messages into bytes and back.
//!
//! A message on the wire is a little endian `u32` length followed by that many
//! bytes of postcard payload. Nothing here performs input or output.

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::MAX_PAYLOAD_LEN;

/// Bytes in the length prefix.
pub const LEN_PREFIX: usize = 4;

/// Something went wrong turning bytes into a message or back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodecError {
    /// A frame declared or would produce a payload above [`MAX_PAYLOAD_LEN`].
    TooLarge {
        /// The length that was rejected.
        len: usize,
    },
    /// The payload did not decode into the expected message, or a
    /// compressed stream was broken.
    Malformed,
    /// One compressed part unpacked to more than
    /// [`MAX_UNPACKED_PART_LEN`](crate::MAX_UNPACKED_PART_LEN): a bomb.
    Unpacked {
        /// The bytes it had unpacked to when it was refused.
        len: usize,
    },
}

impl core::fmt::Display for CodecError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            CodecError::TooLarge { len } => {
                write!(f, "frame payload of {len} bytes exceeds {MAX_PAYLOAD_LEN}")
            }
            CodecError::Malformed => write!(f, "frame payload did not decode"),
            CodecError::Unpacked { len } => write!(
                f,
                "a compressed part unpacked to {len} bytes, over {}",
                crate::MAX_UNPACKED_PART_LEN
            ),
        }
    }
}

impl std::error::Error for CodecError {}

impl From<postcard::Error> for CodecError {
    fn from(_: postcard::Error) -> Self {
        CodecError::Malformed
    }
}

/// Encode one message and append the whole frame to `out`.
pub fn encode_frame<T: Serialize + ?Sized>(msg: &T, out: &mut Vec<u8>) -> Result<(), CodecError> {
    let payload = postcard::to_allocvec(msg)?;
    if payload.len() > MAX_PAYLOAD_LEN {
        return Err(CodecError::TooLarge { len: payload.len() });
    }
    let len_u32 =
        u32::try_from(payload.len()).map_err(|_| CodecError::TooLarge { len: payload.len() })?;
    out.reserve(LEN_PREFIX.saturating_add(payload.len()));
    out.extend_from_slice(&len_u32.to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(())
}

/// Encode one message into a frame of its own.
pub fn encode_frame_to_vec<T: Serialize + ?Sized>(msg: &T) -> Result<Vec<u8>, CodecError> {
    let mut out = Vec::new();
    encode_frame(msg, &mut out)?;
    Ok(out)
}

/// The length of a message's payload, without encoding it.
pub fn payload_len<T: Serialize + ?Sized>(msg: &T) -> Result<usize, CodecError> {
    Ok(postcard::serialize_with_flavor(
        msg,
        postcard::ser_flavors::Size::default(),
    )?)
}

/// Decode one message from a frame payload, with the length prefix removed.
///
/// The payload is the message and nothing else: bytes after it are refused, so
/// a message has one encoding. A collection past the bound its field names
/// (see [`limits`](crate::limits)) is refused before it is read.
pub fn decode_payload<T: DeserializeOwned>(payload: &[u8]) -> Result<T, CodecError> {
    let (message, rest) = postcard::take_from_bytes(payload)?;
    if rest.is_empty() {
        Ok(message)
    } else {
        Err(CodecError::Malformed)
    }
}

/// Reassembles messages from a byte stream that arrives in arbitrary pieces.
///
/// ```
/// # use dotaoss_proto::{encode_frame, FrameReader};
/// let mut wire = Vec::new();
/// encode_frame(&7u16, &mut wire).unwrap();
///
/// let mut reader = FrameReader::new();
/// reader.push(&wire[..1]).unwrap();
/// assert_eq!(reader.next_message::<u16>().unwrap(), None);
/// reader.push(&wire[1..]).unwrap();
/// assert_eq!(reader.next_message::<u16>().unwrap(), Some(7));
/// ```
#[derive(Clone, Debug)]
pub struct FrameReader {
    buf: Vec<u8>,
    /// Where the frame at the front starts: the bytes before it were taken.
    /// Taking a frame only moves this, so a push of many small frames costs
    /// what its bytes do.
    start: usize,
    /// Largest frame payload this reader accepts; unread buffered bytes are
    /// capped at `LEN_PREFIX + max_payload` inside [`FrameReader::push`].
    max_payload: usize,
    /// Bytes moved to the front of `buf`, all told: the tests hold it to the
    /// bytes pushed, which a reader that shifts its buffer for every frame
    /// exceeds many times over.
    #[cfg(test)]
    pub(crate) moved: usize,
}

impl Default for FrameReader {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameReader {
    /// A reader holding no bytes, bounded to [`MAX_PAYLOAD_LEN`].
    pub fn new() -> Self {
        Self::with_limit(MAX_PAYLOAD_LEN)
    }

    /// A reader holding no bytes, refusing frames and buffered unread bytes
    /// past `LEN_PREFIX + max_payload` (clamped at [`MAX_PAYLOAD_LEN`]).
    pub fn with_limit(max_payload: usize) -> Self {
        Self {
            buf: Vec::new(),
            start: 0,
            max_payload: max_payload.min(MAX_PAYLOAD_LEN),
            #[cfg(test)]
            moved: 0,
        }
    }

    /// Maximum unread bytes [`Self::push`] accepts before refusing (`LEN_PREFIX + max_payload`).
    pub fn max_buffered(&self) -> usize {
        LEN_PREFIX.saturating_add(self.max_payload)
    }

    /// Unread slice within the internal buffer, clamped to empty if `start` reached the end.
    fn unread(&self) -> &[u8] {
        self.buf.get(self.start..).unwrap_or_default()
    }

    /// Unread bytes currently held in the buffer.
    pub fn buffered_len(&self) -> usize {
        self.unread().len()
    }

    /// Remaining room before [`Self::push`] refuses more bytes without draining.
    pub fn remaining_room(&self) -> usize {
        self.max_buffered().saturating_sub(self.buffered_len())
    }

    /// Add bytes that just arrived, refusing before reserving if unread bytes
    /// would exceed `LEN_PREFIX + max_payload`.
    pub fn push(&mut self, bytes: &[u8]) -> Result<(), CodecError> {
        let next_unread = self.buffered_len().saturating_add(bytes.len());
        if next_unread > self.max_buffered() {
            return Err(CodecError::TooLarge {
                len: next_unread.saturating_sub(LEN_PREFIX),
            });
        }
        self.compact(bytes.len());
        self.buf.extend_from_slice(bytes);
        Ok(())
    }

    /// Drops the bytes taken, once they are at least as many as the bytes
    /// kept or when keeping them would push `buf` past `max_buffered`: each
    /// byte is moved at most once for every byte taken before it, so a hostile
    /// stream cannot make the moving quadratic, and `buf` never grows past
    /// `LEN_PREFIX + max_payload`.
    fn compact(&mut self, incoming: usize) {
        let unread_len = self.unread().len();
        if unread_len == 0 {
            self.buf.clear();
            self.start = 0;
        } else if self.start >= unread_len
            || self.buf.len().saturating_add(incoming) > self.max_buffered()
        {
            #[cfg(test)]
            {
                self.moved = self.moved.saturating_add(unread_len);
            }
            let cut = self.start.min(self.buf.len());
            self.buf.drain(..cut);
            self.start = 0;
        }
    }

    /// Take the next complete message, or `None` if one has not fully arrived.
    ///
    /// After a [`CodecError`] the offending bytes stay at the front, and every
    /// later call returns the same error.
    pub fn next_message<T: DeserializeOwned>(&mut self) -> Result<Option<T>, CodecError> {
        let Some(end) = self.frame_end()? else {
            return Ok(None);
        };
        let Some(payload) = self.unread().get(LEN_PREFIX..end) else {
            return Ok(None);
        };
        let msg = decode_payload(payload)?;
        self.start = self.start.saturating_add(end);
        Ok(Some(msg))
    }

    /// Whether no byte waits: every byte pushed belonged to a frame taken.
    pub fn is_empty(&self) -> bool {
        self.unread().is_empty()
    }

    /// Take the next complete frame whole, length prefix included and payload
    /// undecoded, or `None` if one has not fully arrived. A bridge copies
    /// frames this way without reading them.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, CodecError> {
        let Some(end) = self.frame_end()? else {
            return Ok(None);
        };
        let Some(frame) = self.unread().get(..end).map(<[u8]>::to_vec) else {
            return Ok(None);
        };
        self.start = self.start.saturating_add(end);
        Ok(Some(frame))
    }

    /// Where the frame at the front ends, once all of it has arrived. Its
    /// length is checked as soon as the prefix is in.
    fn frame_end(&self) -> Result<Option<usize>, CodecError> {
        let unread = self.unread();
        let Some(prefix) = unread.first_chunk::<LEN_PREFIX>() else {
            return Ok(None);
        };
        let len = usize::try_from(u32::from_le_bytes(*prefix))
            .map_err(|_| CodecError::TooLarge { len: usize::MAX })?;
        if len > self.max_payload {
            return Err(CodecError::TooLarge { len });
        }
        let end = LEN_PREFIX
            .checked_add(len)
            .ok_or(CodecError::TooLarge { len })?;
        Ok((unread.len() >= end).then_some(end))
    }
}

#[cfg(all(test, kani))]
impl FrameReader {
    pub(crate) fn kani_from_parts(buf: Vec<u8>, start: usize, max_payload: usize) -> Self {
        Self {
            buf,
            start,
            max_payload: max_payload.min(MAX_PAYLOAD_LEN),
            moved: 0,
        }
    }

    pub(crate) fn kani_frame_end(&self) -> Result<Option<usize>, CodecError> {
        self.frame_end()
    }

    pub(crate) fn kani_buf_len(&self) -> usize {
        self.buf.len()
    }

    pub(crate) fn kani_start(&self) -> usize {
        self.start
    }

    pub(crate) fn kani_max_payload(&self) -> usize {
        self.max_payload
    }
}
