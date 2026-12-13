//! Unpacking a connection's compressed stream: what
//! [`ServerMsg::Compressed`] parts carry.

use miniz_oxide::inflate::stream::{InflateState, inflate};
use miniz_oxide::{DataFormat, MZError, MZFlush, MZStatus};

use dotaoss_proto::{CodecError, FrameReader, MAX_UNPACKED_PART_LEN, ServerMsg};

/// Bytes unpacked at a time: what is unpacked waits only while no whole
/// frame is, so a part never takes more memory than a frame and this.
const STEP: usize = 16 * 1024;

/// The server messages of one connection, compressed parts unpacked in the
/// order they came.
///
/// Hand it each message off the wire with [`Unpacker::take`] once
/// [`Unpacker::next_message`] has none left: a plain message comes back at
/// once, a part's messages come out of `next_message` one by one, unpacked
/// as they are asked for.
#[derive(Default)]
pub struct Unpacker {
    state: Option<Box<InflateState>>,
    /// Where the inflater writes, allocated with the state and reused.
    step: Vec<u8>,
    /// The part being unpacked, and how much of it has been.
    part: Vec<u8>,
    used: usize,
    /// Bytes the part unpacked to so far.
    unpacked: usize,
    /// Whether the inflater may still hold unpacked bytes it had no room
    /// for.
    pending: bool,
    frames: FrameReader,
    /// Bytes of inflate buffer zeroed, all told: one buffer for the whole
    /// stream, not one for every message.
    #[cfg(test)]
    zeroed: usize,
}

impl Unpacker {
    /// An unpacker that has seen no part yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes in the next message off the wire: a plain one is handed back,
    /// a [`ServerMsg::Compressed`] part is kept for
    /// [`Unpacker::next_message`]. A plain message must not stand inside a
    /// frame the parts before it began, and a part must not come while the
    /// one before has messages left.
    pub fn take(&mut self, msg: ServerMsg) -> Result<Option<ServerMsg>, CodecError> {
        if self.used < self.part.len() || self.pending {
            return Err(CodecError::Malformed);
        }
        let ServerMsg::Compressed(part) = msg else {
            return match self.frames.is_empty() {
                true => Ok(Some(msg)),
                false => Err(CodecError::Malformed),
            };
        };
        if self.state.is_none() {
            self.state = Some(InflateState::new_boxed(DataFormat::Raw));
            self.step = vec![0; STEP];
            #[cfg(test)]
            {
                self.zeroed += STEP;
            }
        }
        self.part = part;
        self.used = 0;
        self.unpacked = 0;
        self.pending = true;
        Ok(None)
    }

    /// The next message the parts taken in hold, unpacking as much as it
    /// takes; none when they hold no whole message more.
    pub fn next_message(&mut self) -> Result<Option<ServerMsg>, CodecError> {
        loop {
            match self.frames.next_message::<ServerMsg>()? {
                Some(ServerMsg::Compressed(_)) => return Err(CodecError::Malformed),
                Some(msg) => return Ok(Some(msg)),
                None if !self.pending => return Ok(None),
                None => {}
            }
            let state = self.state.as_mut().ok_or(CodecError::Malformed)?;
            let result = inflate(
                state,
                &self.part[self.used..],
                &mut self.step,
                MZFlush::None,
            );
            self.used += result.bytes_consumed;
            self.unpacked += result.bytes_written;
            if self.unpacked > MAX_UNPACKED_PART_LEN {
                return Err(CodecError::Unpacked { len: self.unpacked });
            }
            self.frames.push(&self.step[..result.bytes_written]);
            let stuck = result.bytes_written == 0 && result.bytes_consumed == 0;
            self.pending = self.used < self.part.len() || result.bytes_written == STEP;
            // The server's stream never ends, and it flushes at the end of
            // every part: a part that stops making progress before its end
            // is broken.
            match result.status {
                Ok(MZStatus::Ok) | Err(MZError::Buf) => {}
                Ok(_) | Err(_) => return Err(CodecError::Malformed),
            }
            if stuck {
                if self.used < self.part.len() {
                    return Err(CodecError::Malformed);
                }
                self.pending = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dotaoss_proto::encode_frame_to_vec;

    /// A part that unpacks past what the server ever flushes at once is a
    /// bomb: the stream is refused once it has unpacked that much, whatever it
    /// unpacks to, whole frames of pings included.
    #[test]
    fn a_compressed_part_unpacking_past_its_bound_is_refused() {
        let ping = encode_frame_to_vec(&ServerMsg::Ping).unwrap();
        let plain: Vec<u8> = ping
            .iter()
            .copied()
            .cycle()
            .take(MAX_UNPACKED_PART_LEN + 4 * ping.len())
            .collect();
        let part = miniz_oxide::deflate::compress_to_vec(&plain, 9);
        assert!(part.len() < plain.len() / 500, "{} bytes", part.len());
        let mut unpacker = Unpacker::new();
        assert_eq!(unpacker.take(ServerMsg::Compressed(part)), Ok(None));
        let mut pings = 0;
        let refused = loop {
            match unpacker.next_message() {
                Ok(Some(ServerMsg::Ping)) => pings += 1,
                Ok(other) => panic!("{other:?}"),
                Err(error) => break error,
            }
        };
        assert!(matches!(refused, CodecError::Unpacked { len } if len > MAX_UNPACKED_PART_LEN));
        assert!(pings * ping.len() <= MAX_UNPACKED_PART_LEN);
    }

    /// `plain` as the server packs it: raw DEFLATE, flushed at its end, which
    /// the stream goes on after.
    fn sync_flushed(plain: &[u8]) -> Vec<u8> {
        use miniz_oxide::deflate::core::{
            CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
        };
        let mut compressor = CompressorOxide::new(create_comp_flags_from_zip_params(9, -15, 0));
        let mut out = vec![0; plain.len() / 100 + 1024];
        let (status, used, written) = compress(&mut compressor, plain, &mut out, TDEFLFlush::Sync);
        assert_eq!((status, used), (TDEFLStatus::Okay, plain.len()));
        out.truncate(written);
        out
    }

    /// A few KiB of DEFLATE that unpack to the most a part may hold, as pings:
    /// unpacked with work linear in the bytes, counted like the reader's.
    #[test]
    fn a_compressed_part_of_pings_unpacks_with_work_linear_in_its_bytes() {
        let ping = encode_frame_to_vec(&ServerMsg::Ping).unwrap();
        let plain: Vec<u8> = ping
            .iter()
            .copied()
            .cycle()
            .take(MAX_UNPACKED_PART_LEN / ping.len() * ping.len())
            .collect();
        let part = sync_flushed(&plain);
        let mut unpacker = Unpacker::new();
        assert_eq!(unpacker.take(ServerMsg::Compressed(part)), Ok(None));
        let mut pings = 0;
        while let Some(ServerMsg::Ping) = unpacker.next_message().unwrap() {
            pings += 1;
        }
        assert_eq!(pings, plain.len() / ping.len());
        // one inflate buffer for the part, not one zeroed for every ping
        assert_eq!(unpacker.zeroed, STEP);
        assert_eq!(unpacker.unpacked, plain.len());
    }
}
