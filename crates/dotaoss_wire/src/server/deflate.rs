//! The compressed stream of one connection ([`Codec::Deflate`]): raw
//! DEFLATE with one window for the whole connection, flushed after every
//! whole frame the writer sends, so every [`ServerMsg::Compressed`] part is
//! frame-aligned and can never unpack past one frame.
//!
//! [`Codec::Deflate`]: dotaoss_proto::Codec::Deflate

use dotaoss_proto::{LEN_PREFIX, MAX_PAYLOAD_LEN, ServerMsg, encode_frame};
use miniz_oxide::deflate::core::{
    CompressorOxide, TDEFLFlush, TDEFLStatus, compress, create_comp_flags_from_zip_params,
};

/// zlib's default level: on a match's snapshots a third smaller than level
/// one at twice its time, some twenty microseconds a tick.
const LEVEL: i32 = 6;

/// Raw DEFLATE, without a zlib header: the window is the format's 32 KiB.
const WINDOW_BITS: i32 = -15;

/// Compressed bytes one [`ServerMsg::Compressed`] carries at most.
pub const MAX_PART_LEN: usize = 64 * 1024;

/// One connection's compressor.
pub struct Deflater {
    compressor: Box<CompressorOxide>,
    part: Box<[u8]>,
}

impl Deflater {
    pub fn new() -> Deflater {
        let flags = create_comp_flags_from_zip_params(LEVEL, WINDOW_BITS, 0);
        Deflater {
            compressor: Box::new(CompressorOxide::new(flags)),
            part: vec![0; MAX_PART_LEN].into_boxed_slice(),
        }
    }

    /// Packs one or more whole length-prefixed frames in `plain`, emitting one
    /// sync-flushed [`ServerMsg::Compressed`] part per frame so parts remain
    /// frame-aligned and a multi-frame tick (snapshot + Workshop observation +
    /// events) never exceeds [`dotaoss_proto::MAX_UNPACKED_PART_LEN`]. Returns
    /// `None` if `plain` is unframed, the compressor fails, or a compressed
    /// part exceeds [`MAX_PAYLOAD_LEN`], which leaves the stream unusable.
    pub fn pack(&mut self, plain: &[u8]) -> Option<Vec<u8>> {
        if plain.is_empty() {
            return Some(Vec::new());
        }
        let mut frames = Vec::new();
        let mut cursor = plain;
        while !cursor.is_empty() {
            let prefix = cursor.first_chunk::<LEN_PREFIX>()?;
            let payload_len = u32::from_le_bytes(*prefix) as usize;
            if payload_len > MAX_PAYLOAD_LEN {
                return None;
            }
            let frame_len = LEN_PREFIX.checked_add(payload_len)?;
            if frame_len > cursor.len() {
                return None;
            }
            let (frame, tail) = cursor.split_at(frame_len);
            cursor = tail;
            let compressed = self.compress_one(frame)?;
            encode_frame(&ServerMsg::Compressed(compressed), &mut frames).ok()?;
        }
        Some(frames)
    }

    fn compress_one(&mut self, frame: &[u8]) -> Option<Vec<u8>> {
        let mut compressed = Vec::new();
        let mut rest = frame;
        loop {
            let (status, used, written) =
                compress(&mut self.compressor, rest, &mut self.part, TDEFLFlush::Sync);
            if status != TDEFLStatus::Okay {
                return None;
            }
            rest = &rest[used..];
            compressed.extend_from_slice(&self.part[..written]);
            if compressed.len() > MAX_PAYLOAD_LEN {
                return None;
            }
            if rest.is_empty() && written < self.part.len() {
                return Some(compressed);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Unpacker;
    use dotaoss_proto::{FrameReader, FullRecord, Team, Tick, WorkshopCastabilityView, WorldView};

    #[test]
    fn pack_emits_one_frame_aligned_compressed_part_per_frame() {
        let messages = [
            ServerMsg::WorkshopCastability(WorkshopCastabilityView {
                tick: Tick::new(42),
                team: Team::Radiant,
                units: Vec::new(),
            }),
            ServerMsg::Spectate(Box::new(FullRecord {
                tick: Tick::new(42),
                view: WorldView {
                    tick: Tick::new(42),
                    ..WorldView::default()
                },
                events: Vec::new(),
            })),
            ServerMsg::Ping,
        ];
        let mut plain = Vec::new();
        for msg in &messages {
            encode_frame(msg, &mut plain).expect("encode");
        }

        let mut deflater = Deflater::new();
        let packed = deflater.pack(&plain).expect("pack");

        let mut wire = FrameReader::new();
        wire.push(&packed).expect("push");
        let mut parts = Vec::new();
        while let Some(msg) = wire.next_message::<ServerMsg>().expect("decode wire") {
            assert!(
                matches!(msg, ServerMsg::Compressed(_)),
                "expected Compressed part"
            );
            parts.push(msg);
        }
        assert_eq!(
            parts.len(),
            3,
            "a 3-frame tick must emit 3 frame-aligned Compressed parts"
        );

        let mut unpacker = Unpacker::new();
        let mut decoded = Vec::new();
        for part in parts {
            assert_eq!(unpacker.take(part), Ok(None));
            let mut in_part = 0;
            while let Some(msg) = unpacker.next_message().expect("unpack") {
                decoded.push(msg);
                in_part += 1;
            }
            assert_eq!(in_part, 1, "each Compressed part carries one whole frame");
        }
        assert_eq!(decoded, messages);
    }
}
