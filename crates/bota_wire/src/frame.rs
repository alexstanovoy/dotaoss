//! The same length check for ordered byte streams and message-oriented carriers.

use bota_proto::LEN_PREFIX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    Oversized { len: usize },
    Unframed,
}

pub(crate) fn length<const LIMIT: usize>(prefix: &[u8; LEN_PREFIX]) -> Result<usize, FrameError> {
    let len = u32::from_le_bytes(*prefix) as usize;
    if len > LIMIT {
        return Err(FrameError::Oversized { len });
    }
    Ok(LEN_PREFIX + len)
}

/// One binary carrier message must contain exactly one frame.
pub(crate) fn payload<const LIMIT: usize>(frame: &[u8]) -> Result<&[u8], FrameError> {
    let (prefix, bytes) = frame.split_first_chunk().ok_or(FrameError::Unframed)?;
    if length::<LIMIT>(prefix)? != frame.len() {
        return Err(FrameError::Unframed);
    }
    Ok(bytes)
}
