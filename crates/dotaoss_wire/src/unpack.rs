//! Unpacking a connection's compressed stream: what
//! [`ServerMsg::Compressed`] parts carry.

pub(crate) mod inflate;

use dotaoss_proto::{CodecError, FrameReader, LEN_PREFIX, MAX_UNPACKED_PART_LEN, ServerMsg};

use inflate::{Inflater, Status};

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
    state: Option<Box<Inflater>>,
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
    /// [`Unpacker::next_message`]. Neither a plain message nor a subsequent
    /// compressed part may arrive while a prior part still has unread or
    /// incomplete frame bytes, and an empty compressed part is refused.
    pub fn take(&mut self, msg: ServerMsg) -> Result<Option<ServerMsg>, CodecError> {
        if self.used < self.part.len() || self.pending || !self.frames.is_empty() {
            return Err(CodecError::Malformed);
        }
        let ServerMsg::Compressed(part) = msg else {
            return Ok(Some(msg));
        };
        if part.is_empty() {
            return Err(CodecError::Malformed);
        }
        if self.state.is_none() {
            self.state = Some(Box::new(Inflater::new()));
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
            let room = self.frames.remaining_room();
            if room == 0 {
                return Err(CodecError::TooLarge {
                    len: self.frames.buffered_len().saturating_sub(LEN_PREFIX),
                });
            }
            let out_len = self.step.len().min(room);
            let state = self.state.as_mut().ok_or(CodecError::Malformed)?;
            let src = self.part.get(self.used..).ok_or(CodecError::Malformed)?;
            let dst = self.step.get_mut(..out_len).ok_or(CodecError::Malformed)?;
            let result = state.inflate(src, dst);
            self.used = self.used.saturating_add(result.consumed);
            self.unpacked = self.unpacked.saturating_add(result.written);
            if self.unpacked > MAX_UNPACKED_PART_LEN {
                return Err(CodecError::Unpacked { len: self.unpacked });
            }
            let written = self
                .step
                .get(..result.written)
                .ok_or(CodecError::Malformed)?;
            self.frames.push(written)?;
            match result.status {
                Status::Full => {}
                // The server flushes at the end of every part.
                Status::Flushed => self.pending = false,
                Status::Broken => return Err(CodecError::Malformed),
            }
            if !self.pending && self.unpacked == 0 {
                return Err(CodecError::Malformed);
            }
        }
    }
}

#[cfg(all(test, kani))]
impl Unpacker {
    pub(crate) fn kani_from_parts(part: Vec<u8>, step_len: usize, unpacked: usize) -> Self {
        Self {
            state: Some(Box::new(Inflater::new())),
            step: vec![0; step_len],
            part,
            used: 0,
            unpacked,
            pending: true,
            frames: FrameReader::new(),
            zeroed: step_len,
        }
    }

    pub(crate) fn kani_unpacked(&self) -> usize {
        self.unpacked
    }

    pub(crate) fn kani_buffered_len(&self) -> usize {
        self.frames.buffered_len()
    }

    /// Whether the part was read to its end and the inflater flushed.
    pub(crate) fn kani_part_done(&self) -> bool {
        self.used == self.part.len() && !self.pending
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

    #[test]
    fn a_compressed_part_cannot_continue_a_partial_frame_from_the_previous_part() {
        use miniz_oxide::deflate::core::{
            CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
        };
        let ping = encode_frame_to_vec(&ServerMsg::Ping).unwrap();
        assert!(ping.len() >= 2);
        let mut compressor = CompressorOxide::new(create_comp_flags_from_zip_params(6, -15, 0));
        let mut pack = |chunk: &[u8]| {
            let mut out = vec![0u8; 1024];
            let (status, used, written) =
                compress(&mut compressor, chunk, &mut out, TDEFLFlush::Sync);
            assert_eq!((status, used), (TDEFLStatus::Okay, chunk.len()));
            out.truncate(written);
            out
        };
        let first_part = pack(&ping[..2]);
        let second_part = pack(&ping[2..]);

        let mut unpacker = Unpacker::new();
        assert_eq!(unpacker.take(ServerMsg::Compressed(first_part)), Ok(None));
        assert_eq!(unpacker.next_message(), Ok(None));
        assert_eq!(
            unpacker.take(ServerMsg::Compressed(second_part)),
            Err(CodecError::Malformed),
            "a subsequent Compressed part must be refused while a partial frame remains buffered"
        );
    }

    #[test]
    fn empty_and_zero_output_compressed_parts_are_refused() {
        let mut unpacker = Unpacker::new();
        assert_eq!(
            unpacker.take(ServerMsg::Compressed(Vec::new())),
            Err(CodecError::Malformed),
            "an empty Compressed part must be refused immediately"
        );

        let zero_output_deflate = sync_flushed(&[]);
        assert!(!zero_output_deflate.is_empty());
        let mut unpacker = Unpacker::new();
        assert_eq!(
            unpacker.take(ServerMsg::Compressed(zero_output_deflate)),
            Ok(None)
        );
        assert_eq!(
            unpacker.next_message(),
            Err(CodecError::Malformed),
            "a Compressed part that decompresses to zero bytes must be refused"
        );
    }
}
