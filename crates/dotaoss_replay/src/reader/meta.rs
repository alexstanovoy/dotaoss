//! The metadata file of a replay: the one it carries, or the one its records give.

use std::io::{self, Read};

use dotaoss_proto::{FrameReader, ReplayRecord};

use crate::meta::Recorder;

/// The metadata extracted from a replay's records, distinguishing a complete replay from one cut
/// short mid-stream or mid-record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayMeta {
    /// Every byte of the replay's stream and records was read cleanly to EOF.
    Whole(Vec<u8>),
    /// The replay ended mid-stream or mid-record; holds the metadata recorded up to the cut.
    Partial(Vec<u8>),
}

impl ReplayMeta {
    /// The encoded metadata bytes, whether whole or partial.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        match self {
            Self::Whole(bytes) | Self::Partial(bytes) => bytes,
        }
    }

    /// Consumes `self` and returns the encoded metadata bytes.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        match self {
            Self::Whole(bytes) | Self::Partial(bytes) => bytes,
        }
    }

    /// Whether the replay was read cleanly to its end without truncation.
    #[must_use]
    pub fn is_whole(&self) -> bool {
        matches!(self, Self::Whole(_))
    }
}

/// The metadata file of the match a replay holds, written by the recorder over its records: the
/// same bytes the server wrote while the match ran, if the replay is whole ([`ReplayMeta::Whole`]).
/// `reader` is the replay as a file, packed or not. A replay of another wire, one that cannot be
/// read, or one whose bytes are corrupt or pass a bound of a replay file is an error; one cut
/// short mid-stream or mid-record returns [`ReplayMeta::Partial`] with the metadata up to there.
pub fn meta_of_replay(reader: impl Read + 'static) -> io::Result<ReplayMeta> {
    let mut frames = FrameReader::new();
    let mut recorder = Recorder::new();
    let mut unpacked = super::file::ReplayFrames::new(reader)?;
    let mut join = crate::keyframes::JoinSkip::default();
    let mut keyframes = 0usize;
    let mut chunk = vec![0u8; 64 * 1024];
    let mut header = false;
    let mut cut_short = false;
    let mut read = Ok(());
    loop {
        match unpacked.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => frames.push(&chunk[..n]),
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                cut_short = true;
                read = Err(error);
                break;
            }
            Err(error) => return Err(error),
        }
        while let Some(record) = frames
            .next_message::<ReplayRecord>()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?
        {
            match &record {
                ReplayRecord::Header(_) if header => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        super::ReplayRefusal::SecondHeader,
                    ));
                }
                ReplayRecord::Header(found) => {
                    if found.magic != dotaoss_proto::ReplayHeader::MAGIC
                        || !dotaoss_core::admits_wire(found.wire_fingerprint)
                    {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "a replay of another wire",
                        ));
                    }
                    header = true;
                }
                _ if !header => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "a replay without its header",
                    ));
                }
                ReplayRecord::Keyframe { tick, .. } => {
                    join.admits(&record);
                    // Each frame of records after the first opens with its keyframe.
                    if let Some(&offset) = unpacked.frame_starts().get(keyframes) {
                        recorder.keyframe(*tick, offset);
                    }
                    keyframes += 1;
                }
                _ if join.admits(&record) => recorder.push(&record),
                _ => {}
            }
        }
    }
    // A replay cut short is read as far as it goes, and reported explicitly as Partial.
    if !header {
        return read.and(Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "an empty replay",
        )));
    }
    let bytes = recorder.finish();
    if cut_short || !frames.is_empty() {
        Ok(ReplayMeta::Partial(bytes))
    } else {
        Ok(ReplayMeta::Whole(bytes))
    }
}

/// The metadata file a replay file carries at its end, if it carries one.
pub fn meta_in_replay(replay: &mut (impl Read + io::Seek)) -> io::Result<Option<Vec<u8>>> {
    crate::trailer::find(replay)
}

/// Reads a replay's provenance in O(1) from its embedded metadata trailer without decompressing
/// the match stream. Older files that omit the trailer or [`crate::meta::MetaRecord::Origin`]
/// default to [`crate::meta::Origin::LiveServer`].
pub fn replay_origin(replay: &mut (impl Read + io::Seek)) -> io::Result<crate::meta::Origin> {
    let Some(bytes) = meta_in_replay(replay)? else {
        return Ok(crate::meta::Origin::LiveServer);
    };
    let meta = crate::meta::decode(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
    if meta.damaged {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "damaged metadata trailer",
        ));
    }
    Ok(meta.origin)
}

#[cfg(test)]
mod tests;
