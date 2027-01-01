//! What a subscriber sends. It has a decoder of its own, which takes no memory and unpacks nothing, so there is no way from the
//! bytes of a peer to Zstandard.

use crate::StreamError;
use crate::varint::{Reader, write_u32, write_u64};

/// Most bytes of a control frame.
pub const MAX_CONTROL_BYTES: usize = 32;

const CATCH_UP: u8 = 5;
const LOSS_HINT: u8 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlFrame {
    /// Asks for what is missing of a stream.
    CatchUp {
        stream: u16,
        /// The publisher that `have` is from; zero before one was heard.
        incarnation: u32,
        /// The newest state that is there, whole and right; zero if there is none.
        have: u64,
    },
    /// Tells how many steps were lost on the way since the last hint. Zero is told too: it says that somebody listens.
    LossHint { ticks: u32 },
}

impl ControlFrame {
    pub fn encode(&self, out: &mut Vec<u8>) {
        match *self {
            Self::CatchUp {
                stream,
                incarnation,
                have,
            } => {
                out.push(CATCH_UP);
                write_u32(out, u32::from(stream));
                write_u32(out, incarnation);
                write_u64(out, have);
            }
            Self::LossHint { ticks } => {
                out.push(LOSS_HINT);
                write_u32(out, ticks);
            }
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, StreamError> {
        if bytes.len() > MAX_CONTROL_BYTES {
            return Err(StreamError::TooLarge("a control frame"));
        }
        let mut reader = Reader::new(bytes);
        let lead = reader.byte()?;
        if lead & 0xF0 != 0 {
            return Err(StreamError::Reserved);
        }
        let frame = match lead {
            CATCH_UP => Self::CatchUp {
                stream: reader.u16()?,
                incarnation: reader.u32()?,
                have: reader.u64()?,
            },
            LOSS_HINT => Self::LossHint {
                ticks: reader.u32()?,
            },
            tag => return Err(StreamError::UnknownTag(tag)),
        };
        reader.end()?;
        Ok(frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDEST: ControlFrame = ControlFrame::CatchUp {
        stream: u16::MAX,
        incarnation: u32::MAX,
        have: u64::MAX,
    };

    fn encoded(frame: ControlFrame) -> Vec<u8> {
        let mut bytes = Vec::new();
        frame.encode(&mut bytes);
        bytes
    }

    #[test]
    fn every_control_frame_is_read_back_and_fits_its_limit() {
        for frame in [
            WIDEST,
            ControlFrame::CatchUp {
                stream: 0,
                incarnation: 0,
                have: 0,
            },
            ControlFrame::LossHint { ticks: 0 },
            ControlFrame::LossHint { ticks: u32::MAX },
        ] {
            let bytes = encoded(frame);
            assert!(bytes.len() <= MAX_CONTROL_BYTES);
            assert_eq!(ControlFrame::decode(&bytes), Ok(frame));
            for short in 0..bytes.len() {
                assert_eq!(
                    ControlFrame::decode(&bytes[..short]),
                    Err(StreamError::Truncated)
                );
            }
        }
    }

    #[test]
    fn a_control_frame_with_any_flag_a_foreign_tag_or_a_tail_is_refused() {
        let bytes = encoded(ControlFrame::LossHint { ticks: 5 });
        for bit in 4..8 {
            let mut flagged = bytes.clone();
            flagged[0] |= 1 << bit;
            assert_eq!(ControlFrame::decode(&flagged), Err(StreamError::Reserved));
        }
        for tag in (0..16).filter(|tag| ![CATCH_UP, LOSS_HINT].contains(tag)) {
            assert_eq!(
                ControlFrame::decode(&[tag, 0]),
                Err(StreamError::UnknownTag(tag))
            );
        }
        let mut tailed = bytes;
        tailed.push(0);
        assert_eq!(ControlFrame::decode(&tailed), Err(StreamError::Trailing));
        assert_eq!(
            ControlFrame::decode(&[LOSS_HINT; MAX_CONTROL_BYTES + 1]),
            Err(StreamError::TooLarge("a control frame"))
        );
    }
}
