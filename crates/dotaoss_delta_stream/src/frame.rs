//! What a publisher sends, and what a log is made of.
//!
//! The lead byte holds the tag in bits 0 to 3, in bit 4 whether a state hash follows, and in bit 6 whether the body is one
//! Zstandard frame. The two others are zero. Each limit is checked before memory is taken, and nothing may follow a frame.

use crate::StreamError;
use crate::varint::{Reader, write_u32, write_u64};

/// Most bytes of a datagram, for every peer alike, so that one encoding serves all.
pub const MAX_DATAGRAM_BYTES: usize = 1_100;
/// Most steps of a [`Bundle`].
pub const MAX_BUNDLE_DELTAS: usize = 128;
/// Most bytes of the steps of a [`Bundle`], with their heads.
pub const MAX_BUNDLE_BYTES: usize = 64 * 1024;
/// Most bytes of the numbers in front of a payload.
const MAX_HEAD_BYTES: usize = 64;

const HASH: u8 = 1 << 4;
const PACKED: u8 = 1 << 6;
const RESERVED: u8 = 1 << 5 | 1 << 7;

/// How large the states and steps of an application may get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameLimits {
    /// Most bytes of a whole state, and of a [`Sideband`].
    pub max_snapshot_bytes: usize,
    /// Most bytes of a step. A larger one is sent as a whole state.
    pub max_delta_bytes: usize,
}

impl Default for FrameLimits {
    fn default() -> Self {
        Self {
            max_snapshot_bytes: 4 * 1024 * 1024,
            max_delta_bytes: 64 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tag {
    Snapshot = 1,
    Delta = 2,
    Bundle = 3,
    TickSync = 4,
    SnapshotPair = 6,
    Sideband = 8,
}

/// The first byte of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Lead {
    pub tag: Tag,
    pub hash: bool,
    pub packed: bool,
}

impl Lead {
    pub fn split(bytes: &[u8]) -> Result<(Self, &[u8]), StreamError> {
        let (&lead, body) = bytes.split_first().ok_or(StreamError::Truncated)?;
        if lead & RESERVED != 0 {
            return Err(StreamError::Reserved);
        }
        let hash = lead & HASH != 0;
        // Whether a hash must follow, where that is not left open.
        let (tag, hashed) = match lead & 0x0F {
            1 => (Tag::Snapshot, Some(true)),
            2 => (Tag::Delta, None),
            3 => (Tag::Bundle, Some(false)),
            4 => (Tag::TickSync, None),
            6 => (Tag::SnapshotPair, Some(true)),
            8 => (Tag::Sideband, Some(false)),
            tag => return Err(StreamError::UnknownTag(tag)),
        };
        if hashed.is_some_and(|hashed| hashed != hash) {
            return Err(StreamError::Reserved);
        }
        let packed = lead & PACKED != 0;
        Ok((Self { tag, hash, packed }, body))
    }

    /// Most bytes that a packed body may unpack to.
    #[cfg(feature = "log")]
    pub fn max_body_bytes(self, limits: &FrameLimits) -> usize {
        let payload = match self.tag {
            Tag::Snapshot | Tag::Sideband => limits.max_snapshot_bytes,
            Tag::Delta => limits.max_delta_bytes,
            Tag::Bundle => MAX_BUNDLE_BYTES,
            Tag::TickSync => 0,
            Tag::SnapshotPair => max_pair_bytes(limits),
        };
        payload.saturating_add(MAX_HEAD_BYTES)
    }
}

/// Most bytes of the older state and the step of a [`SnapshotPair`] together.
fn max_pair_bytes(limits: &FrameLimits) -> usize {
    limits
        .max_snapshot_bytes
        .saturating_add(limits.max_delta_bytes)
}

/// Which stream a frame is of, and which of its publishers sent it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub stream: u16,
    /// Grows each time a publisher of this stream is made anew. Never zero.
    pub incarnation: u32,
}

/// A whole state. On a live stream it takes the place of a step that was too large; in a log it starts a chunk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot<'a> {
    pub origin: Origin,
    pub seq: u64,
    pub tick: u32,
    pub hash: u64,
    pub state: &'a [u8],
}

/// One step, from the state numbered `seq - 1` to the one numbered `seq`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change<'a> {
    pub seq: u64,
    pub tick: u32,
    /// Ticks since the state before; zero in a pause.
    pub ticks: u32,
    /// The hash of the new state, on some steps.
    pub hash: Option<u64>,
    pub payload: &'a [u8],
}

/// Steps in a row: a repeat of the last ones, or the repair of a gap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle<'a> {
    pub origin: Origin,
    pub changes: Vec<Change<'a>>,
}

/// The state numbered `seq` has not changed up to `tick`. In a log it also ends each chunk, and there `seq` may be zero: then the
/// hash is that of the records alone, and says nothing of a state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TickSync {
    pub origin: Origin,
    pub seq: u64,
    pub tick: u32,
    pub hash: Option<u64>,
}

/// The answer to a question that the kept steps cannot answer: the two last states, from which the next step is foretold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapshotPair<'a> {
    pub origin: Origin,
    /// The `have` of the question.
    pub answers: u64,
    pub seq: u64,
    pub tick: u32,
    /// Ticks from the older state to the last one. Zero if there is no older one: then `older` is the last.
    pub ticks: u32,
    /// Of the last state.
    pub hash: u64,
    pub older: &'a [u8],
    /// The step between them, written without a still older state; none if it changed nothing.
    pub step: Option<&'a [u8]>,
}

/// Something beside the states that a log keeps for its application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sideband<'a> {
    pub tick: u32,
    pub tag: u16,
    pub bytes: &'a [u8],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Frame<'a> {
    Snapshot(Snapshot<'a>),
    Delta(Origin, Change<'a>),
    Bundle(Bundle<'a>),
    TickSync(TickSync),
    SnapshotPair(SnapshotPair<'a>),
    Sideband(Sideband<'a>),
}

impl<'a> Frame<'a> {
    /// Reads a frame. A packed body is unpacked to `unpacked`, which needs the feature `log`.
    pub fn decode(
        bytes: &'a [u8],
        limits: &FrameLimits,
        unpacked: &'a mut Vec<u8>,
    ) -> Result<Self, StreamError> {
        let (lead, body) = Lead::split(bytes)?;
        if !lead.packed {
            return Self::read(lead, body, limits);
        }
        #[cfg(feature = "log")]
        {
            unpacked.clear();
            crate::unpack::unpack(body, lead.max_body_bytes(limits), unpacked)?;
            Self::read(lead, unpacked, limits)
        }
        #[cfg(not(feature = "log"))]
        {
            unpacked.clear();
            Err(StreamError::Packed)
        }
    }

    /// Reads the body of a frame that is not packed, or not any more.
    pub(crate) fn read(
        lead: Lead,
        body: &'a [u8],
        limits: &FrameLimits,
    ) -> Result<Self, StreamError> {
        let mut reader = Reader::new(body);
        let reader = &mut reader;
        let frame = match lead.tag {
            Tag::Snapshot => Self::Snapshot(Snapshot {
                origin: read_origin(reader)?,
                seq: read_seq(reader)?,
                tick: reader.u32()?,
                hash: u64::from_le_bytes(reader.array()?),
                state: within(reader.rest(), limits.max_snapshot_bytes, "a snapshot")?,
            }),
            Tag::Delta => {
                let origin = read_origin(reader)?;
                let mut change = read_change(reader, lead.hash)?;
                change.payload = within(reader.rest(), limits.max_delta_bytes, "a delta")?;
                Self::Delta(origin, change)
            }
            Tag::Bundle => Self::Bundle(read_bundle(reader, limits)?),
            Tag::TickSync => Self::TickSync(TickSync {
                origin: read_origin(reader)?,
                // Without a state there must be a hash, or it would say nothing at all.
                seq: if lead.hash {
                    reader.u64()?
                } else {
                    read_seq(reader)?
                },
                tick: reader.u32()?,
                hash: read_hash(reader, lead.hash)?,
            }),
            Tag::SnapshotPair => Self::SnapshotPair(read_pair(reader, limits)?),
            Tag::Sideband => {
                let tick = reader.u32()?;
                let tag = reader.u16()?;
                let length = reader.length(limits.max_snapshot_bytes, "a sideband")?;
                let bytes = reader.bytes(length)?;
                Self::Sideband(Sideband { tick, tag, bytes })
            }
        };
        reader.end()?;
        Ok(frame)
    }

    /// Appends the frame to `out`, not packed.
    pub fn encode(&self, out: &mut Vec<u8>) {
        match self {
            Self::Snapshot(snapshot) => {
                out.push(Tag::Snapshot as u8 | HASH);
                write_origin(out, snapshot.origin);
                write_u64(out, snapshot.seq);
                write_u32(out, snapshot.tick);
                out.extend_from_slice(&snapshot.hash.to_le_bytes());
                out.extend_from_slice(snapshot.state);
            }
            Self::Delta(origin, change) => {
                out.push(Tag::Delta as u8 | flag(change.hash));
                write_origin(out, *origin);
                write_change(out, change);
                out.extend_from_slice(change.payload);
            }
            Self::Bundle(bundle) => {
                write_bundle_head(out, bundle.origin, bundle.changes.len());
                for change in &bundle.changes {
                    write_entry(out, change);
                }
            }
            Self::TickSync(sync) => {
                out.push(Tag::TickSync as u8 | flag(sync.hash));
                write_origin(out, sync.origin);
                write_u64(out, sync.seq);
                write_u32(out, sync.tick);
                write_hash(out, sync.hash);
            }
            Self::SnapshotPair(pair) => {
                out.push(Tag::SnapshotPair as u8 | HASH);
                write_origin(out, pair.origin);
                write_u64(out, pair.answers);
                write_u64(out, pair.seq);
                write_u32(out, pair.tick);
                write_u32(out, pair.ticks);
                out.extend_from_slice(&pair.hash.to_le_bytes());
                write_u64(out, pair.older.len() as u64);
                out.extend_from_slice(pair.older);
                out.push(u8::from(pair.step.is_some()));
                out.extend_from_slice(pair.step.unwrap_or_default());
            }
            Self::Sideband(sideband) => {
                out.push(Tag::Sideband as u8);
                write_u32(out, sideband.tick);
                write_u32(out, u32::from(sideband.tag));
                write_u64(out, sideband.bytes.len() as u64);
                out.extend_from_slice(sideband.bytes);
            }
        }
    }
}

/// The tick of the record that starts a chunk of a log. The end of the record may be missing.
#[cfg(feature = "log")]
pub(crate) fn tick_of_start(record: &[u8]) -> Result<u32, StreamError> {
    let (lead, body) = Lead::split(record)?;
    let mut reader = Reader::new(body);
    match lead.tag {
        Tag::Snapshot => {
            read_origin(&mut reader)?;
            read_seq(&mut reader)?;
        }
        Tag::Sideband => {}
        _ => return Err(StreamError::Gap),
    }
    reader.u32()
}

/// The head of a bundle; its steps follow, each as [`write_entry`] writes it.
pub(crate) fn write_bundle_head(out: &mut Vec<u8>, origin: Origin, count: usize) {
    out.push(Tag::Bundle as u8);
    write_origin(out, origin);
    write_u64(out, count as u64);
}

/// A step of a bundle: whether it has a hash, the step, and its payload behind its length.
pub(crate) fn write_entry(out: &mut Vec<u8>, change: &Change<'_>) {
    out.push(u8::from(change.hash.is_some()));
    write_change(out, change);
    write_u64(out, change.payload.len() as u64);
    out.extend_from_slice(change.payload);
}

fn write_change(out: &mut Vec<u8>, change: &Change<'_>) {
    write_u64(out, change.seq);
    write_u32(out, change.tick);
    write_u32(out, change.ticks);
    write_hash(out, change.hash);
}

fn write_origin(out: &mut Vec<u8>, origin: Origin) {
    write_u32(out, u32::from(origin.stream));
    write_u32(out, origin.incarnation);
}

fn write_hash(out: &mut Vec<u8>, hash: Option<u64>) {
    if let Some(hash) = hash {
        out.extend_from_slice(&hash.to_le_bytes());
    }
}

fn flag(hash: Option<u64>) -> u8 {
    if hash.is_some() { HASH } else { 0 }
}

fn read_origin(reader: &mut Reader<'_>) -> Result<Origin, StreamError> {
    let stream = reader.u16()?;
    match reader.u32()? {
        0 => Err(StreamError::OutOfRange),
        incarnation => Ok(Origin {
            stream,
            incarnation,
        }),
    }
}

fn read_seq(reader: &mut Reader<'_>) -> Result<u64, StreamError> {
    match reader.u64()? {
        0 => Err(StreamError::OutOfRange),
        seq => Ok(seq),
    }
}

fn read_hash(reader: &mut Reader<'_>, present: bool) -> Result<Option<u64>, StreamError> {
    present
        .then(|| reader.array().map(u64::from_le_bytes))
        .transpose()
}

/// A step up to its payload.
fn read_change<'a>(reader: &mut Reader<'a>, hashed: bool) -> Result<Change<'a>, StreamError> {
    let change = Change {
        seq: read_seq(reader)?,
        tick: reader.u32()?,
        ticks: reader.u32()?,
        hash: read_hash(reader, hashed)?,
        payload: &[],
    };
    if change.ticks > change.tick {
        return Err(StreamError::OutOfRange);
    }
    Ok(change)
}

fn read_bundle<'a>(
    reader: &mut Reader<'a>,
    limits: &FrameLimits,
) -> Result<Bundle<'a>, StreamError> {
    let origin = read_origin(reader)?;
    let count = reader.length(MAX_BUNDLE_DELTAS, "a bundle")?;
    if count == 0 {
        return Err(StreamError::OutOfRange);
    }
    if reader.left() > MAX_BUNDLE_BYTES {
        return Err(StreamError::TooLarge("a bundle"));
    }
    let mut changes: Vec<Change<'a>> = Vec::with_capacity(count);
    for _ in 0..count {
        let hashed = read_flag(reader)?;
        let mut change = read_change(reader, hashed)?;
        let length = reader.length(limits.max_delta_bytes, "a delta")?;
        change.payload = reader.bytes(length)?;
        if let Some(before) = changes.last()
            && (before.seq.checked_add(1) != Some(change.seq)
                || before.tick.checked_add(change.ticks) != Some(change.tick))
        {
            return Err(StreamError::Gap);
        }
        changes.push(change);
    }
    Ok(Bundle { origin, changes })
}

fn read_pair<'a>(
    reader: &mut Reader<'a>,
    limits: &FrameLimits,
) -> Result<SnapshotPair<'a>, StreamError> {
    let origin = read_origin(reader)?;
    let answers = reader.u64()?;
    let seq = read_seq(reader)?;
    let tick = reader.u32()?;
    let ticks = reader.u32()?;
    let hash = u64::from_le_bytes(reader.array()?);
    if reader.left() > max_pair_bytes(limits).saturating_add(MAX_HEAD_BYTES) {
        return Err(StreamError::TooLarge("a pair of snapshots"));
    }
    let length = reader.length(limits.max_snapshot_bytes, "a snapshot")?;
    let older = reader.bytes(length)?;
    let changed = read_flag(reader)?;
    // Without an older state there is no step either.
    if ticks > tick || (ticks == 0 && changed) {
        return Err(StreamError::OutOfRange);
    }
    Ok(SnapshotPair {
        origin,
        answers,
        seq,
        tick,
        ticks,
        hash,
        older,
        step: changed.then(|| reader.rest()),
    })
}

fn read_flag(reader: &mut Reader<'_>) -> Result<bool, StreamError> {
    match reader.byte()? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(StreamError::Reserved),
    }
}

fn within<'a>(bytes: &'a [u8], limit: usize, what: &'static str) -> Result<&'a [u8], StreamError> {
    if bytes.len() > limit {
        return Err(StreamError::TooLarge(what));
    }
    Ok(bytes)
}

/// Packs the body of the frame that starts at `start` of `out`, if that makes it shorter.
#[cfg(feature = "log-write")]
pub(crate) fn pack(out: &mut Vec<u8>, start: usize, level: i32) -> Result<(), StreamError> {
    let Some((lead, body)) = out.get(start..).and_then(<[u8]>::split_first) else {
        return Ok(());
    };
    let packed = zstd::bulk::compress(body, level)?;
    if packed.len() < body.len() {
        let lead = *lead | PACKED;
        out.truncate(start);
        out.push(lead);
        out.extend_from_slice(&packed);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
