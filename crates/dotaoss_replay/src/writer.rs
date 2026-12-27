//! Writing `.drp` replay files as one Zstandard stream with optional metadata trailers.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use dotaoss_proto::{
    EventKind, LEN_PREFIX, MAX_PAYLOAD_LEN, ReplayHeader, ReplayRecord, ServerMsg, Tick, TickRate,
    WorldView, encode_frame, encode_replay_header,
};
use zstd::stream::write::Encoder;

use crate::limits::{
    DEFAULT_REPLAY_MAX_BYTES, DEFAULT_REPLAY_MAX_UNPACKED_BYTES, END_RESERVE_BYTES, MAX_META_BYTES,
};
use crate::meta::{Profiles, Recorder, with_profiles};

mod keyframe;
pub use keyframe::KEYFRAME_SECONDS;

/// The Zstandard level a replay is written at: a match's records shrink some
/// 87 times, at well under a millisecond of a core per second of play.
const LEVEL: i32 = 3;

/// The Zstandard window, as a power of two: 2 MiB, what level 3 takes for a
/// stream of unknown length, well inside what a player accepts.
const WINDOW_LOG: u32 = 21;

/// The room left for the stream's end on the normal close path.
const CLOSE_MARGIN: u64 = 256 << 10;

/// Zstandard empty last raw block (RFC 8878 §3.1.1.2.1): terminates an already-opened flushed
/// frame cleanly when content checksums are disabled (`include_checksum(false)`).
const ZSTD_EMPTY_LAST_BLOCK: [u8; 3] = [0x01, 0x00, 0x00];

/// Complete minimal valid empty Zstandard frame (RFC 8878 §3.1.1.1: magic + single-segment FCS=0
/// descriptor + 1-byte FCS 0 + empty last raw block), used when a cap triggers before any Zstd
/// frame header bytes have been written to disk.
const ZSTD_EMPTY_FRAME: [u8; 9] = [0x28, 0xB5, 0x2F, 0xFD, 0x20, 0x00, 0x01, 0x00, 0x00];

/// Sink under the Zstandard encoder. Near the size cap it stages the encoder's exact compressed
/// bytes for one candidate record before committing them to the output.
struct GateSink {
    output: Output,
    written: Arc<AtomicU64>,
    /// True once at least one byte of the current Zstandard frame has been written to `output`.
    frame_open: Arc<AtomicBool>,
    staged: Option<Vec<u8>>,
}

impl GateSink {
    fn new(output: Output, written: Arc<AtomicU64>, frame_open: Arc<AtomicBool>) -> Self {
        Self {
            output,
            written,
            frame_open,
            staged: None,
        }
    }

    fn begin_staging(&mut self) {
        self.staged = Some(Vec::new());
    }

    fn take_staged(&mut self) -> Vec<u8> {
        self.staged.take().unwrap_or_default()
    }

    /// Writes non-Zstd bytes (header or trailer) without marking a Zstd frame open.
    fn commit_raw(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.output.write_all(bytes)?;
        self.written
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    /// Writes compressed Zstd frame bytes and marks the active Zstd frame open.
    fn commit(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.output.write_all(bytes)?;
        self.written
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        if !bytes.is_empty() {
            self.frame_open.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    fn flush_output(&mut self) -> std::io::Result<()> {
        self.output.flush()
    }
}

impl Write for GateSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if let Some(staged) = &mut self.staged {
            staged.extend_from_slice(buf);
            return Ok(buf.len());
        }
        let n = self.output.write(buf)?;
        self.written.fetch_add(n as u64, Ordering::Relaxed);
        if n > 0 {
            self.frame_open.store(true, Ordering::Relaxed);
        }
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if self.staged.is_some() {
            Ok(())
        } else {
            self.output.flush()
        }
    }
}

type SharedBytes = Arc<Mutex<Vec<u8>>>;

enum Output {
    File(BufWriter<File>),
    Memory(SharedBytes),
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::File(file) => file.write(bytes),
            Self::Memory(output) => {
                output
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .extend_from_slice(bytes);
                Ok(bytes.len())
            }
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::File(file) => file.flush(),
            Self::Memory(_) => Ok(()),
        }
    }
}

enum MetaTarget {
    File(PathBuf),
    Memory(SharedBytes),
}

/// Where the metadata of the match goes: its recorder, and the file it is written to.
struct Meta {
    recorder: Recorder,
    target: Option<MetaTarget>,
}

/// Outcome of attempting to write one record into the Zstandard stream.
enum WriteStep {
    /// Stream was already closed, or just closed cleanly at a size cap before this record.
    Closed,
    /// Record was fed to the encoder (or failed on an I/O write/flush).
    Written(Result<(), String>),
    /// Record failed encoding/framing before touching the encoder; stream was closed cleanly.
    Rejected,
}

/// What a replay's trailer may take at most, set aside under a size cap.
pub const TRAILER_RESERVE: u64 =
    (MAX_META_BYTES + END_RESERVE_BYTES + crate::trailer::OVERHEAD) as u64;

const _: () = assert!(DEFAULT_REPLAY_MAX_BYTES >= CLOSE_MARGIN + TRAILER_RESERVE);

/// Summary returned by [`ReplayWriter::finish_with_stats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReplayWriteStats {
    /// Whether any records were omitted due to a size cap or write error.
    pub truncated: bool,
    /// Total bytes written to the `.drp` file (compressed stream plus optional trailer).
    pub compressed_bytes: u64,
    /// Total uncompressed framed record bytes fed into the Zstandard stream.
    pub unpacked_bytes: u64,
}

/// The compressed replay and its standalone metadata from a buffered recording.
pub struct ReplayBuffers {
    /// Compressed records followed by the optional metadata trailer.
    pub replay: Vec<u8>,
    /// Standalone metadata for the full recorded match.
    pub meta: Vec<u8>,
}

/// Appends [`ReplayRecord`] frames to a `.drp` file, as one Zstandard stream, and runs the
/// metadata recorder over the same records: its file is written at the end to `--meta`, and
/// with `trailer` it is carried at the end of the replay (see [`crate::trailer`]). The
/// recorder goes on when the replay stops at its cap. A capped trailer describes only the
/// recorded prefix; a separate `--meta` file describes the full match at final shutdown.
/// A trailer that cannot fit the whole-file cap is omitted with a warning.
///
/// Recording stops, with a line on stderr, when a write fails or the file nears its size cap;
/// the match goes on. At the cap the stream is closed whole, so the replay plays up to the
/// last record it holds. [`ReplayWriter::finish`] tells whether records were left out.
pub struct ReplayWriter {
    out: Option<Encoder<'static, GateSink>>,
    written: Arc<AtomicU64>,
    frame_open: Arc<AtomicBool>,
    /// Unpacked frame bytes written into the stream so far.
    unpacked: u64,
    /// Unpacked bytes fed into the encoder since the last flush.
    buffered_unpacked: u64,
    /// The stream's size cap in bytes: the file's, less the room its trailer may take.
    max_bytes: u64,
    /// The unpacked stream's byte cap, so even a highly compressible match never writes past
    /// what a reader unpacks.
    max_unpacked_bytes: u64,
    /// The whole-file cap, including its optional trailer.
    file_max_bytes: u64,
    truncated: bool,
    last_error: Option<String>,
    meta: Option<Meta>,
    trailer: bool,
    profiles: Option<Profiles>,
    buffers: Option<(SharedBytes, SharedBytes)>,
    frame_buf: Vec<u8>,
    /// What a viewer starting at the next keyframe needs.
    join: keyframe::Join,
    /// The match's ticks per second, from its start.
    tick_rate: Option<TickRate>,
    /// The tick after whose snapshot the next keyframe starts; none before the first snapshot.
    next_keyframe: Option<Tick>,
    /// A keyframe due after the records of this tick: it starts with the first record of a
    /// later tick, so every record of its tick stays before it.
    keyframe_due: Option<Tick>,
    /// Whether to buffer join state and split Zstandard frames for 30-second seek keyframes.
    emit_keyframes: bool,
}

impl ReplayWriter {
    /// Creates or truncates the file and starts it with this build's raw 40-byte
    /// replay preamble (`DOTAOSSR || BUILD_ID`); an error names the path. The file is closed before
    /// it grows past `max_bytes`, or past [`DEFAULT_REPLAY_MAX_BYTES`] when none is given: every
    /// replay stays within what a player reads.
    pub fn create(path: &Path, max_bytes: Option<u64>) -> std::io::Result<ReplayWriter> {
        ReplayWriter::open(Some(path), max_bytes, None, false)
    }

    /// A writer for the files a match is asked to leave: the replay, the metadata file, either or
    /// none; the metadata is recorded whenever either is asked for, and `trailer` also carries
    /// it at the end of the replay. An error names the path.
    pub fn open(
        replay: Option<&Path>,
        max_bytes: Option<u64>,
        meta: Option<&Path>,
        trailer: bool,
    ) -> std::io::Result<ReplayWriter> {
        Self::open_with_profiles(replay, max_bytes, meta, trailer, None)
    }

    /// Launch provenance enriches metadata; the caller still decides whether to write a trailer.
    pub fn open_with_profiles(
        replay: Option<&Path>,
        max_bytes: Option<u64>,
        meta: Option<&Path>,
        trailer: bool,
        profiles: Option<Profiles>,
    ) -> std::io::Result<ReplayWriter> {
        if let Some(path) = meta {
            // Refused now rather than when the match is over.
            File::create(path).map_err(|error| {
                std::io::Error::new(error.kind(), format!("meta {}: {error}", path.display()))
            })?;
        }
        let replay = replay
            .map(|path| {
                File::create(path)
                    .map(|file| BufWriter::with_capacity(64 * 1024, file))
                    .map(Output::File)
                    .map_err(|error| {
                        std::io::Error::new(
                            error.kind(),
                            format!("replay {}: {error}", path.display()),
                        )
                    })
            })
            .transpose()?;
        let meta = meta.map(|path| MetaTarget::File(path.to_owned()));
        Self::with_output(replay, max_bytes, meta, trailer, true, true, profiles)
    }

    /// Starts a compressed `.drp` replay on an already-opened file (for example, a temporary file
    /// created before an atomic rename into place).
    pub fn from_file(
        file: File,
        max_bytes: Option<u64>,
        trailer: bool,
        keyframes: bool,
    ) -> std::io::Result<Self> {
        let output = Output::File(BufWriter::with_capacity(64 * 1024, file));
        Self::with_output(
            Some(output),
            max_bytes,
            None,
            trailer,
            trailer,
            keyframes,
            None,
        )
    }

    /// Starts a compressed replay (and, when `trailer` is true, a standalone metadata sidecar) in
    /// memory, keeping 30-second seek keyframes intact. When `trailer` is false, metadata
    /// recording is skipped (no embedded trailer and `ReplayBuffers::meta` is empty).
    pub fn buffered(max_bytes: Option<u64>, trailer: bool) -> std::io::Result<Self> {
        Self::buffered_with_keyframes(max_bytes, trailer, true)
    }

    /// Starts a compressed replay in memory with explicit control over both metadata (`trailer`)
    /// and 30-second seek keyframe buffering (`keyframes`). When `trailer` is false, metadata
    /// recording is skipped (no embedded trailer and `ReplayBuffers::meta` is empty). Passing
    /// `keyframes = false` skips `join` snapshot cloning and multi-frame splits for bulk streaming
    /// conversion.
    pub fn buffered_with_keyframes(
        max_bytes: Option<u64>,
        trailer: bool,
        keyframes: bool,
    ) -> std::io::Result<Self> {
        let (replay, meta) = (SharedBytes::default(), SharedBytes::default());
        let meta_target = trailer.then(|| MetaTarget::Memory(meta.clone()));
        let mut writer = Self::with_output(
            Some(Output::Memory(replay.clone())),
            max_bytes,
            meta_target,
            trailer,
            trailer,
            keyframes,
            None,
        )?;
        writer.buffers = Some((replay, meta));
        Ok(writer)
    }

    fn with_output(
        replay: Option<Output>,
        max_bytes: Option<u64>,
        meta: Option<MetaTarget>,
        trailer: bool,
        record_meta: bool,
        emit_keyframes: bool,
        profiles: Option<Profiles>,
    ) -> std::io::Result<Self> {
        let mut writer = ReplayWriter::disabled();
        writer.profiles = profiles;
        let has_replay = replay.is_some();
        if let Some(output) = replay {
            let written = Arc::new(AtomicU64::new(0));
            let frame_open = Arc::new(AtomicBool::new(false));
            let mut sink = GateSink::new(output, Arc::clone(&written), Arc::clone(&frame_open));
            sink.commit_raw(&encode_replay_header(ReplayHeader::current(
                dotaoss_core::BUILD_ID,
            )))?;
            let mut encoder = Encoder::new(sink, LEVEL)?;
            encoder.window_log(WINDOW_LOG)?;
            encoder.include_checksum(false)?;
            writer.out = Some(encoder);
            writer.written = written;
            writer.frame_open = frame_open;
            // The trailer is written after the stream, inside the cap.
            let max = max_bytes.unwrap_or(DEFAULT_REPLAY_MAX_BYTES);
            writer.file_max_bytes = max;
            writer.max_bytes = if trailer {
                max.saturating_sub(TRAILER_RESERVE).max(max / 2)
            } else {
                max
            };
        }
        if (record_meta && has_replay) || meta.is_some() {
            writer.meta = Some(Meta {
                recorder: Recorder::new(),
                target: meta,
            });
        }
        writer.trailer = trailer && has_replay;
        writer.emit_keyframes = emit_keyframes && has_replay;
        Ok(writer)
    }

    /// A writer that records nothing.
    pub fn disabled() -> ReplayWriter {
        ReplayWriter {
            out: None,
            written: Arc::new(AtomicU64::new(0)),
            frame_open: Arc::new(AtomicBool::new(false)),
            unpacked: 0,
            buffered_unpacked: 0,
            max_bytes: DEFAULT_REPLAY_MAX_BYTES,
            max_unpacked_bytes: DEFAULT_REPLAY_MAX_UNPACKED_BYTES,
            file_max_bytes: DEFAULT_REPLAY_MAX_BYTES,
            truncated: false,
            last_error: None,
            meta: None,
            trailer: false,
            profiles: None,
            buffers: None,
            frame_buf: Vec::new(),
            join: keyframe::Join::default(),
            tick_rate: None,
            next_keyframe: None,
            keyframe_due: None,
            emit_keyframes: false,
        }
    }

    /// Sets the recording provenance written into match metadata. Must be called before recording
    /// `MatchStart`. Defaults to [`crate::meta::Origin::LiveServer`].
    pub fn set_origin(&mut self, origin: crate::meta::Origin) {
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder.set_origin(origin);
        }
    }

    /// Sets the 64-bit simulation/rules identity written into [`crate::meta::MetaRecord::RulesIdentity`].
    /// Must be called before recording `MatchStart`. Defaults to `dotaoss_core::BUILD_FINGERPRINT`;
    /// simulation hosts pass `dotaoss_world::SIM_FINGERPRINT`.
    pub fn set_rules_identity(&mut self, identity: u64) {
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder.set_rules_identity(identity);
        }
    }

    /// Records an observed Dota transport target alongside the converted timeline tick.
    pub fn record_dota_highlight(&mut self, tick: u32, demo_tick: u32) {
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder.dota_highlight(tick, demo_tick);
        }
    }

    /// Records the name a Dota demo gives one side (0 Radiant, 1 Dire) after the converted
    /// `MatchStart`; an empty or overlong name is left out.
    pub fn record_dota_team_name(&mut self, team: u8, name: String) {
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder.dota_team_name(team, name);
        }
    }

    /// Records a unified draft metadata entry (`DraftOpened`, `DraftStep`, or `DraftPhase`) into
    /// the companion metadata stream. Shared by live servers and replay converters via
    /// [`crate::draft`].
    pub fn record_draft_meta(&mut self, record: crate::meta::MetaRecord) {
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder.draft_meta(record);
        }
    }

    /// Records the demo's team showcase facts after the converted `MatchStart`.
    pub fn record_dota_showcase(&mut self, showcase: crate::meta::DotaShowcase) {
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder.dota_showcase(showcase);
        }
    }

    /// Records a cosmetic worn when a Dota demo entered its team showcase.
    pub fn record_dota_showcase_wearable(
        &mut self,
        slot: u8,
        equip_slot: u32,
        item_def: u32,
        style: Option<u32>,
    ) {
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder
                .dota_showcase_wearable(slot, equip_slot, item_def, style);
        }
    }

    /// Whether the writer has closed its stream early due to a cap or write error.
    pub fn is_truncated(&self) -> bool {
        self.truncated
    }

    /// First cap or write error that stopped the replay stream, if any.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    fn record_error(&mut self, cause: impl Into<String>) {
        if self.last_error.is_none() {
            self.last_error = Some(cause.into());
        }
    }

    /// Whether records still go into a stream: a disabled or closed writer drops them, so
    /// what only a record needs is not worth working out.
    pub fn takes_records(&self) -> bool {
        self.out.is_some()
    }

    /// Bytes written to the replay file so far.
    pub fn written_bytes(&self) -> u64 {
        self.written.load(Ordering::Relaxed)
    }

    /// Uncompressed framed record bytes fed into the stream so far.
    pub fn unpacked_bytes(&self) -> u64 {
        self.unpacked
    }

    /// Appends one record.
    pub fn record(&mut self, record: &ReplayRecord) {
        if let ReplayRecord::Msg(ServerMsg::MatchStart { info }) = record {
            let rate = match info.tick_rate() {
                Err(error) => {
                    tracing::warn!(%error, "replay stopped due to invalid tick rate");
                    self.record_error(format!("invalid tick rate: {error}"));
                    self.close_at_cap();
                    return;
                }
                Ok(rate) => rate,
            };
            if self.tick_rate.is_some_and(|previous| previous != rate) {
                tracing::warn!("replay stopped because the match tick rate changed");
                self.record_error("the match tick rate changed");
                self.close_at_cap();
                return;
            }
            self.tick_rate = Some(rate);
        }
        if self.emit_keyframes
            && let Some(tick) = record.step_tick()
        {
            self.keyframe_before(tick);
        }
        let step = self.write(record);
        if !matches!(step, WriteStep::Rejected)
            && let Some(meta) = self.meta.as_mut()
        {
            meta.recorder.push(record);
        }
        if let WriteStep::Written(written) = step {
            let recorded = written.is_ok();
            self.after_write(written);
            if !recorded || !self.emit_keyframes {
                return;
            }
            if let ReplayRecord::Msg(ServerMsg::Spectate(rec)) = record {
                self.join.observe_snapshot(self.frame_buf.clone());
                self.schedule_keyframe(rec.tick);
            } else if let ReplayRecord::Msg(ServerMsg::Tick(rec)) = record {
                self.join.observe_snapshot(self.frame_buf.clone());
                self.schedule_keyframe(rec.tick);
            } else {
                self.join.observe(record, &self.frame_buf);
            }
        }
    }

    /// Appends an atomic spectate record: the frame it was encoded to, written without encoding it
    /// again (the bytes [`ReplayWriter::record`] would write for it), and the view and events the
    /// metadata recorder reads.
    pub fn record_spectate(
        &mut self,
        tick: Tick,
        view: &WorldView,
        events: &[EventKind],
        frame: &[u8],
    ) {
        if self.emit_keyframes {
            self.keyframe_before(tick);
        }
        let step = self.record_msg_frame(frame);
        if !matches!(step, WriteStep::Rejected)
            && let Some(meta) = self.meta.as_mut()
        {
            meta.recorder.spectate(tick, view, events);
        }
        if let WriteStep::Written(written) = step {
            let recorded = written.is_ok();
            self.after_write(written);
            if recorded
                && self.emit_keyframes
                && let Some((head, payload)) = msg_record_frame(frame)
            {
                self.join.observe_snapshot([&head[..], payload].concat());
                self.schedule_keyframe(tick);
            }
        }
    }

    /// Makes a keyframe due after the records of the snapshot of `tick` once
    /// [`KEYFRAME_SECONDS`] passed since the last one (or the first snapshot).
    fn schedule_keyframe(&mut self, tick: Tick) {
        let Some(rate) = self.tick_rate else { return };
        if let Some(due) = self.next_keyframe {
            if tick < due {
                return;
            }
            self.keyframe_due = Some(tick);
        }
        self.next_keyframe = tick.after(rate.ticks(keyframe::INTERVAL));
    }

    /// Starts the keyframe due, if any, before a record of `next_tick`: once its tick is over.
    fn keyframe_before(&mut self, next_tick: Tick) {
        if let Some(tick) = self.keyframe_due.filter(|tick| next_tick > *tick) {
            self.keyframe_due = None;
            self.start_keyframe(tick);
        }
    }

    /// Starts a new Zstandard frame with a keyframe of `tick`, whose records are all written.
    fn start_keyframe(&mut self, tick: Tick) {
        if self.out.is_none() {
            return;
        }
        let Some(records) = self.join.records(tick) else {
            return;
        };
        let mut head = Vec::new();
        let keyframe = ReplayRecord::Keyframe {
            tick,
            records: u32::try_from(records.len()).unwrap_or(u32::MAX),
        };
        if encode_frame(&keyframe, &mut head).is_err() {
            return;
        }
        let offset = match self.start_frame() {
            Ok(offset) => offset,
            Err(error) => {
                tracing::warn!(%error, "replay stopped while starting keyframe");
                self.record_error(error.to_string());
                self.out = None;
                self.truncated = true;
                return;
            }
        };
        let mut parts: Vec<&[u8]> = Vec::with_capacity(records.len() + 1);
        parts.push(&head);
        parts.extend(records.iter().map(Vec::as_slice));
        match self.write_parts(&parts) {
            Some(Ok(())) => {
                if let Some(meta) = self.meta.as_mut() {
                    meta.recorder.keyframe(tick.index(), offset);
                }
                self.after_write(Ok(()));
            }
            Some(Err(error)) => self.after_write(Err(error)),
            None => {}
        }
    }

    /// Ends the open Zstandard frame and opens the next one, its header already on disk so the
    /// frame is whole however soon the stream is closed; the byte it starts at.
    fn start_frame(&mut self) -> std::io::Result<u64> {
        let Some(encoder) = self.out.take() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "replay stream is closed",
            ));
        };
        let sink = encoder.finish()?;
        self.frame_open.store(false, Ordering::Relaxed);
        let offset = self.written.load(Ordering::Relaxed);
        let mut encoder = Encoder::new(sink, LEVEL)?;
        encoder.window_log(WINDOW_LOG)?;
        encoder.include_checksum(false)?;
        encoder.flush()?;
        self.buffered_unpacked = 0;
        self.out = Some(encoder);
        Ok(offset)
    }

    /// Writes a record into the open stream; closes the stream cleanly if encoding fails before
    /// touching the encoder, or when the record would exceed a size cap.
    fn write(&mut self, record: &ReplayRecord) -> WriteStep {
        if self.out.is_none() {
            return WriteStep::Closed;
        }
        let mut frame = std::mem::take(&mut self.frame_buf);
        frame.clear();
        if let Err(error) = encode_frame(record, &mut frame) {
            self.frame_buf = frame;
            tracing::warn!(%error, "replay stopped while encoding record");
            self.record_error(error.to_string());
            self.close_at_cap();
            return WriteStep::Rejected;
        }
        let step = match self.write_parts(&[&frame]) {
            Some(res) => WriteStep::Written(res),
            None => WriteStep::Closed,
        };
        self.frame_buf = frame;
        step
    }

    /// Writes the [`ReplayRecord::Msg`] carrying the server message an encoded frame holds,
    /// without encoding the message again; as [`ReplayWriter::write`].
    fn record_msg_frame(&mut self, frame: &[u8]) -> WriteStep {
        if self.out.is_none() {
            return WriteStep::Closed;
        }
        let Some((head, payload)) = msg_record_frame(frame) else {
            let len = frame.len();
            tracing::warn!(
                frame_bytes = len,
                "replay stopped because encoded frame holds no record"
            );
            self.record_error(format!("a frame of {len} bytes holds no record"));
            self.close_at_cap();
            return WriteStep::Rejected;
        };
        match self.write_parts(&[&head, payload]) {
            Some(res) => WriteStep::Written(res),
            None => WriteStep::Closed,
        }
    }

    /// Writes `parts` into the open Zstandard stream if they stay strictly within both the
    /// unpacked and compressed caps; otherwise closes the stream cleanly before them.
    fn write_parts(&mut self, parts: &[&[u8]]) -> Option<Result<(), String>> {
        let next_bytes: u64 = parts.iter().map(|part| part.len() as u64).sum();
        if self.unpacked.saturating_add(next_bytes) > self.max_unpacked_bytes {
            let max = self.max_unpacked_bytes;
            tracing::warn!(
                max_unpacked_bytes = max,
                "replay closed at unpacked size cap"
            );
            self.record_error(format!("unpacked size cap of {max} bytes reached"));
            self.close_at_cap();
            return None;
        }
        let pending = self.buffered_unpacked.saturating_add(next_bytes);
        let bound = usize::try_from(pending).map_or(u64::MAX, |bytes| {
            zstd::zstd_safe::compress_bound(bytes) as u64
        });
        let end_len = ZSTD_EMPTY_LAST_BLOCK.len() as u64;
        if self
            .written
            .load(Ordering::Relaxed)
            .saturating_add(bound)
            .saturating_add(end_len)
            <= self.max_bytes
        {
            return Some(self.write_fast(parts, next_bytes));
        }
        self.write_staged(parts, next_bytes)
    }

    fn write_fast(&mut self, parts: &[&[u8]], next_bytes: u64) -> Result<(), String> {
        let Some(out) = self.out.as_mut() else {
            return Err("replay stream is closed".to_owned());
        };
        for part in parts {
            out.write_all(part).map_err(|error| error.to_string())?;
        }
        self.buffered_unpacked = self.buffered_unpacked.saturating_add(next_bytes);
        self.unpacked = self.unpacked.saturating_add(next_bytes);
        Ok(())
    }

    /// Flushes prior data to disk on an exact Zstandard block boundary, compresses `parts`
    /// through the live encoder into a staging buffer, and commits them only if the exact
    /// on-disk size plus closing block stays within [`Self::max_bytes`].
    fn write_staged(&mut self, parts: &[&[u8]], next_bytes: u64) -> Option<Result<(), String>> {
        let out = self.out.as_mut()?;
        if self.buffered_unpacked > 0 {
            if let Err(error) = out.flush() {
                return Some(Err(error.to_string()));
            }
            self.buffered_unpacked = 0;
        }
        let on_disk = self.written.load(Ordering::Relaxed);
        out.get_mut().begin_staging();
        let staged_res = parts
            .iter()
            .try_for_each(|part| out.write_all(part))
            .and_then(|()| out.flush());
        let staged = out.get_mut().take_staged();
        if let Err(error) = staged_res {
            return Some(Err(error.to_string()));
        }
        let end_len = ZSTD_EMPTY_LAST_BLOCK.len() as u64;
        let total = on_disk
            .saturating_add(staged.len() as u64)
            .saturating_add(end_len);
        if total <= self.max_bytes {
            let committed = out
                .get_mut()
                .commit(&staged)
                .map_err(|error| error.to_string());
            if committed.is_ok() {
                self.unpacked = self.unpacked.saturating_add(next_bytes);
            }
            return Some(committed);
        }
        let max = self.max_bytes;
        tracing::warn!(max_bytes = max, "replay closed at compressed size cap");
        self.record_error(format!("size cap of {max} bytes reached"));
        self.close_at_cap_flushed();
        None
    }

    /// Stops recording when a write failed (the stream cannot be closed then) and closes the
    /// stream whole when the file is at its cap.
    fn after_write(&mut self, written: Result<(), String>) {
        if let Err(error) = written {
            tracing::warn!(%error, "replay stopped after write failure");
            self.record_error(error);
            self.out = None;
            self.truncated = true;
            return;
        }
        let end_len = ZSTD_EMPTY_LAST_BLOCK.len() as u64;
        if self.written.load(Ordering::Relaxed).saturating_add(end_len) >= self.max_bytes {
            let max = self.max_bytes;
            tracing::warn!(max_bytes = max, "replay closed at compressed size cap");
            self.record_error(format!("size cap of {max} bytes reached"));
            self.close_at_cap();
        }
    }

    fn prefix_meta(&self) -> Option<Vec<u8>> {
        self.meta
            .as_ref()
            .filter(|meta| self.trailer && meta.recorder.has_match_start())
            .map(|meta| self.enrich(meta.recorder.clone().finish()))
    }

    fn close_at_cap(&mut self) {
        let prefix = self.prefix_meta();
        self.close_stream(prefix.as_deref());
        self.truncated = true;
    }

    /// Terminates an already-flushed on-disk Zstandard frame without committing rejected staged
    /// encoder state, then writes the optional prefix trailer if it fits `file_max_bytes`.
    fn close_at_cap_flushed(&mut self) {
        let prefix = self.prefix_meta();
        let Some(mut out) = self.out.take() else {
            self.truncated = true;
            return;
        };
        let sink = out.get_mut();
        let done = (|| -> std::io::Result<()> {
            if self.frame_open.load(Ordering::Relaxed) {
                sink.commit_raw(&ZSTD_EMPTY_LAST_BLOCK)?;
                self.frame_open.store(false, Ordering::Relaxed);
            } else if self
                .written
                .load(Ordering::Relaxed)
                .saturating_add(ZSTD_EMPTY_FRAME.len() as u64)
                <= self.file_max_bytes
            {
                sink.commit_raw(&ZSTD_EMPTY_FRAME)?;
            }
            self.append_trailer(sink, prefix.as_deref())?;
            sink.flush_output()
        })();
        drop(out);
        if let Err(error) = done {
            tracing::warn!(%error, "failed to write replay end");
            self.record_error(error.to_string());
        }
        self.truncated = true;
    }

    /// Ends the stream and flushes everything to disk; whether records were left out.
    pub fn finish(mut self) -> bool {
        self.end();
        self.truncated
    }

    /// Ends the stream and flushes everything to disk, returning the first truncation, stream
    /// write, or metadata sidecar write error.
    pub fn finish_checked(mut self) -> Result<(), String> {
        self.end();
        if self.truncated || self.last_error.is_some() {
            Err(self
                .last_error
                .take()
                .unwrap_or_else(|| "recording cap reached or write failed".to_owned()))
        } else {
            Ok(())
        }
    }

    /// Ends the stream and flushes everything to disk, returning final byte counts and truncation
    /// state.
    pub fn finish_with_stats(mut self) -> ReplayWriteStats {
        self.end();
        self.stats()
    }

    /// Ends a buffered stream and returns its bytes and counts.
    pub fn finish_buffered(mut self) -> (ReplayWriteStats, Option<ReplayBuffers>) {
        self.end();
        let stats = self.stats();
        let buffers = self.buffers.take().map(|(replay, meta)| {
            let take = |buffer: SharedBytes| match Arc::try_unwrap(buffer) {
                Ok(mutex) => mutex
                    .into_inner()
                    .unwrap_or_else(std::sync::PoisonError::into_inner),
                Err(shared) => {
                    debug_assert!(false, "finished ReplayWriter should solely own its buffer");
                    tracing::warn!("finished replay writer buffer still shared");
                    std::mem::take(
                        &mut *shared
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner),
                    )
                }
            };
            ReplayBuffers {
                replay: take(replay),
                meta: take(meta),
            }
        });
        (stats, buffers)
    }

    fn stats(&self) -> ReplayWriteStats {
        ReplayWriteStats {
            truncated: self.truncated,
            compressed_bytes: self.written.load(Ordering::Relaxed),
            unpacked_bytes: self.unpacked,
        }
    }

    fn end(&mut self) {
        let meta = self
            .meta
            .take()
            .map(|meta| (self.enrich(meta.recorder.finish()), meta.target));
        self.close_stream(meta.as_ref().map(|(bytes, _)| bytes.as_slice()));
        match meta {
            Some((bytes, Some(MetaTarget::File(path)))) => {
                if let Err(error) = std::fs::write(&path, bytes) {
                    tracing::warn!(
                        path = %path.display(),
                        %error,
                        "failed to write replay metadata file"
                    );
                    self.record_error(format!("failed to write meta: {error}"));
                }
            }
            Some((bytes, Some(MetaTarget::Memory(target)))) => {
                *target
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = bytes;
            }
            _ => {}
        }
    }

    fn enrich(&self, bytes: Vec<u8>) -> Vec<u8> {
        let Some(profiles) = &self.profiles else {
            return bytes;
        };
        match with_profiles(&bytes, profiles) {
            Some(enriched) => enriched,
            None => {
                if !bytes.is_empty() {
                    tracing::warn!("public profile provenance could not fit replay metadata");
                }
                bytes
            }
        }
    }

    fn append_trailer(&self, sink: &mut GateSink, meta: Option<&[u8]>) -> std::io::Result<()> {
        let Some(trailer) = meta
            .filter(|_| self.trailer)
            .and_then(crate::trailer::frame)
        else {
            return Ok(());
        };
        let size = self
            .written
            .load(Ordering::Relaxed)
            .saturating_add(trailer.len() as u64);
        if size <= self.file_max_bytes {
            sink.commit_raw(&trailer)?;
        } else {
            tracing::warn!(
                file_max_bytes = self.file_max_bytes,
                "replay trailer exceeds file size cap; keeping recorded stream only"
            );
        }
        Ok(())
    }

    /// Closes the stream once. Its optional trailer has the metadata of this exact prefix.
    fn close_stream(&mut self, meta: Option<&[u8]>) {
        let Some(out) = self.out.take() else {
            return;
        };
        let done = out.finish().and_then(|mut sink| {
            sink.flush_output()?;
            self.append_trailer(&mut sink, meta)?;
            sink.flush_output()
        });
        if let Err(error) = done {
            tracing::warn!(%error, "failed to write replay end");
            self.record_error(error.to_string());
            self.truncated = true;
        }
    }
}

/// The variant index of [`ReplayRecord::Msg`], the first of the enum: postcard
/// writes it as a one-byte varint ahead of the message it carries.
const MSG_RECORD: u8 = 0;

/// The frame of the [`ReplayRecord::Msg`] carrying the message of a
/// [`ServerMsg`](dotaoss_proto::ServerMsg) frame, as the head to write before the
/// message's payload and that payload. None for a frame cut short or one whose
/// record would be over [`MAX_PAYLOAD_LEN`].
pub fn msg_record_frame(frame: &[u8]) -> Option<([u8; LEN_PREFIX + 1], &[u8])> {
    let payload = frame.get(LEN_PREFIX..)?;
    let len = payload.len() + 1;
    if len > MAX_PAYLOAD_LEN {
        return None;
    }
    let mut head = [MSG_RECORD; LEN_PREFIX + 1];
    head[..LEN_PREFIX].copy_from_slice(&u32::try_from(len).ok()?.to_le_bytes());
    Some((head, payload))
}

/// A writer let go without [`ReplayWriter::finish`] (a lobby abandoned, a
/// panic unwinding) still ends its stream, so the file unpacks.
impl Drop for ReplayWriter {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use dotaoss_proto::{EventKind, ReplayRecord, ServerMsg, encode_frame_to_vec};

    use super::*;

    fn match_info() -> dotaoss_proto::MatchInfo {
        let rules = dotaoss_core::solo_mid_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID));
        dotaoss_proto::MatchInfo {
            match_id: 1,
            map: dotaoss_core::DOTA_ID,
            map_edition: dotaoss_proto::MapEdition::From7023,
            tick_rate: 30,
            mode: dotaoss_proto::TickMode::Realtime,
            picks: Vec::new(),
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            neutral_items: false,
            rules,
        }
    }

    fn unpack_zstd_prefix(path: &Path) -> Vec<u8> {
        let mut file = File::open(path).expect("file");
        let mut header = [0u8; dotaoss_proto::REPLAY_HEADER_LEN];
        std::io::Read::read_exact(&mut file, &mut header).expect("header");
        assert_eq!(
            header,
            encode_replay_header(ReplayHeader::current(dotaoss_core::BUILD_ID))
        );
        let mut decoder = zstd::stream::read::Decoder::new(file).expect("decoder");
        let mut out = Vec::new();
        std::io::Read::read_to_end(&mut decoder, &mut out).expect("zstd unpack");
        out
    }

    #[test]
    fn buffered_writer_matches_file_bytes_and_counts_even_at_the_cap() {
        let prefix = std::env::temp_dir().join(format!("dotaoss-buffered-{}", std::process::id()));
        let drp = prefix.with_extension("drp");
        let meta = prefix.with_extension("meta");
        for cap in [None, Some(32)] {
            let mut file =
                ReplayWriter::open(Some(&drp), cap, Some(&meta), true).expect("file writer");
            let mut buffer = ReplayWriter::buffered(cap, true).expect("buffer writer");
            let match_start = ReplayRecord::Msg(ServerMsg::MatchStart {
                info: Box::new(match_info()),
            });
            let snapshot =
                ReplayRecord::Msg(ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord {
                    tick: Tick::new(5400),
                    view: WorldView {
                        tick: Tick::new(5400),
                        ..Default::default()
                    },
                    events: Vec::new(),
                })));
            for writer in [&mut file, &mut buffer] {
                writer.record(&match_start);
                writer.record(&snapshot);
            }
            let file_stats = file.finish_with_stats();
            let (buffer_stats, bytes) = buffer.finish_buffered();
            let bytes = bytes.expect("memory artifacts");
            assert_eq!(file_stats, buffer_stats);
            assert_eq!(std::fs::read(&drp).expect("replay bytes"), bytes.replay);
            assert_eq!(std::fs::read(&meta).expect("metadata bytes"), bytes.meta);
        }
        std::fs::remove_file(drp).expect("remove replay fixture");
        std::fs::remove_file(meta).expect("remove meta fixture");
    }

    /// A capped replay stops its stream short of the cap by the room the
    /// longest trailer a recorder may write takes, so the file with its
    /// trailer stays within the cap.
    #[test]
    fn the_longest_trailer_fits_the_room_a_capped_replay_leaves_it() {
        let longest = vec![0u8; MAX_META_BYTES + END_RESERVE_BYTES];
        let trailer = crate::trailer::frame(&longest).expect("the longest file a trailer takes");
        assert!(trailer.len() as u64 <= TRAILER_RESERVE);
    }

    /// A writer given no size cap still keeps the replay within what every player reads.
    #[test]
    fn a_replay_without_a_size_cap_is_held_to_the_default_bounds() {
        let path = std::env::temp_dir().join(format!(
            "dotaoss-replay-default-caps-{}.drp",
            std::process::id()
        ));
        let writer = ReplayWriter::create(&path, None).expect("writer");
        let bounds = (
            writer.max_bytes,
            writer.max_unpacked_bytes,
            writer.file_max_bytes,
        );
        writer.finish();
        std::fs::remove_file(&path).expect("remove fixture");
        assert_eq!(
            bounds,
            (
                DEFAULT_REPLAY_MAX_BYTES,
                DEFAULT_REPLAY_MAX_UNPACKED_BYTES,
                DEFAULT_REPLAY_MAX_BYTES
            )
        );
    }

    #[test]
    fn a_replay_past_its_unpacked_cap_closes_whole() {
        let path = std::env::temp_dir().join(format!(
            "dotaoss-replay-unpacked-cap-{}.drp",
            std::process::id()
        ));
        let mut writer = ReplayWriter::create(&path, Some(16 << 20)).expect("writer");
        let header_bytes = writer.unpacked;
        let event = ReplayRecord::Msg(ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord {
            tick: Tick::new(1),
            view: WorldView {
                tick: Tick::new(1),
                ..Default::default()
            },
            events: Vec::new(),
        })));
        let event_len = encode_frame_to_vec(&event).expect("encodes").len() as u64;
        // Room for the header and one event, not two.
        writer.max_unpacked_bytes = header_bytes + event_len;
        writer.record(&event);
        assert!(!writer.truncated, "exact cap still fits");
        writer.record(&event);
        assert!(
            writer.truncated,
            "passing the unpacked cap closes the stream"
        );
        assert!(writer.out.is_none());
        let stats = writer.finish_with_stats();
        assert!(stats.truncated);
        let unpacked = unpack_zstd_prefix(&path);
        std::fs::remove_file(&path).expect("remove temp replay");
        assert_eq!(unpacked.len() as u64, header_bytes + event_len);
        assert_eq!(stats.unpacked_bytes, header_bytes + event_len);
    }

    /// When a trailer does not fit inside `file_max_bytes`, the writer omits it and keeps the
    /// recorded stream valid within the whole-file cap.
    #[test]
    fn a_trailer_that_does_not_fit_the_whole_file_cap_is_omitted() {
        let path = std::env::temp_dir().join(format!(
            "dotaoss-replay-omit-trailer-{}.drp",
            std::process::id()
        ));
        let mut writer =
            ReplayWriter::open(Some(&path), Some(64 << 10), None, true).expect("writer");
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(match_info()),
        }));
        Write::flush(writer.out.as_mut().expect("open")).expect("flush");
        let stream_end = writer
            .written
            .load(Ordering::Relaxed)
            .saturating_add(ZSTD_EMPTY_LAST_BLOCK.len() as u64);
        writer.file_max_bytes = stream_end;
        writer.finish();
        let size = std::fs::metadata(&path).expect("metadata").len();
        assert!(size <= stream_end, "{size} > {stream_end}");
        let trailer =
            crate::trailer::find(&mut File::open(&path).expect("file")).expect("trailer scan");
        let unpacked = unpack_zstd_prefix(&path);
        std::fs::remove_file(&path).expect("remove temp replay");
        assert!(trailer.is_none(), "oversized trailer must be omitted");
        assert!(!unpacked.is_empty());
    }

    #[test]
    fn a_capped_prefix_keeps_the_trailer_gate_closed() {
        let path = std::env::temp_dir().join(format!(
            "dotaoss-replay-capped-trailer-policy-{}.drp",
            std::process::id()
        ));
        let mut writer = ReplayWriter::open_with_profiles(
            Some(&path),
            Some(16_384),
            None,
            false,
            Some(Profiles::default()),
        )
        .expect("writer");
        let metadata = &mut writer.meta.as_mut().expect("metadata recorder").recorder;
        metadata.start(&match_info());
        writer.max_bytes = 0;
        writer.after_write(Ok(()));
        assert!(writer.truncated);
        assert!(writer.out.is_none(), "the capped-prefix close path ran");
        writer.finish();
        assert!(
            crate::trailer::find(&mut File::open(&path).expect("file"))
                .expect("trailer scan")
                .is_none(),
            "an unrequested trailer must not appear on a capped prefix"
        );
        std::fs::remove_file(path).expect("remove fixture");
    }

    #[test]
    fn public_provenance_does_not_enable_an_unrequested_replay_trailer() {
        let path = std::env::temp_dir().join(format!(
            "dotaoss-replay-trailer-policy-{}.drp",
            std::process::id()
        ));
        let writer = ReplayWriter::open_with_profiles(
            Some(&path),
            None,
            None,
            false,
            Some(Profiles::default()),
        )
        .expect("writer");
        writer.finish();
        let trailer = crate::trailer::find(&mut File::open(&path).expect("replay")).expect("read");
        std::fs::remove_file(path).expect("remove fixture");
        assert!(
            trailer.is_none(),
            "profile context must respect the existing trailer gate"
        );
    }

    #[test]
    fn msg_record_frame_matches_fresh_encode_for_spectate() {
        let msg = ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord {
            tick: Tick::new(300),
            view: WorldView {
                tick: Tick::new(300),
                ..Default::default()
            },
            events: vec![EventKind::TreeGrew {
                at: dotaoss_proto::Vec2::from_ints(512, 768),
            }],
        }));
        let frame = encode_frame_to_vec(&msg).expect("a message encodes");
        let (head, payload) = msg_record_frame(&frame).expect("a record");
        let recorded = [&head[..], payload].concat();
        let fresh = encode_frame_to_vec(&ReplayRecord::Msg(msg)).expect("a record encodes");
        assert_eq!(recorded, fresh);
    }

    #[test]
    fn pre_write_frame_error_closes_stream_cleanly_without_recording_rejected_snapshot() {
        let drp = std::env::temp_dir().join(format!(
            "dotaoss-replay-bad-frame-{}.drp",
            std::process::id()
        ));
        let meta = std::env::temp_dir().join(format!(
            "dotaoss-replay-bad-frame-{}.meta",
            std::process::id()
        ));
        let mut writer =
            ReplayWriter::open(Some(&drp), None, Some(&meta), true).expect("open writer");
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(match_info()),
        }));
        // A truncated frame fails `msg_record_frame` before touching the Zstd encoder.
        let view = WorldView {
            tick: Tick::new(1),
            ..Default::default()
        };
        writer.record_spectate(Tick::new(1), &view, &[], &[0u8; 2]);
        assert!(writer.is_truncated());
        assert!(writer.out.is_none());
        let stats = writer.finish_with_stats();
        assert!(stats.truncated);

        // Prior records MUST decompress cleanly to EOF and the prefix trailer MUST be valid.
        let unpacked = unpack_zstd_prefix(&drp);
        assert!(!unpacked.is_empty(), "valid prefix must remain readable");
        let trailer = crate::trailer::find(&mut File::open(&drp).expect("open drp"))
            .expect("trailer scan")
            .expect("prefix trailer must be preserved");
        let trailer_meta = crate::meta::decode(&trailer).expect("decode trailer");
        let sidecar_bytes = std::fs::read(&meta).expect("read sidecar meta");
        let sidecar_meta = crate::meta::decode(&sidecar_bytes).expect("decode sidecar");

        let has_sample = |m: &crate::meta::Meta| {
            m.records
                .iter()
                .any(|r| matches!(r, crate::meta::MetaRecord::Sample { tick: 1, .. }))
        };
        assert!(
            !has_sample(&trailer_meta),
            "rejected snapshot must not appear in trailer"
        );
        assert!(
            !has_sample(&sidecar_meta),
            "rejected snapshot must not appear in sidecar meta"
        );

        std::fs::remove_file(&drp).expect("remove temp drp");
        std::fs::remove_file(&meta).expect("remove temp meta");
    }

    #[test]
    fn buffered_without_trailer_skips_meta_and_keyframes_while_preserving_stream() {
        use std::io::{Cursor, Read};

        let decode_all = |bytes: &[u8]| -> Vec<ReplayRecord> {
            let mut cursor = Cursor::new(bytes);
            let mut header = [0u8; dotaoss_proto::REPLAY_HEADER_LEN];
            cursor.read_exact(&mut header).expect("header");
            assert_eq!(
                header,
                encode_replay_header(ReplayHeader::current(dotaoss_core::BUILD_ID))
            );
            let mut decoder = zstd::stream::read::Decoder::new(cursor).expect("zstd decoder");
            let mut raw = Vec::new();
            decoder.read_to_end(&mut raw).expect("decompress");
            let mut frames = dotaoss_proto::FrameReader::new();
            frames.push(&raw).expect("push frames");
            let mut records = Vec::new();
            while let Some(rec) = frames
                .next_message::<ReplayRecord>()
                .expect("decode record")
            {
                records.push(rec);
            }
            records
        };

        // `buffered(None, false)` skips metadata recording while preserving 30s seek keyframes.
        let mut with_kf = ReplayWriter::buffered(None, false).expect("buffered with keyframes");
        assert!(
            with_kf.meta.is_none(),
            "no meta recorder when trailer=false"
        );
        assert!(
            with_kf.emit_keyframes,
            "buffered(None, false) keeps 30s seek keyframes enabled"
        );
        with_kf.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(match_info()),
        }));
        for tick in [0, 30, 900, 930, 1800] {
            let tick = Tick::new(tick);
            with_kf.record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
                dotaoss_proto::FullRecord {
                    tick,
                    view: WorldView {
                        tick,
                        ..WorldView::default()
                    },
                    events: Vec::new(),
                },
            ))));
        }
        let (stats, kf_buffers) = with_kf.finish_buffered();
        assert!(!stats.truncated);
        let kf_buffers = kf_buffers.expect("buffers");
        assert!(kf_buffers.meta.is_empty());
        let kf_records = decode_all(&kf_buffers.replay);
        assert!(
            kf_records
                .iter()
                .any(|rec| matches!(rec, ReplayRecord::Keyframe { .. })),
            "buffered(None, false) still emits seek keyframes"
        );

        // `buffered_with_keyframes(None, false, false)` skips both metadata and 30s keyframes.
        let mut writer = ReplayWriter::buffered_with_keyframes(None, false, false)
            .expect("buffered no-trailer no-keyframes");
        assert!(writer.meta.is_none(), "no meta recorder when trailer=false");
        assert!(
            !writer.emit_keyframes,
            "keyframes disabled when keyframes=false"
        );
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(match_info()),
        }));
        for tick in [0, 30, 900, 930, 1800] {
            let tick = Tick::new(tick);
            writer.record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
                dotaoss_proto::FullRecord {
                    tick,
                    view: WorldView {
                        tick,
                        ..WorldView::default()
                    },
                    events: Vec::new(),
                },
            ))));
        }
        let (stats, buffers) = writer.finish_buffered();
        assert!(!stats.truncated);
        let buffers = buffers.expect("buffers");
        assert!(buffers.meta.is_empty(), "meta buffer stays empty");
        assert!(
            crate::trailer::find(&mut Cursor::new(&buffers.replay))
                .expect("trailer scan")
                .is_none(),
            "no trailer appended"
        );
        let records = decode_all(&buffers.replay);
        assert!(
            records
                .iter()
                .all(|rec| !matches!(rec, ReplayRecord::Keyframe { .. })),
            "keyframes skipped when keyframes=false"
        );
        let ticks: Vec<u32> = records
            .iter()
            .filter_map(|rec| match rec {
                ReplayRecord::Msg(ServerMsg::Spectate(rec)) => Some(rec.tick.index()),
                _ => None,
            })
            .collect();
        assert_eq!(ticks, vec![0, 30, 900, 930, 1800]);
    }

    #[cfg(feature = "reader")]
    #[test]
    fn keyframe_omits_stale_castability_and_keeps_same_tick_castability() {
        use dotaoss_proto::Team;
        use std::io::Cursor;

        let mut writer = ReplayWriter::buffered(None, false).expect("buffered with keyframes");
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(match_info()),
        }));
        let spectate = |t: u32| {
            let tick = Tick::new(t);
            ReplayRecord::Msg(ServerMsg::Spectate(Box::new(dotaoss_proto::FullRecord {
                tick,
                view: WorldView {
                    tick,
                    ..WorldView::default()
                },
                events: Vec::new(),
            })))
        };
        let castability = |t: u32, team: Team| {
            ReplayRecord::Msg(ServerMsg::WorkshopCastability(
                dotaoss_proto::WorkshopCastabilityView {
                    tick: Tick::new(t),
                    team,
                    units: vec![(
                        dotaoss_proto::EntityId::new(1, 0),
                        dotaoss_proto::WorkshopCastability {
                            abilities: 1,
                            items: 0,
                        },
                    )],
                },
            ))
        };

        // Tick 0: Radiant saw an enemy and emitted castability; later loses sight before tick 900.
        writer.record(&spectate(0));
        writer.record(&castability(0, Team::Radiant));
        // Tick 900 (keyframe tick): only Dire has same-tick castability.
        writer.record(&spectate(900));
        writer.record(&castability(900, Team::Dire));
        // Tick 930 triggers writing the keyframe for tick 900.
        writer.record(&spectate(930));

        let (_stats, buffers) = writer.finish_buffered();
        let bytes = buffers.expect("buffers").replay;
        let keyframes =
            crate::reader::scan_keyframes(&mut Cursor::new(&bytes)).expect("scan keyframes");
        let &(_, offset) = keyframes
            .iter()
            .find(|&&(t, _)| t == 900)
            .expect("keyframe at tick 900");
        let mut player = crate::reader::ReplayPlayer::from_keyframe(Cursor::new(bytes), offset)
            .expect("from_keyframe");
        let records = player.read_through(900);
        assert!(player.error().is_none(), "error: {:?}", player.error());
        let seen: Vec<_> = records
            .into_iter()
            .filter_map(|rec| match rec {
                ReplayRecord::Msg(ServerMsg::WorkshopCastability(view)) => {
                    Some((view.tick, view.team))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            seen,
            vec![(Tick::new(900), Team::Dire)],
            "keyframe at tick 900 must carry only tick-900 castability, not stale tick-0 castability"
        );
    }

    #[test]
    fn finish_checked_reports_failed_meta_sidecar_write() {
        static NEXT_DIR: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "dotaoss-replay-meta-err-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let meta_path = dir.join("match.meta");
        let mut writer =
            ReplayWriter::open(None, None, Some(&meta_path), false).expect("open writer");
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(match_info()),
        }));
        // Replace the pre-created file with a directory so writing the sidecar at finish fails.
        std::fs::remove_file(&meta_path).expect("remove placeholder");
        std::fs::create_dir(&meta_path).expect("replace meta path with directory");
        let err = writer
            .finish_checked()
            .expect_err("failed .meta write must be reported by finish_checked");
        std::fs::remove_dir_all(&dir).expect("clean up temp dir");
        assert!(
            err.contains("failed to write meta:"),
            "unexpected finish_checked error: {err}"
        );
    }

    #[cfg(feature = "reader")]
    #[test]
    fn small_cap_truncating_match_start_produces_valid_empty_zstd_stream() {
        use std::io::{Cursor, Read};

        let mut writer = ReplayWriter::buffered(Some(80), false).expect("buffered");
        // MatchStart exceeds 80 bytes after the 56-byte replay header, triggering
        // `close_at_cap_flushed` before any Zstd frame header bytes were committed to disk.
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(match_info()),
        }));
        let (stats, buffers) = writer.finish_buffered();
        assert!(
            stats.truncated,
            "must truncate MatchStart under 80-byte cap"
        );
        let drp = buffers.expect("buffers").replay;
        assert!(drp.len() <= 80, "drp len {} exceeds cap 80", drp.len());
        let mut unpacked = crate::reader::UnpackedReplay::new(Cursor::new(drp));
        let mut out = Vec::new();
        unpacked
            .read_to_end(&mut out)
            .expect("truncated stream without prior frame header must still open cleanly");
        assert!(out.is_empty());
    }

    #[cfg(feature = "reader")]
    #[test]
    fn keyframe_repeats_only_latest_draft_state_and_redacts_enemy_intentions() {
        use dotaoss_proto::{
            DraftFacts, GameSpan, HeroId, LaneId, LobbySlot, PickPhase, SlotId, Team,
        };
        use std::io::Cursor;

        let roster = [
            (SlotId::of::<0>(), Team::Radiant),
            (SlotId::of::<5>(), Team::Dire),
        ];
        let mut writer = ReplayWriter::buffered(None, true).expect("buffered");
        crate::draft::record_draft_opened(&mut writer, 2, Some(Team::Radiant));
        for step in 0..20u32 {
            let facts = DraftFacts {
                bans: vec![(Some(Team::Radiant), HeroId::PUDGE)],
                hidden: vec![(Team::Radiant, HeroId::LINA), (Team::Dire, HeroId::AXE)],
                considered: vec![
                    (SlotId::of::<0>(), HeroId::LINA),
                    (SlotId::of::<5>(), HeroId::AXE),
                ],
                inspected: vec![
                    (SlotId::of::<0>(), HeroId::SVEN),
                    (SlotId::of::<5>(), HeroId::TINY),
                ],
                lanes: vec![
                    (SlotId::of::<0>(), LaneId::Mid),
                    (SlotId::of::<5>(), LaneId::Top),
                ],
            };
            crate::draft::record_draft_update(
                &mut writer,
                crate::draft::DraftUpdate {
                    since_open: GameSpan::from_millis(step * 1000),
                    lobby: Some(crate::draft::LobbySnapshot {
                        slots: vec![LobbySlot {
                            slot: SlotId::of::<0>(),
                            team: Team::Radiant,
                            name: "rad".into(),
                            role: None,
                            hero: Some(HeroId::LINA),
                            ready: true,
                        }],
                        same_heroes: false,
                        pick: PickPhase::Waiting,
                        heroes: vec![HeroId::LINA],
                    }),
                    facts: Some(facts),
                },
                Some((Team::Radiant, &roster)),
            );
        }
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(match_info()),
        }));
        for t in [0u32, 900, 930] {
            let tick = Tick::new(t);
            writer.record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
                dotaoss_proto::FullRecord {
                    tick,
                    view: WorldView {
                        tick,
                        ..WorldView::default()
                    },
                    events: Vec::new(),
                },
            ))));
        }
        let (_stats, buffers) = writer.finish_buffered();
        let bytes = buffers.expect("buffers").replay;
        let keyframes =
            crate::reader::scan_keyframes(&mut Cursor::new(&bytes)).expect("scan keyframes");
        let &(_, offset) = keyframes
            .iter()
            .find(|&&(t, _)| t == 900)
            .expect("keyframe at tick 900");
        let mut player = crate::reader::ReplayPlayer::from_keyframe(Cursor::new(bytes), offset)
            .expect("from_keyframe");
        let records = player.read_through(900);
        let clocks: Vec<_> = records
            .iter()
            .filter_map(|r| match r {
                ReplayRecord::LobbyClock { since_open } => Some(*since_open),
                _ => None,
            })
            .collect();
        let lobbies = records
            .iter()
            .filter(|r| matches!(r, ReplayRecord::Msg(ServerMsg::LobbyState { .. })))
            .count();
        let facts: Vec<_> = records
            .iter()
            .filter_map(|r| match r {
                ReplayRecord::DraftFacts(f) => Some(f.as_ref()),
                _ => None,
            })
            .collect();
        assert_eq!(clocks, vec![GameSpan::from_millis(19_000)]);
        assert_eq!(lobbies, 1);
        assert_eq!(facts.len(), 1);
        assert_eq!(facts[0].hidden, vec![(Team::Radiant, HeroId::LINA)]);
        assert_eq!(facts[0].considered, vec![(SlotId::of::<0>(), HeroId::LINA)]);
        assert_eq!(facts[0].inspected, vec![(SlotId::of::<0>(), HeroId::SVEN)]);
        assert_eq!(facts[0].lanes, vec![(SlotId::of::<0>(), LaneId::Mid)]);
    }
}
