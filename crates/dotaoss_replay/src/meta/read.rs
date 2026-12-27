//! Reading a metadata file: every record it holds that this build knows, and a count of those
//! it does not.

use dotaoss_proto::{LEN_PREFIX, decode_payload};

use super::record::{MetaHeader, MetaRecord, Origin};
use crate::limits::{MAX_META_BYTES, MAX_RECORD_BYTES};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MetaError {
    /// More bytes than a file may hold.
    TooLong,
    /// The first record is no header of this format.
    NotMeta,
    /// A header of this format, of a schema this build does not read: its records may be laid
    /// out differently, so none is read.
    Schema(u16),
}

impl std::fmt::Display for MetaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MetaError::TooLong => f.write_str("a metadata file longer than a file may be"),
            MetaError::NotMeta => f.write_str("not a DotaOSS metadata file"),
            MetaError::Schema(schema) => write!(
                f,
                "a metadata file of schema {schema}, and this build reads schema {}",
                MetaHeader::SCHEMA
            ),
        }
    }
}

/// A file read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub header: MetaHeader,
    /// The records this build knows, in order, the header not among them.
    pub records: Vec<MetaRecord>,
    /// Frames skipped: future records, malformed known records, or a broken tail.
    pub skipped: u32,
    /// Malformed known records or broken framing; unknown future kinds are not damage.
    pub damaged: bool,
    /// Whether the match was decided in it (an `End` record): a file cut short, or of a match
    /// abandoned, has none.
    pub complete: bool,
    /// Provenance of the recording. Older files without [`MetaRecord::Origin`] default to
    /// [`Origin::LiveServer`].
    pub origin: Origin,
}

/// Reads a file. A frame cut off at the end stops the reading with what came before; a frame
/// of a record this build does not know is skipped by its length.
pub fn decode(bytes: &[u8]) -> Result<Meta, MetaError> {
    if bytes.len() > MAX_META_BYTES + crate::limits::END_RESERVE_BYTES {
        return Err(MetaError::TooLong);
    }
    let mut frames = Frames(bytes);
    let header = match frames.next() {
        Some(Frame::Payload(payload)) => match decode_payload::<MetaRecord>(payload) {
            Ok(MetaRecord::Header(header)) if header.magic == MetaHeader::MAGIC => header,
            _ => return Err(MetaError::NotMeta),
        },
        _ => return Err(MetaError::NotMeta),
    };
    if header.schema != MetaHeader::SCHEMA {
        return Err(MetaError::Schema(header.schema));
    }
    let mut meta = Meta {
        header,
        records: Vec::new(),
        skipped: 0,
        damaged: false,
        complete: false,
        origin: Origin::LiveServer,
    };
    for frame in frames {
        let Frame::Payload(payload) = frame else {
            meta.skipped += 1;
            meta.damaged = true;
            break;
        };
        match decode_payload::<MetaRecord>(payload) {
            Ok(MetaRecord::Header(_)) => {
                meta.skipped += 1;
                meta.damaged = true;
            }
            Err(_) => {
                meta.skipped += 1;
                meta.damaged |= !is_future_record(payload);
            }
            Ok(record) => {
                meta.complete |= matches!(record, MetaRecord::End { .. });
                if let MetaRecord::Origin(origin) = record {
                    meta.origin = origin;
                }
                meta.records.push(record);
            }
        }
    }
    Ok(meta)
}

enum Frame<'a> {
    Payload(&'a [u8]),
    /// A frame cut off, or longer than a record may be.
    Broken,
}

struct Frames<'a>(&'a [u8]);

impl<'a> Iterator for Frames<'a> {
    type Item = Frame<'a>;

    fn next(&mut self) -> Option<Frame<'a>> {
        if self.0.is_empty() {
            return None;
        }
        let Some((head, rest)) = self.0.split_first_chunk::<LEN_PREFIX>() else {
            self.0 = &[];
            return Some(Frame::Broken);
        };
        let len = u32::from_le_bytes(*head) as usize;
        if len > MAX_RECORD_BYTES || len > rest.len() {
            self.0 = &[];
            return Some(Frame::Broken);
        }
        let (payload, rest) = rest.split_at(len);
        self.0 = rest;
        Some(Frame::Payload(payload))
    }
}

/// Whether an undecodable payload carries a future append-only enum discriminant rather than
/// corrupt bytes for a known record.
fn is_future_record(payload: &[u8]) -> bool {
    let Some((record_kind, rest)) = decode_varint_u32(payload) else {
        return false;
    };
    if record_kind > MetaRecord::LAST_KIND {
        return true;
    }
    if record_kind == MetaRecord::ORIGIN_KIND {
        return decode_varint_u32(rest)
            .is_some_and(|(origin_kind, _)| origin_kind > Origin::LAST_KIND);
    }
    if record_kind == MetaRecord::DRAFT_STEP_KIND {
        return decode_varint_u32(rest)
            .and_then(|(_, after_at_ms)| decode_varint_u32(after_at_ms))
            .is_some_and(|(step_kind, _)| step_kind > super::record::DraftStepKind::LAST_KIND);
    }
    false
}

/// Decodes a postcard unsigned LEB128 `u32` discriminant and returns the remaining slice.
fn decode_varint_u32(payload: &[u8]) -> Option<(u32, &[u8])> {
    let mut value = 0_u32;
    for (index, byte) in payload.iter().copied().take(5).enumerate() {
        if index == 4 && byte > 15 {
            return None;
        }
        value |= u32::from(byte & 127) << (index * 7);
        if byte < 128 {
            return Some((value, &payload[index + 1..]));
        }
    }
    None
}
