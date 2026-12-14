//! The same length check for ordered byte streams and message-oriented carriers.

use dotaoss_proto::LEN_PREFIX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    Oversized {
        #[cfg_attr(not(feature = "server"), allow(dead_code))]
        len: usize,
    },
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

/// Holds at most one incomplete frame. Check the prefix before buffering payload.
#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
#[derive(Default)]
pub(crate) struct Decoder<const LIMIT: usize>(Vec<u8>);

#[cfg(all(feature = "server", not(target_arch = "wasm32")))]
impl<const LIMIT: usize> Decoder<LIMIT> {
    pub fn next(&mut self, input: &mut &[u8]) -> Result<Option<Vec<u8>>, FrameError> {
        self.fill(input, LEN_PREFIX);
        let Some(prefix) = self.0.first_chunk() else {
            return Ok(None);
        };
        let end = length::<LIMIT>(prefix)?;
        self.fill(input, end);
        Ok((self.0.len() == end).then(|| std::mem::take(&mut self.0)))
    }

    fn fill(&mut self, input: &mut &[u8], end: usize) {
        let n = end.saturating_sub(self.0.len()).min(input.len());
        self.0.extend_from_slice(&input[..n]);
        *input = &input[n..];
    }
}
