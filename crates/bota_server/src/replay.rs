//! Writing the replay file.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bota_proto::{
    LEN_PREFIX, MAX_PAYLOAD_LEN, ReplayHeader, ReplayRecord, WorldView, encode_frame_to_vec,
};
use bota_replay::limits::{DEFAULT_REPLAY_MAX_BYTES, DEFAULT_REPLAY_MAX_UNPACKED_BYTES};
use bota_replay::meta::{Profiles, Recorder, with_profiles};
use zstd::stream::write::Encoder;

/// The Zstandard level a replay is written at: a match's records shrink some
/// 87 times, at well under a millisecond of a core per second of play.
const LEVEL: i32 = 3;

/// The Zstandard window, as a power of two: 2 MiB, what level 3 takes for a
/// stream of unknown length, well inside what a player accepts.
const WINDOW_LOG: u32 = 21;

/// The room left for the stream's end on the normal close path.
const CLOSE_MARGIN: u64 = 256 << 10;

/// Zstandard empty last raw block (RFC 8878 §3.1.1.2.1): terminates a flushed frame cleanly when
/// content checksums are disabled (`include_checksum(false)`).
const ZSTD_EMPTY_LAST_BLOCK: [u8; 3] = [0x01, 0x00, 0x00];

/// File sink under the Zstandard encoder. Writes go to the buffered file normally; near the size
/// cap, staging captures the live encoder's exact compressed bytes for one candidate record before
/// committing them to disk.
struct GateSink {
    file: BufWriter<File>,
    written: Arc<AtomicU64>,
    staged: Option<Vec<u8>>,
}

impl GateSink {
    fn new(file: File, written: Arc<AtomicU64>) -> Self {
        Self {
            file: BufWriter::new(file),
            written,
            staged: None,
        }
    }

    fn begin_staging(&mut self) {
        self.staged = Some(Vec::new());
    }

    fn take_staged(&mut self) -> Vec<u8> {
        self.staged.take().unwrap_or_default()
    }

    fn write_to_file(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.file.write_all(bytes)?;
        self.written
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        Ok(())
    }

    fn flush_file(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl Write for GateSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if let Some(staged) = &mut self.staged {
            staged.extend_from_slice(buf);
            return Ok(buf.len());
        }
        let n = self.file.write(buf)?;
        self.written.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if self.staged.is_some() {
            Ok(())
        } else {
            self.file.flush()
        }
    }
}

/// Where the metadata of the match goes: its recorder, and the file it is written to.
struct Meta {
    recorder: Recorder,
    file: Option<PathBuf>,
}

/// What a replay's trailer may take at most, set aside under a size cap.
const TRAILER_RESERVE: u64 = (bota_replay::limits::MAX_META_BYTES
    + bota_replay::limits::END_RESERVE_BYTES
    + bota_replay::trailer::OVERHEAD) as u64;

const _: () = assert!(DEFAULT_REPLAY_MAX_BYTES >= CLOSE_MARGIN + TRAILER_RESERVE);

/// Appends [`ReplayRecord`] frames to a `.brp` file, as one Zstandard stream, and runs the
/// metadata recorder over the same records: its file is written at the end to `--meta`, and
/// with `trailer` it is carried at the end of the replay (see [`bota_replay::trailer`]). The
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
    meta: Option<Meta>,
    trailer: bool,
    profiles: Option<Profiles>,
}

impl ReplayWriter {
    /// Creates or truncates the file and starts it with this build's
    /// [`ReplayHeader`]; an error names the path. The file is closed before it grows past
    /// `max_bytes`, or past [`DEFAULT_REPLAY_MAX_BYTES`] when none is given: every replay stays
    /// within what a player reads.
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
        let mut writer = ReplayWriter::disabled();
        writer.profiles = profiles;
        if let Some(path) = meta {
            // Refused now rather than when the match is over.
            File::create(path).map_err(|error| {
                std::io::Error::new(error.kind(), format!("meta {}: {error}", path.display()))
            })?;
        }
        if let Some(path) = replay {
            let file = File::create(path).map_err(|error| {
                std::io::Error::new(error.kind(), format!("replay {}: {error}", path.display()))
            })?;
            let written = Arc::new(AtomicU64::new(0));
            let sink = GateSink::new(file, Arc::clone(&written));
            let mut encoder = Encoder::new(sink, LEVEL)?;
            encoder.window_log(WINDOW_LOG)?;
            encoder.include_checksum(false)?;
            writer.out = Some(encoder);
            writer.written = written;
            // The trailer is written after the stream, inside the cap.
            let max = max_bytes.unwrap_or(DEFAULT_REPLAY_MAX_BYTES);
            writer.file_max_bytes = max;
            writer.max_bytes = if trailer {
                max.saturating_sub(TRAILER_RESERVE).max(max / 2)
            } else {
                max
            };
            writer.record(&ReplayRecord::Header(ReplayHeader::new(
                bota_core::WIRE_FINGERPRINT,
            )));
        }
        if replay.is_some() || meta.is_some() {
            writer.meta = Some(Meta {
                recorder: Recorder::new(),
                file: meta.map(Path::to_path_buf),
            });
        }
        writer.trailer = trailer && replay.is_some();
        Ok(writer)
    }

    /// A writer that records nothing.
    pub fn disabled() -> ReplayWriter {
        ReplayWriter {
            out: None,
            written: Arc::new(AtomicU64::new(0)),
            unpacked: 0,
            buffered_unpacked: 0,
            max_bytes: DEFAULT_REPLAY_MAX_BYTES,
            max_unpacked_bytes: DEFAULT_REPLAY_MAX_UNPACKED_BYTES,
            file_max_bytes: DEFAULT_REPLAY_MAX_BYTES,
            truncated: false,
            meta: None,
            trailer: false,
            profiles: None,
        }
    }

    /// Appends one record.
    pub fn record(&mut self, record: &ReplayRecord) {
        let written = self.write(record);
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder.push(record);
        }
        self.after(written);
    }

    /// Appends a snapshot: the frame it was encoded to, written without encoding it again (the
    /// bytes [`ReplayWriter::record`] would write for it), and the view the recorder reads.
    pub fn record_snapshot(&mut self, view: &WorldView, frame: &[u8]) {
        let written = self.record_msg_frame(frame);
        if let Some(meta) = self.meta.as_mut() {
            meta.recorder.view(view);
        }
        self.after(written);
    }

    /// Ends a record: the recorder has taken it in, so a stream closed at its size cap now
    /// carries it in its trailer, as the stream does. A record refused at the cap closed the
    /// stream before the recorder took it in, and is in no trailer.
    fn after(&mut self, written: Option<Result<(), String>>) {
        if let Some(written) = written {
            self.after_write(written);
        }
    }

    /// Writes a record into the open stream; what writing it gave, or none when the stream is
    /// closed or the record closed it at the cap.
    fn write(&mut self, record: &ReplayRecord) -> Option<Result<(), String>> {
        self.out.as_ref()?;
        let frame = match encode_frame_to_vec(record) {
            Ok(frame) => frame,
            Err(error) => return Some(Err(error.to_string())),
        };
        self.write_parts(&[&frame])
    }

    /// Writes the [`ReplayRecord::Msg`] carrying the server message an encoded frame holds,
    /// without encoding the message again; as [`ReplayWriter::write`].
    fn record_msg_frame(&mut self, frame: &[u8]) -> Option<Result<(), String>> {
        self.out.as_ref()?;
        let Some((head, payload)) = msg_record_frame(frame) else {
            return Some(Err(format!(
                "a frame of {} bytes holds no record",
                frame.len()
            )));
        };
        self.write_parts(&[&head, payload])
    }

    /// Writes `parts` into the open Zstandard stream if they stay strictly within both the
    /// unpacked and compressed caps; otherwise closes the stream cleanly before them.
    fn write_parts(&mut self, parts: &[&[u8]]) -> Option<Result<(), String>> {
        let next_bytes: u64 = parts.iter().map(|part| part.len() as u64).sum();
        if self.unpacked.saturating_add(next_bytes) > self.max_unpacked_bytes {
            let max = self.max_unpacked_bytes;
            eprintln!(
                "bota_server: the replay is closed here, at its unpacked size cap of {max} bytes"
            );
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
        let out = self.out.as_mut().expect("open");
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
        let out = self.out.as_mut().expect("open");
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
                .write_to_file(&staged)
                .map_err(|error| error.to_string());
            if committed.is_ok() {
                self.unpacked = self.unpacked.saturating_add(next_bytes);
            }
            return Some(committed);
        }
        let max = self.max_bytes;
        eprintln!("bota_server: the replay is closed here, at its size cap of {max} bytes");
        self.close_at_cap_flushed();
        None
    }

    /// Stops recording when a write failed (the stream cannot be closed then) and closes the
    /// stream whole when the file is at its cap.
    fn after_write(&mut self, written: Result<(), String>) {
        if let Err(error) = written {
            eprintln!("bota_server: the replay stops here ({error})");
            self.out = None;
            self.truncated = true;
            return;
        }
        let end_len = ZSTD_EMPTY_LAST_BLOCK.len() as u64;
        if self.written.load(Ordering::Relaxed).saturating_add(end_len) >= self.max_bytes {
            let max = self.max_bytes;
            eprintln!("bota_server: the replay is closed here, at its size cap of {max} bytes");
            self.close_at_cap();
        }
    }

    fn prefix_meta(&self) -> Option<Vec<u8>> {
        self.meta
            .as_ref()
            .filter(|_| self.trailer)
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
            if self.written.load(Ordering::Relaxed) > 0 {
                sink.write_to_file(&ZSTD_EMPTY_LAST_BLOCK)?;
            }
            self.append_trailer(sink, prefix.as_deref())?;
            sink.flush_file()
        })();
        drop(out);
        if let Err(error) = done {
            eprintln!("bota_server: the replay's end was not written ({error})");
        }
        self.truncated = true;
    }

    /// Ends the stream and flushes everything to disk; whether records were left out.
    pub fn finish(mut self) -> bool {
        self.end();
        self.truncated
    }

    fn end(&mut self) {
        let meta = self
            .meta
            .take()
            .map(|meta| (self.enrich(meta.recorder.finish()), meta.file));
        self.close_stream(meta.as_ref().map(|(bytes, _)| bytes.as_slice()));
        if let Some((bytes, Some(path))) = meta
            && let Err(error) = std::fs::write(&path, bytes)
        {
            eprintln!("bota_server: the meta was not written ({error})");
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
                    eprintln!("bota_server: public profile provenance could not fit the metadata");
                }
                bytes
            }
        }
    }

    fn append_trailer(&self, sink: &mut GateSink, meta: Option<&[u8]>) -> std::io::Result<()> {
        let Some(trailer) = meta
            .filter(|_| self.trailer)
            .and_then(bota_replay::trailer::frame)
        else {
            return Ok(());
        };
        let size = self
            .written
            .load(Ordering::Relaxed)
            .saturating_add(trailer.len() as u64);
        if size <= self.file_max_bytes {
            sink.write_to_file(&trailer)?;
        } else {
            eprintln!(
                "bota_server: the replay trailer does not fit its file size cap; keeping the recorded stream only"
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
            sink.flush_file()?;
            self.append_trailer(&mut sink, meta)?;
            sink.flush_file()
        });
        if let Err(error) = done {
            eprintln!("bota_server: the replay's end was not written ({error})");
            self.truncated = true;
        }
    }
}

/// The variant index of [`ReplayRecord::Msg`], the first of the enum: postcard
/// writes it as a one-byte varint ahead of the message it carries.
const MSG_RECORD: u8 = 0;

/// The frame of the [`ReplayRecord::Msg`] carrying the message of a
/// [`ServerMsg`](bota_proto::ServerMsg) frame, as the head to write before the
/// message's payload and that payload. None for a frame cut short or one whose
/// record would be over [`MAX_PAYLOAD_LEN`].
fn msg_record_frame(frame: &[u8]) -> Option<([u8; LEN_PREFIX + 1], &[u8])> {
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
    use bota_proto::{EventKind, ReplayRecord, ServerMsg, encode_frame_to_vec};

    use super::msg_record_frame;

    /// A message recorded from its frame is the record a fresh encode
    /// writes, byte for byte.
    #[test]
    fn a_message_recorded_from_its_frame_is_the_record_encoded_afresh() {
        for msg in [
            ServerMsg::Events {
                tick: 300,
                events: vec![EventKind::TreeGrew {
                    at: bota_proto::Vec2::from_ints(512, 768),
                }],
            },
            ServerMsg::Snapshot {
                view: crate::game::World::new().view_full(),
            },
        ] {
            let frame = encode_frame_to_vec(&msg).expect("a message encodes");
            let (head, payload) = msg_record_frame(&frame).expect("a record");
            let recorded = [&head[..], payload].concat();
            let fresh = encode_frame_to_vec(&ReplayRecord::Msg(msg)).expect("a record encodes");
            assert_eq!(recorded, fresh);
        }
    }
    /// A capped replay stops its stream short of the cap by the room the
    /// longest trailer a recorder may write takes, so the file with its
    /// trailer stays within the cap.
    #[test]
    fn the_longest_trailer_fits_the_room_a_capped_replay_leaves_it() {
        use bota_replay::limits::{END_RESERVE_BYTES, MAX_META_BYTES};
        let longest = vec![0u8; MAX_META_BYTES + END_RESERVE_BYTES];
        let trailer =
            bota_replay::trailer::frame(&longest).expect("the longest file a trailer takes");
        assert!(trailer.len() as u64 <= super::TRAILER_RESERVE);
    }

    /// A match's public description, as a replay starts with it.
    pub(super) fn match_info() -> bota_proto::MatchInfo {
        let rules = bota_core::solo_mid_rules(bota_core::map_of(bota_core::DOTA_ID));
        bota_proto::MatchInfo {
            match_id: 1,
            map: bota_core::DOTA_ID,
            tick_rate: 30,
            pregame_ticks: rules.pregame_ticks,
            trees: Vec::new(),
            terrain_cells: 0,
            terrain_rle: Vec::new(),
            opaque_cells: Vec::new(),
            mode: bota_proto::TickMode::Realtime,
            picks: Vec::new(),
            shop: Vec::new(),
            fountains: [bota_proto::Vec2::ZERO; 2],
            shop_range: rules.shop_range,
            cheats: false,
            objectives: rules.objectives,
            runes: rules.runes,
            catalogue: bota_core::Catalogue::FULL.prefix(),
            secret_shops: Vec::new(),
            universal_shop: rules.universal_shop,
            neutral_items: false,
            rules,
        }
    }

    /// A frame too large for what is left under a 2 MiB cap ends the stream before it: the
    /// trailer describes the stream it closes, while the metadata file goes on with the match.
    #[test]
    fn a_frame_refused_at_the_cap_stays_out_of_the_trailer_and_in_the_metadata_file() {
        use bota_proto::{ItemId, ServerMsg, SlotId};
        use bota_replay::meta::{MetaRecord, decode};
        let dir = std::env::temp_dir();
        let replay = dir.join(format!("bota-refused-frame-{}.brp", std::process::id()));
        let meta = dir.join(format!("bota-refused-frame-{}.meta", std::process::id()));
        let mut writer = super::ReplayWriter::open(Some(&replay), Some(2 << 20), Some(&meta), true)
            .expect("writer");
        let start = ServerMsg::MatchStart { info: match_info() };
        writer.record(&ReplayRecord::Msg(start));
        let mut events = Vec::with_capacity(300_001);
        events.push(EventKind::ItemBought {
            slot: SlotId(0),
            item: ItemId::HEALING_SALVE,
        });
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..300_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            events.push(EventKind::TreeGrew {
                at: bota_proto::Vec2 {
                    x: bota_proto::Fixed {
                        raw: (state as i32) & 0x3fff_ffff,
                    },
                    y: bota_proto::Fixed {
                        raw: ((state >> 32) as i32) & 0x3fff_ffff,
                    },
                },
            });
        }
        writer.record(&ReplayRecord::Msg(ServerMsg::Events { tick: 900, events }));
        assert!(writer.finish(), "the cap closed the stream");
        let bought = |bytes: &[u8]| {
            decode(bytes)
                .expect("metadata")
                .records
                .iter()
                .any(|record| matches!(record, MetaRecord::Purchase { tick: 900, .. }))
        };
        let file = std::fs::File::open(&replay).expect("the replay");
        let trailer = bota_replay::trailer::find(&mut std::io::BufReader::new(file))
            .expect("read")
            .expect("a trailer");
        let standalone = std::fs::read(&meta).expect("the metadata file");
        std::fs::remove_file(&replay).expect("remove fixture");
        std::fs::remove_file(&meta).expect("remove fixture");
        assert!(
            !bought(&trailer),
            "the trailer holds only what the stream does"
        );
        assert!(
            bought(&standalone),
            "the metadata file holds the whole match"
        );
    }

    /// A full-map view of about 2.7 MiB that a compressor cannot shrink: every unit carries
    /// the most effects a unit may, their fields drawn from a fixed xorshift sequence.
    fn incompressible_view() -> bota_proto::WorldView {
        use bota_proto::limits::{MAX_EFFECTS_PER_UNIT, MAX_VIEW_UNITS};
        let (world, _) = crate::game::tests::support::match_hero();
        let mut view = world.view_full();
        let template = view.units[0].clone();
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let mut draw = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u32 | 0x1000_0000
        };
        view.units = (0..MAX_VIEW_UNITS as u32 / 6)
            .map(|idx| {
                let mut unit = template.clone();
                unit.id = bota_proto::EntityId { idx, generation: 1 };
                unit.effects = (0..MAX_EFFECTS_PER_UNIT)
                    .map(|_| bota_proto::EffectView {
                        id: bota_proto::EffectId::SHADOWRAZE,
                        ticks_left: Some(draw()),
                        stacks: Some(draw()),
                        caster: Some(bota_proto::EntityId {
                            idx: draw(),
                            generation: draw(),
                        }),
                        inflictor: None,
                        ticks_total: Some(draw()),
                    })
                    .collect();
                unit
            })
            .collect();
        view
    }

    /// Frames of almost a payload's size each still leave the file within what a player reads:
    /// the cap is checked before a frame is written, not after.
    #[test]
    fn a_default_replay_of_large_incompressible_frames_stays_within_what_a_player_reads() {
        use bota_proto::ServerMsg;
        let path =
            std::env::temp_dir().join(format!("bota-compressed-cap-{}.brp", std::process::id()));
        let mut writer = super::ReplayWriter::create(&path, None).expect("writer");
        let mut view = incompressible_view();
        for tick in 0..400 {
            if writer.truncated {
                break;
            }
            view.tick = tick;
            let frame =
                encode_frame_to_vec(&ServerMsg::Snapshot { view: view.clone() }).expect("a frame");
            assert!((2 << 20..4 << 20).contains(&frame.len()), "{}", frame.len());
            writer.record_snapshot(&view, &frame);
        }
        assert!(writer.finish(), "the size cap closed the replay");
        let size = std::fs::metadata(&path).expect("the replay").len();
        let mut player = bota_client_core::ReplayPlayer::load(&path).expect("a player");
        for _ in 0..100_000 {
            if player.finished() || player.error().is_some() {
                break;
            }
            let _ = player.poll(1_000.0);
        }
        let read = (player.finished(), player.error().map(ToString::to_string));
        std::fs::remove_file(&path).expect("remove fixture");
        assert!(
            size <= super::DEFAULT_REPLAY_MAX_BYTES,
            "{size} bytes, past {}",
            super::DEFAULT_REPLAY_MAX_BYTES
        );
        assert_eq!(read, (true, None), "a player reads the whole replay");
    }

    /// A writer given no size cap still keeps the replay within what every player reads.
    #[test]
    fn a_replay_without_a_size_cap_is_held_to_the_default_bounds() {
        use super::{DEFAULT_REPLAY_MAX_BYTES, DEFAULT_REPLAY_MAX_UNPACKED_BYTES};
        let path =
            std::env::temp_dir().join(format!("bota-default-caps-{}.brp", std::process::id()));
        let writer = super::ReplayWriter::create(&path, None).expect("writer");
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
        let path =
            std::env::temp_dir().join(format!("bota-unpacked-cap-{}.brp", std::process::id()));
        let mut writer = super::ReplayWriter::create(&path, Some(16 << 20)).expect("writer");
        let header_bytes = writer.unpacked;
        let event = ReplayRecord::Msg(ServerMsg::Events {
            tick: 1,
            events: Vec::new(),
        });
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
        let truncated = writer.finish();
        assert!(truncated);
        let mut unpacked = Vec::new();
        std::io::Read::read_to_end(
            &mut bota_client_core::UnpackedReplay::new(std::fs::File::open(&path).expect("file")),
            &mut unpacked,
        )
        .expect("closed stream unpacks cleanly");
        let _ = std::fs::remove_file(&path);
        assert_eq!(unpacked.len() as u64, header_bytes + event_len);
    }

    fn mixed_event_record(tick: u32, state: &mut u64, count: usize, noisy: bool) -> ReplayRecord {
        let mut events = Vec::with_capacity(count);
        for i in 0..count {
            *state ^= *state << 13;
            *state ^= *state >> 7;
            *state ^= *state << 17;
            let raw_x = if noisy {
                (*state as i32) & 0x3fff_ffff
            } else {
                ((i % 17) as i32) << 16
            };
            let raw_y = if noisy {
                ((*state >> 32) as i32) & 0x3fff_ffff
            } else {
                (((i + tick as usize) % 23) as i32) << 16
            };
            events.push(EventKind::TreeGrew {
                at: bota_proto::Vec2 {
                    x: bota_proto::Fixed { raw: raw_x },
                    y: bota_proto::Fixed { raw: raw_y },
                },
            });
        }
        ReplayRecord::Msg(ServerMsg::Events { tick, events })
    }

    /// Small caps fed mixed compressible and incompressible records never overshoot their byte
    /// budget and always produce a complete Zstandard stream that unpacks cleanly to EOF.
    #[test]
    fn small_caps_with_mixed_records_never_overshoot_and_unpack_cleanly() {
        let dir = std::env::temp_dir();
        for cap in [20 << 10, 64 << 10] {
            for seed in 1_u64..=8 {
                let path = dir.join(format!(
                    "bota-small-cap-{cap}-{seed}-{}.brp",
                    std::process::id()
                ));
                let mut writer = super::ReplayWriter::create(&path, Some(cap)).expect("writer");
                let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
                for tick in 0..200_u32 {
                    if writer.truncated {
                        break;
                    }
                    let noisy = tick % 3 != 0;
                    let count = if noisy { 90 } else { 1_400 };
                    writer.record(&mixed_event_record(tick, &mut state, count, noisy));
                }
                assert!(writer.finish(), "cap {cap} seed {seed} should truncate");
                let size = std::fs::metadata(&path).expect("metadata").len();
                assert!(size <= cap, "cap {cap} seed {seed}: {size} > {cap}");
                let mut unpacked = Vec::new();
                std::io::Read::read_to_end(
                    &mut bota_client_core::UnpackedReplay::new(
                        std::fs::File::open(&path).expect("file"),
                    ),
                    &mut unpacked,
                )
                .expect("closed stream unpacks cleanly");
                let _ = std::fs::remove_file(&path);
                assert!(!unpacked.is_empty());
            }
        }
    }

    /// When a trailer does not fit inside `file_max_bytes`, the writer omits it and keeps the
    /// recorded stream valid within the whole-file cap.
    #[test]
    fn a_trailer_that_does_not_fit_the_whole_file_cap_is_omitted() {
        let path =
            std::env::temp_dir().join(format!("bota-omit-trailer-{}.brp", std::process::id()));
        let mut writer =
            super::ReplayWriter::open(Some(&path), Some(64 << 10), None, true).expect("writer");
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: match_info(),
        }));
        std::io::Write::flush(writer.out.as_mut().expect("open")).expect("flush");
        let stream_end = writer
            .written
            .load(std::sync::atomic::Ordering::Relaxed)
            .saturating_add(super::ZSTD_EMPTY_LAST_BLOCK.len() as u64);
        writer.file_max_bytes = stream_end;
        writer.finish();
        let size = std::fs::metadata(&path).expect("metadata").len();
        assert!(size <= stream_end, "{size} > {stream_end}");
        let trailer = bota_replay::trailer::find(&mut std::fs::File::open(&path).expect("file"))
            .expect("trailer scan");
        let mut unpacked = Vec::new();
        std::io::Read::read_to_end(
            &mut bota_client_core::UnpackedReplay::new(std::fs::File::open(&path).expect("file")),
            &mut unpacked,
        )
        .expect("stream unpacks without trailer");
        let _ = std::fs::remove_file(&path);
        assert!(trailer.is_none(), "oversized trailer must be omitted");
        assert!(!unpacked.is_empty());
    }
}

#[cfg(test)]
mod provenance_policy_tests {
    #[test]
    fn a_capped_prefix_keeps_the_trailer_gate_closed() {
        let path =
            std::env::temp_dir().join(format!("capped-trailer-policy-{}.brp", std::process::id()));
        let mut writer = super::ReplayWriter::open_with_profiles(
            Some(&path),
            Some(16_384),
            None,
            false,
            Some(bota_replay::meta::Profiles::default()),
        )
        .expect("writer");
        // Seed a real bounded metadata file, then force the stream's size-boundary decision.
        let metadata = &mut writer.meta.as_mut().expect("metadata recorder").recorder;
        metadata.start(&super::tests::match_info());
        writer.max_bytes = 0;
        writer.after_write(Ok(()));
        assert!(writer.truncated);
        assert!(writer.out.is_none(), "the capped-prefix close path ran");
        writer.finish();
        assert!(
            bota_replay::trailer::find(&mut std::fs::File::open(&path).expect("file"))
                .expect("trailer scan")
                .is_none(),
            "an unrequested trailer must not appear on a capped prefix"
        );
        std::fs::remove_file(path).expect("remove fixture");
    }
    #[test]
    fn public_provenance_does_not_enable_an_unrequested_replay_trailer() {
        let path = std::env::temp_dir().join(format!("trailer-policy-{}.brp", std::process::id()));
        let writer = super::ReplayWriter::open_with_profiles(
            Some(&path),
            None,
            None,
            false,
            Some(bota_replay::meta::Profiles::default()),
        )
        .expect("writer");
        writer.finish();
        let trailer = bota_replay::trailer::find(&mut std::fs::File::open(&path).expect("replay"))
            .expect("read");
        std::fs::remove_file(path).expect("remove fixture");
        assert!(
            trailer.is_none(),
            "profile context must respect the existing trailer gate"
        );
    }
}
