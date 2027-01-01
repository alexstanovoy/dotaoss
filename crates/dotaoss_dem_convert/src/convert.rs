//! Streaming Source 2 `.dem` / `.dem.zst` to `DotaOSS` `.drp` converter.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

#[cfg(feature = "viewer")]
use dotadem::Value;
use dotadem::combat_log::{CombatLogBuffer, CombatLogNames};
use dotadem::message::dota::{ChatEventType, LocationPing, PingSource};
use dotadem::{
    Classes, CombatLogEntry, DemoMessage, DemoReader, Entities, Entity, FieldPath, FrameKind,
    Handle, Limits, Message, Serializers, StringTables, TickClock,
};
use dotaoss_core::vision::SightCache;
use dotaoss_core::{PointSight, SightBlock, UnitIdentity, rules};
#[cfg(feature = "viewer")]
use dotaoss_proto::ReplayCamera;
#[cfg(feature = "viewer")]
use dotaoss_proto::limits::MAX_SEATS;
use dotaoss_proto::limits::{
    HERO_ITEM_SLOTS, MAX_EVENTS_PER_BATCH, MAX_LOTUS_POOLS, MAX_NEUTRAL_ARTIFACTS,
    MAX_NEUTRAL_ENCHANTMENTS, MAX_PLANTED_TREES, MAX_QUICKBUY_ITEMS, MAX_SIDE_IMAGES,
    MAX_SNAPSHOT_LOOT, MAX_SNAPSHOT_RUNES, MAX_VIEW_UNITS, STASH_SLOTS,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, AbortReason, Attribute, Attributes, BackpackView, BuybackView,
    CreepScore, CreepTier, EffectId, EntityId, EventKind, Fixed, FullRecord, GameSpan, GlyphView,
    HeroId, Inflictor, ItemId, ItemSlot, Kit, LairView, LootView, MAX_SCAN_RADARS, MatchLeave,
    MatchStats, NeutralEnchantmentView, NeutralId, NeutralOfferView, ObjectiveKind, Order,
    PauseView, Pick, PlantedTreeView, PlayerView, PoolView, QuickbuyItem, RadarView, ReplayRecord,
    RuneKind, RuneView, ScanView, SeenBy, ServerMsg, SideFacts, SkippedTick, SlotId, SlotStats,
    StatusFlags, StockView, TalentSlot, Talents, Team, TeleportView, Tick, Ticks, TreeKind,
    UnitKind, UnitView, Vec2, WorldView,
};
use dotaoss_proto::{
    Audience, Body, Heard, Line, NeutralEquipmentView, Ping, PingAt, PingKind, Speaker, TeamCall,
    TimeOfDayOverride,
};
use dotaoss_replay::limits::DEFAULT_REPLAY_MAX_BYTES;
use dotaoss_replay::writer::{ReplayBuffers, ReplayWriteStats, ReplayWriter};
use rustc_hash::{FxBuildHasher, FxHashMap, FxHashSet};

use crate::catalogue::catalogue;
use crate::chat::{SaidLine, Says, nearest_lane};
use crate::combat_units::{CombatUnit, CombatUnits, UnitRole};
use crate::derived_stats::{CasterFacts, DerivedUnit, SourceStatFacts, StatInputs, StatModifier};
use crate::draft::Draft;
use crate::events::{
    EventContext, RuneActivation, RunePickup, RuneReport, RuneReports, project_combat_log_batch,
};
use crate::fields::{
    PosPaths, believed, deadline_to_ticks_left, entity_name, entity_name_in, f32_to_fixed,
    game_time_to_tick, indexed, modifier_ticks, paths, pointed_spot, read_ability_id, read_bool,
    read_f32, read_i32, read_player_id, read_u32, read_unit_level, resolve_horn_time,
    secs_to_ticks, source2_to_vec2, team_from_dota, ticks_since, unit_name, unit_name_in,
    unit_state,
};
use crate::ground_effects::GroundEffects;
#[cfg(feature = "viewer")]
use crate::highlights::{HighlightIndex, HighlightInput};
use crate::kit::{
    BackpackHistory, KitFieldCache, KitHistory, RestingKits, fights_with_sai,
    read_controllable_unit_kit, read_courier_kit, read_hero_kit, resolve_item_id, rune_from_dota,
};
use crate::map_data::{DotaMapData, build_match_info};
use crate::modifiers::{ModifierTracker, attribute_terrorblade_illusion};
use crate::orders::{OrderActorFacts, OrderContext, OrderDecoder, ProjectileAim, TickOrders};
use crate::projectiles::ProjectileTracker;
use crate::stats::{ConvertStats, VisibilityStats};
use crate::upgrade_choice::{OrbSample, ScepterChoiceWatch};
use crate::{ConvertError, ConvertOptions};

mod aggro;
pub(crate) mod bodies;
mod combat_state;
mod early_waves;
#[cfg(feature = "viewer")]
mod item_procs;
mod mana_costs;
mod projection;
#[cfg(feature = "viewer")]
mod showcase;
mod source_events;
mod tick_passes;
mod unit_bodies;
use aggro::AggroTracker;
#[cfg(feature = "viewer")]
use combat_state::{LifecycleAndJumpTracker, RecapTracker};
use combat_state::{
    MeatHookTetherTracker, MeleeAttackTracker, RecentAimTracker, clamp_event_batch,
};
use early_waves::EarlyWaves;
use mana_costs::ManaCosts;
#[cfg(feature = "viewer")]
use projection::derive_unit_activity;
use projection::{
    ActionPhaseTracker, GatheringTracker, ShrineReadinessTracker, compute_deny_eligibility,
    compute_objective_ready, derive_forced_view, enrich_ability_cast_events, name_who_felled,
    opposing_ability_bar, populate_control_hosts, resolve_summoned_by, resolve_unit_template,
};
use source_events::SourceEvents;
use tick_passes::KnownInflictor;

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
const MAX_ZSTD_WINDOW_LOG: u32 = 27;
const MAX_PREGAME_BUFFER_TICKS: usize = 3_600;
const MAX_ENTITY_SLOTS: usize = 16_384;
const VISIBILITY_WORDS: usize = 256;
const WORLD_TREE_WORDS: usize = 64;
const MAX_STOCK_SLOTS: usize = 32;
const MAX_PLAYER_RESOURCE_SLOTS: usize = 24;
const TEAM_DATA_SLOTS: usize = 5;
const BROADCAST_TICKS: u32 = 3;

const DOTA_STATE_PRE_GAME: i32 = 4;
const DOTA_STATE_GAME_IN_PROGRESS: i32 = 5;
const DOTA_STATE_POST_GAME: i32 = 6;
#[cfg(feature = "viewer")]
const DOTA_STATE_TEAM_SHOWCASE: i32 = 8;
const DOTA_CONNECTION_ABANDONED: i32 = 4;
const SCAN_TEAMS: [Team; 2] = [Team::Radiant, Team::Dire];
const STATIC_REMNANT_MARKER: &str = "npc_dota_stormspirit_remnant";
const POINT_VISION_ADDITIVES: &[&str] = &[
    STATIC_REMNANT_MARKER,
    "npc_dota_aether_remnant",
    "npc_dota_ringmaster_wheel",
];
const DEFAULT_ZEALOT: &str = "npc_dota_chen_zealot";

/// Converts a `.dem` or `.dem.zst` file on disk into a `.drp` file.
pub fn convert_file(
    input: &Path,
    output: &Path,
    options: &ConvertOptions,
) -> Result<ConvertStats, ConvertError> {
    let (file, size) = open_input(input, options)?;
    let mut stats = convert_reader(file, output, options)?;
    stats.input_bytes = size;
    Ok(stats)
}

/// Converts a `.dem` or `.dem.zst` byte stream directly into an in-memory `.drp` byte buffer
/// with zero disk spool and the currently linked `BUILD_ID`, returning both [`ConvertStats`]
/// (including `match_id` and `truncated`) and the compressed `.drp` bytes.
///
/// Input reads are strictly capped at `options.max_input_bytes` (returning
/// [`ConvertError::InputTooLarge`] if exceeded, including for empty or skippable Zstandard
/// frames). When `options.trailer` is `false`, metadata recording and 30-second seek keyframe
/// buffering are skipped inside [`ReplayWriter::buffered_with_keyframes`].
pub fn convert_reader_buffered<R: Read>(
    reader: R,
    options: &ConvertOptions,
) -> Result<(ConvertStats, Vec<u8>), ConvertError> {
    let start = Instant::now();
    let (mut stats, writer) = convert_stream(reader, options, &mut || {
        ReplayWriter::buffered_with_keyframes(
            options.max_drp_bytes,
            options.trailer,
            options.trailer,
        )
        .map(|mut writer| {
            writer.set_origin(dotaoss_replay::meta::Origin::DotaDem);
            writer
        })
        .map_err(|source| ConvertError::Io {
            path: "<buffers>".into(),
            source,
        })
    })?;
    let (written, buffers) = writer.finish_buffered();
    record_output(&mut stats, written, start);
    Ok((
        stats,
        buffers
            .expect("the converter created a buffered writer")
            .replay,
    ))
}

/// Converts a `.dem` or `.dem.zst` file into in-memory `.drp` and metadata buffers.
///
/// When `options.trailer` is `true`, `ReplayBuffers::replay` is byte-identical to [`convert_file`]
/// (including 30-second seek keyframes and the embedded metadata trailer) and
/// `ReplayBuffers::meta` holds the standalone metadata regardless of `options.meta_path`. When
/// `options.trailer` is `false`, metadata recording and 30-second seek keyframe buffering are both
/// skipped (`ReplayBuffers::meta` is empty).
pub fn convert_buffered(
    input: &Path,
    options: &ConvertOptions,
) -> Result<(ConvertStats, ReplayBuffers), ConvertError> {
    let (file, size) = open_input(input, options)?;
    let start = Instant::now();
    let (mut stats, writer) = convert_stream(file, options, &mut || {
        ReplayWriter::buffered_with_keyframes(
            options.max_drp_bytes,
            options.trailer,
            options.trailer,
        )
        .map(|mut writer| {
            writer.set_origin(dotaoss_replay::meta::Origin::DotaDem);
            writer
        })
        .map_err(|source| ConvertError::Io {
            path: "<buffers>".into(),
            source,
        })
    })?;
    let (written, buffers) = writer.finish_buffered();
    record_output(&mut stats, written, start);
    stats.input_bytes = size;
    Ok((
        stats,
        buffers.expect("the converter created a buffered writer"),
    ))
}

fn open_input(
    input: &Path,
    options: &ConvertOptions,
) -> Result<(BufReader<File>, u64), ConvertError> {
    let meta = std::fs::metadata(input).map_err(|e| ConvertError::Io {
        path: input.display().to_string(),
        source: e,
    })?;
    if meta.len() > options.max_input_bytes {
        return Err(ConvertError::InputTooLarge {
            size: meta.len(),
            limit: options.max_input_bytes,
        });
    }
    let file = File::open(input).map_err(|e| ConvertError::Io {
        path: input.display().to_string(),
        source: e,
    })?;
    Ok((BufReader::new(file), meta.len()))
}

/// Converts a `.dem` or `.dem.zst` byte stream into a `.drp` file on disk.
pub fn convert_reader<R: Read>(
    reader: R,
    output: &Path,
    options: &ConvertOptions,
) -> Result<ConvertStats, ConvertError> {
    let start = Instant::now();
    let tmp_drp = sibling_temp_path(output, "drp");
    let tmp_meta = options
        .meta_path
        .as_deref()
        .map(|p| sibling_temp_path(p, "meta"));
    let mut temp_guard = TempOutputGuard {
        drp: Some(tmp_drp.clone()),
        meta: tmp_meta.clone(),
    };
    let (mut stats, writer) = convert_stream(reader, options, &mut || {
        ReplayWriter::open(
            Some(&tmp_drp),
            options.max_drp_bytes.or(Some(DEFAULT_REPLAY_MAX_BYTES)),
            tmp_meta.as_deref(),
            options.trailer,
        )
        .map(|mut writer| {
            writer.set_origin(dotaoss_replay::meta::Origin::DotaDem);
            writer
        })
        .map_err(|source| ConvertError::Io {
            path: output.display().to_string(),
            source,
        })
    })?;
    let written = writer.finish_with_stats();
    std::fs::rename(&tmp_drp, output).map_err(|source| ConvertError::Io {
        path: output.display().to_string(),
        source,
    })?;
    temp_guard.drp = None;
    if let (Some(tmp), Some(target)) = (tmp_meta.as_deref(), options.meta_path.as_deref()) {
        std::fs::rename(tmp, target).map_err(|source| ConvertError::Io {
            path: target.display().to_string(),
            source,
        })?;
        temp_guard.meta = None;
    }
    record_output(&mut stats, written, start);
    Ok(stats)
}

fn record_output(stats: &mut ConvertStats, written: ReplayWriteStats, start: Instant) {
    stats.truncated = written.truncated;
    stats.output_drp_bytes = written.compressed_bytes;
    stats.output_unpacked_bytes = written.unpacked_bytes;
    stats.elapsed_ms = start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
}

struct BoundedReader<R> {
    reader: std::io::Take<R>,
    count: u64,
    limit: u64,
}

impl<R: Read> BoundedReader<R> {
    fn new(reader: R, limit: u64) -> Self {
        Self {
            reader: reader.take(limit.saturating_add(1)),
            count: 0,
            limit,
        }
    }

    fn exceeded(&self) -> bool {
        self.count > self.limit
    }
}

impl<R: Read> Read for BoundedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.reader.read(buf)?;
        self.count += n as u64;
        if self.count > self.limit {
            return Err(std::io::Error::other("input exceeds max_input_bytes"));
        }
        Ok(n)
    }
}

fn convert_stream<R: Read>(
    reader: R,
    options: &ConvertOptions,
    open_writer: &mut dyn FnMut() -> Result<ReplayWriter, ConvertError>,
) -> Result<(ConvertStats, ReplayWriter), ConvertError> {
    #[cfg(feature = "viewer")]
    if let Some(receipt) = &options.dota_highlights {
        let mut input = HighlightInput::new(reader, options.max_input_bytes);
        let converted = convert_encoded(&mut input, options, open_writer);
        if input.exceeded() {
            return Err(ConvertError::InputTooLarge {
                size: input.count(),
                limit: input.limit(),
            });
        }
        let (mut stats, writer) = converted?;
        stats.input_bytes = input.verify(receipt)?;
        return Ok((stats, writer));
    }
    #[cfg(not(feature = "viewer"))]
    if options.dota_highlights.is_some() {
        return Err(ConvertError::Highlights(
            "highlight receipts require the `viewer` feature".into(),
        ));
    }

    let mut bounded = BoundedReader::new(reader, options.max_input_bytes);
    let converted = convert_encoded(&mut bounded, options, open_writer);
    if bounded.exceeded() {
        return Err(ConvertError::InputTooLarge {
            size: bounded.count,
            limit: bounded.limit,
        });
    }
    let (mut stats, writer) = converted?;
    stats.input_bytes = bounded.count;
    Ok((stats, writer))
}

fn convert_encoded<R: Read>(
    mut reader: R,
    options: &ConvertOptions,
    open_writer: &mut dyn FnMut() -> Result<ReplayWriter, ConvertError>,
) -> Result<(ConvertStats, ReplayWriter), ConvertError> {
    let mut head = [0u8; 4];
    let n = read_up_to(&mut reader, &mut head).map_err(|e| ConvertError::Io {
        path: "<reader>".into(),
        source: e,
    })?;
    if n < 4 {
        return Err(ConvertError::TruncatedInput);
    }

    let chained = std::io::Cursor::new(head).chain(reader);
    if head == ZSTD_MAGIC {
        let mut dec = zstd::stream::read::Decoder::new(chained).map_err(|e| {
            ConvertError::Decompress(format!("failed to initialize zstd decoder: {e}"))
        })?;
        dec.window_log_max(MAX_ZSTD_WINDOW_LOG).map_err(|e| {
            ConvertError::Decompress(format!("failed to set zstd window limit: {e}"))
        })?;
        let bounded = dec.take(options.max_unpacked_dem_bytes.saturating_add(1));
        run_conversion(BufReader::new(bounded), options, open_writer)
    } else {
        let bounded = chained.take(options.max_unpacked_dem_bytes.saturating_add(1));
        run_conversion(BufReader::new(bounded), options, open_writer)
    }
}

fn read_up_to<R: Read>(reader: &mut R, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => break,
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(filled)
}

fn run_conversion<R: Read>(
    reader: R,
    options: &ConvertOptions,
    open_writer: &mut dyn FnMut() -> Result<ReplayWriter, ConvertError>,
) -> Result<(ConvertStats, ReplayWriter), ConvertError> {
    let limits = Limits {
        max_file_bytes: usize::try_from(options.max_unpacked_dem_bytes).unwrap_or(usize::MAX),
        ..Limits::default()
    };
    let demo =
        DemoReader::with_limits(reader, limits).map_err(|e| ConvertError::Demo(e.to_string()))?;

    let mut conv = Converter::new(options);
    let mut tables = StringTables::new(limits);
    let mut serializers: Option<Serializers> = None;
    let mut max_classes: Option<i32> = None;
    let mut entities: Option<Entities> = None;
    let mut clock = TickClock::new();
    let mut combat_log_buf = CombatLogBuffer::new(limits);

    let mut writer = open_writer()?;

    let mut saw_stop = false;
    for frame_res in demo {
        let frame = frame_res.map_err(|e| ConvertError::Demo(e.to_string()))?;
        conv.stats.demo_frames += 1;

        // In Source 2 replays, `DEM_FileInfo` (carrying authoritative match_id and game_winner)
        // is written AFTER `DEM_Stop`. Keep scanning post-Stop frames solely for `FileInfo`.
        if saw_stop {
            if let Ok(DemoMessage::FileInfo(info)) = frame.decode()
                && let Ok(Some(g)) = info.game_info()
                && let Ok(Some(dota)) = g.dota()
            {
                if let Some(mid) = dota.match_id
                    && mid != 0
                {
                    conv.file_info_match_id = Some(mid);
                }
                if let Some(w) = dota.game_winner {
                    conv.file_info_winner = team_from_dota(w);
                }
            }
            continue;
        }

        let tick_info = clock
            .frame(frame.kind, frame.tick)
            .map_err(|e| ConvertError::Demo(e.to_string()))?;

        // Process ended ticks before applying the new frame.
        // Source 2 entity timestamps (`GameTime_t`) track `net_Tick` (`entities.server_tick()`),
        // which leads the demo frame tick by 15–30 seconds of server startup overhead.
        if let Some(ents) = entities.as_ref() {
            let srv_tick = ents.server_tick();
            for ended in tick_info.ended {
                if ended.tick >= 0 {
                    let tick_arg = if srv_tick > 0 {
                        srv_tick
                    } else {
                        ended.tick as u32
                    };
                    conv.on_tick_end(
                        ended.tick as u32,
                        tick_arg,
                        ents,
                        &tables,
                        &mut combat_log_buf,
                        &mut writer,
                    )?;
                }
            }
        }

        if frame.kind == FrameKind::Stop {
            saw_stop = true;
            continue;
        }
        let msg = frame
            .decode()
            .map_err(|e| ConvertError::Demo(e.to_string()))?;

        // Apply frame-level string tables (`DEM_StringTables`), only clearing cached modifier
        // and entity-name state when those tables are actually replaced by the snapshot.
        if let DemoMessage::StringTables(ref snapshot) = msg {
            let mut clears_modifiers = false;
            let mut clears_names = false;
            for table in snapshot.tables().flatten() {
                match table.table_name.unwrap_or_default() {
                    "ActiveModifiers" => clears_modifiers = true,
                    "EntityNames" | "ModifierNames" => clears_names = true,
                    _ => {}
                }
            }
            if clears_modifiers {
                conv.modifiers.clear();
            }
            if clears_names {
                conv.known_inflictors.get_mut().clear();
                conv.resting_kits.clear();
            }
            tables
                .apply_frame(&msg, |table, idx| {
                    conv.modifiers.observe(table, idx);
                })
                .map_err(|e| ConvertError::Demo(e.to_string()))?;
        }

        match msg {
            DemoMessage::FileHeader(header) => conv.read_header(header.build_num)?,
            // Nothing is taken from a recording that has not named its build.
            _ if !conv.header_read => {
                return Err(ConvertError::UnsupportedBuild {
                    build: None,
                    supported: crate::SUPPORTED_BUILD_NUM,
                });
            }
            DemoMessage::FileInfo(info) => {
                if let Ok(Some(g)) = info.game_info()
                    && let Ok(Some(dota)) = g.dota()
                {
                    if let Some(mid) = dota.match_id
                        && mid != 0
                    {
                        conv.file_info_match_id = Some(mid);
                    }
                    if let Some(w) = dota.game_winner {
                        conv.file_info_winner = team_from_dota(w);
                    }
                }
            }
            DemoMessage::SendTables(st) => {
                let bytes = st
                    .serializer()
                    .map_err(|e| ConvertError::Demo(e.to_string()))?;
                serializers = Some(
                    Serializers::from_bytes_with_limits(bytes, &limits)
                        .map_err(|e| ConvertError::Demo(e.to_string()))?,
                );
            }
            DemoMessage::ClassInfo(ci) if entities.is_none() => {
                if let (Some(ser), Some(mc)) = (serializers.take(), max_classes) {
                    let cls = Classes::with_limits(&ser, &ci, mc, &limits)
                        .map_err(|e| ConvertError::Demo(e.to_string()))?;
                    entities = Some(Entities::with_limits(ser, cls, limits));
                }
            }
            DemoMessage::Packet(pkt) => {
                conv.process_packet(
                    &pkt,
                    &mut tables,
                    entities.as_mut(),
                    &mut max_classes,
                    &mut combat_log_buf,
                    limits,
                )?;
            }
            // `DEM_FullPacket` is a seek keyframe snapshot; sequential replay decoding stays on
            // the authoritative `DEM_Packet` delta stream.
            _ => {}
        }

        if conv.tick_budget_spent() {
            break;
        }
    }

    // Flush final tick if pending.
    if let Some(last) = clock.finish()
        && last.tick >= 0
        && let Some(ents) = entities.as_ref()
    {
        let srv_tick = ents.server_tick();
        let tick_arg = if srv_tick > 0 {
            srv_tick
        } else {
            last.tick as u32
        };
        conv.on_tick_end(
            last.tick as u32,
            tick_arg,
            ents,
            &tables,
            &mut combat_log_buf,
            &mut writer,
        )?;
    }

    // Finalize buffered pregame if the replay ended before the 0:00 horn, then write MatchOver /
    // MatchAborted.
    conv.finish_match(entities.as_ref(), &tables, &mut writer)?;

    conv.stats.unit_observations_by_kind = conv
        .unit_observations
        .into_iter()
        .map(|(kind, count)| (format!("{kind:?}"), count))
        .collect();
    Ok((conv.stats, writer))
}

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

fn sibling_temp_path(target: &Path, suffix: &str) -> PathBuf {
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("output.{suffix}"));
    let tmp_name = format!(".{name}.tmp.{pid}.{seq}");
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

struct TempOutputGuard {
    drp: Option<PathBuf>,
    meta: Option<PathBuf>,
}

impl Drop for TempOutputGuard {
    fn drop(&mut self) {
        for path in [self.drp.take(), self.meta.take()].into_iter().flatten() {
            if let Err(err) = std::fs::remove_file(&path)
                && err.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(
                    path = %path.display(),
                    error = %err,
                    "failed to remove temporary file"
                );
            }
        }
    }
}

fn is_combat_log_kind(kind: u32) -> bool {
    matches!(
        kind,
        dotadem::kinds::dota_user_messages::COMBAT_LOG_DATA
            | dotadem::kinds::dota_user_messages::COMBAT_LOG_BULK_DATA
            | dotadem::kinds::dota_user_messages::COMBAT_LOG_DATA_HLTV
    )
}

/// Cached per-class field layout for units/heroes/couriers/objectives.
#[derive(Debug)]
struct UnitClassLayout {
    class_name: String,
    kind: ClassKind,
    /// Whether its entities stand for spells at work, which carry auras and see for a side.
    is_thinker: bool,
    pos: PosPaths,
    name_idx: Option<FieldPath>,
    unit_name_st_idx: Option<FieldPath>,
    team: Option<FieldPath>,
    watcher_fow_team: Option<FieldPath>,
    effects: Option<FieldPath>,
    unit_state64: Option<FieldPath>,
    life_state: Option<FieldPath>,
    hp: Option<FieldPath>,
    max_hp: Option<FieldPath>,
    mana: Option<FieldPath>,
    max_mana: Option<FieldPath>,
    hp_regen: Option<FieldPath>,
    hp_regen_base: Option<FieldPath>,
    mana_regen: Option<FieldPath>,
    mana_regen_base: Option<FieldPath>,
    move_speed: Option<FieldPath>,
    dmg_min: Option<FieldPath>,
    dmg_max: Option<FieldPath>,
    dmg_bonus: Option<FieldPath>,
    attack_range: Option<FieldPath>,
    bat: Option<FieldPath>,
    armor: Option<FieldPath>,
    magic_resist: Option<FieldPath>,
    day_vision: Option<FieldPath>,
    night_vision: Option<FieldPath>,
    level: Option<FieldPath>,
    str_total: Option<FieldPath>,
    agi_total: Option<FieldPath>,
    int_total: Option<FieldPath>,
    primary_attr: Option<FieldPath>,
    ability_points: Option<FieldPath>,
    total_ability_points: Option<FieldPath>,
    player_owner: Option<FieldPath>,
    hero_player_id: Option<FieldPath>,
    controllable_by_player64: Option<FieldPath>,
    owner_entity: Option<FieldPath>,
    owner_npc: Option<FieldPath>,
    respawn_penalty: Option<FieldPath>,
    reincarnating: Option<FieldPath>,
    is_phantom: Option<FieldPath>,
    is_clone: Option<FieldPath>,
    attack_cap: Option<FieldPath>,
    respawn_time: Option<FieldPath>,
    abilities: Vec<Option<FieldPath>>,
    abilities_length: Option<FieldPath>,
    items: Vec<Option<FieldPath>>,
    rune_type: Option<FieldPath>,
    phys_item_handle: Option<FieldPath>,
    network_activity: Option<FieldPath>,
    last_attack_time: Option<FieldPath>,
    replicating_hero: Option<FieldPath>,
    tower_attack_target: Option<FieldPath>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClassKind {
    Ignore,
    Hero(Option<HeroId>),
    Courier,
    SpiritBear,
    LaneCreep,
    SiegeCreep,
    NeutralCreep,
    WardObserver,
    WardSentry,
    Tower,
    Barracks,
    Ancient,
    Fountain,
    Filler,
    Outpost,
    Watcher,
    Shrine,
    LotusPool,
    TwinGate,
    Roshan,
    Banner,
    Tormentor,
    Summon,
    Additive,
    PointVision,
    GroundItem,
    Rune,
    TempTree,
    PlayerController,
}

impl UnitClassLayout {
    /// Whether an entity of the class may have a part in a view.
    fn is_in_play(&self) -> bool {
        self.is_thinker || !matches!(self.kind, ClassKind::Ignore | ClassKind::PlayerController)
    }

    /// The places of the abilities a unit has: of all there may be, as many as it tells.
    fn ability_places(&self, unit: &Entity) -> &[Option<FieldPath>] {
        let all = &self.abilities;
        let told =
            read_u32(unit, self.abilities_length.as_ref()).and_then(|n| usize::try_from(n).ok());
        &all[..told.map_or(all.len(), |length| length.min(all.len()))]
    }

    fn resolve(entities: &Entities, class_id: u32) -> Self {
        let class_name = entities
            .classes()
            .get(class_id)
            .map(|c| c.name().to_owned())
            .unwrap_or_default();
        let kind = classify_class_name(&class_name);
        let needs_unit = matches!(
            kind,
            ClassKind::Hero(_)
                | ClassKind::Courier
                | ClassKind::SpiritBear
                | ClassKind::LaneCreep
                | ClassKind::SiegeCreep
                | ClassKind::NeutralCreep
                | ClassKind::WardObserver
                | ClassKind::WardSentry
                | ClassKind::Tower
                | ClassKind::Barracks
                | ClassKind::Ancient
                | ClassKind::Fountain
                | ClassKind::Filler
                | ClassKind::Outpost
                | ClassKind::Watcher
                | ClassKind::Shrine
                | ClassKind::LotusPool
                | ClassKind::TwinGate
                | ClassKind::Roshan
                | ClassKind::Banner
                | ClassKind::Tormentor
                | ClassKind::Summon
                | ClassKind::Additive
                | ClassKind::PointVision
        );
        let is_thinker = class_name == "CDOTA_BaseNPC";
        let needs_pos = needs_unit
            || is_thinker
            || matches!(
                kind,
                ClassKind::GroundItem | ClassKind::Rune | ClassKind::TempTree
            );
        let pos = if needs_pos {
            PosPaths::resolve(entities, class_id)
        } else {
            PosPaths::default()
        };

        let [
            name_idx,
            team,
            effects,
            unit_state64,
            life_state,
            hp,
            max_hp,
            mana,
            max_mana,
            hp_regen,
            hp_regen_base,
            mana_regen,
            mana_regen_base,
            move_speed,
            dmg_min,
            dmg_max,
            dmg_bonus,
            attack_range,
            bat,
            armor,
            magic_resist,
            day_vision,
            night_vision,
            level,
            str_total,
            agi_total,
            int_total,
            primary_attr,
            ability_points,
            player_owner,
            is_phantom,
            is_clone,
            attack_cap,
            respawn_time,
            rune_type,
            phys_item_handle,
        ] = if needs_unit {
            paths(
                entities,
                class_id,
                [
                    "m_pEntity.m_nameStringTableIndex",
                    "m_iTeamNum",
                    "m_fEffects",
                    "m_nUnitState64",
                    "m_lifeState",
                    "m_iHealth",
                    "m_iMaxHealth",
                    "m_flMana",
                    "m_flMaxMana",
                    "m_flHealthThinkRegen",
                    "m_flHealthRegen",
                    "m_flManaThinkRegen",
                    "m_flManaRegen",
                    "m_iMoveSpeed",
                    "m_iDamageMin",
                    "m_iDamageMax",
                    "m_iDamageBonus",
                    "m_iAttackRange",
                    "m_flBaseAttackTime",
                    "m_flPhysicalArmorValue",
                    "m_flMagicalResistanceValue",
                    "m_iDayTimeVisionRange",
                    "m_iNightTimeVisionRange",
                    "m_iCurrentLevel",
                    "m_flStrengthTotal",
                    "m_flAgilityTotal",
                    "m_flIntellectTotal",
                    "m_iPrimaryAttribute",
                    "m_iAbilityPoints",
                    "m_nPlayerOwnerID",
                    "m_bIsPhantom",
                    "m_bIsClone",
                    "m_iAttackCapabilities",
                    "m_flRespawnTime",
                    "m_iRuneType",
                    "m_hItem",
                ],
            )
        } else if matches!(
            kind,
            ClassKind::GroundItem | ClassKind::Rune | ClassKind::TempTree
        ) {
            let [team, effects, rune_type, phys_item_handle] = paths(
                entities,
                class_id,
                ["m_iTeamNum", "m_fEffects", "m_iRuneType", "m_hItem"],
            );
            let mut arr = [None; 36];
            arr[1] = team;
            arr[2] = effects;
            arr[34] = rune_type;
            arr[35] = phys_item_handle;
            arr
        } else if kind == ClassKind::PlayerController {
            let [team, player_owner] = paths(entities, class_id, ["m_iTeamNum", "m_nPlayerID"]);
            let mut arr = [None; 36];
            arr[1] = team;
            arr[29] = player_owner;
            arr
        } else if is_thinker {
            let [team] = paths(entities, class_id, ["m_iTeamNum"]);
            let mut arr = [None; 36];
            arr[1] = team;
            arr
        } else {
            [None; 36]
        };

        let [
            unit_name_st_idx,
            hero_player_id,
            controllable_by_player64,
            owner_entity,
            owner_npc,
            respawn_penalty,
            reincarnating,
            total_ability_points,
            network_activity,
            last_attack_time,
            replicating_hero,
            tower_attack_target,
        ] = if needs_unit {
            paths(
                entities,
                class_id,
                [
                    "m_iUnitNameStringTableIndex",
                    "m_iPlayerID",
                    "m_iIsControllableByPlayer64",
                    "m_hOwnerEntity",
                    "m_hOwnerNPC",
                    "m_flRespawnTimePenalty",
                    "m_bReincarnating",
                    "m_iTotalAbilityPoints",
                    "m_NetworkActivity",
                    "m_flLastAttackTime",
                    "m_hReplicatingOtherHeroModel",
                    "m_hTowerAttackTarget",
                ],
            )
        } else {
            [None; 12]
        };

        let abilities = if matches!(
            kind,
            ClassKind::Hero(_)
                | ClassKind::Courier
                | ClassKind::SpiritBear
                | ClassKind::Summon
                | ClassKind::NeutralCreep
                | ClassKind::LaneCreep
                | ClassKind::SiegeCreep
                | ClassKind::Roshan
                | ClassKind::Tormentor
        ) {
            indexed::<32>(entities, class_id, "m_vecAbilities", "").to_vec()
        } else {
            Vec::new()
        };
        let abilities_length = entities.path(class_id, "m_vecAbilities").ok();
        let items = if matches!(
            kind,
            ClassKind::Hero(_)
                | ClassKind::Courier
                | ClassKind::SpiritBear
                | ClassKind::LotusPool
                | ClassKind::Roshan
        ) {
            indexed::<18>(entities, class_id, "m_hItems", "").to_vec()
        } else {
            Vec::new()
        };

        Self {
            class_name,
            kind,
            is_thinker,
            pos,
            name_idx,
            unit_name_st_idx,
            team,
            watcher_fow_team: (kind == ClassKind::Watcher)
                .then(|| entities.path(class_id, "m_nFoWTeam").ok())
                .flatten(),
            effects,
            unit_state64,
            life_state,
            hp,
            max_hp,
            mana,
            max_mana,
            hp_regen,
            hp_regen_base,
            mana_regen,
            mana_regen_base,
            move_speed,
            dmg_min,
            dmg_max,
            dmg_bonus,
            attack_range,
            bat,
            armor,
            magic_resist,
            day_vision,
            night_vision,
            level,
            str_total,
            agi_total,
            int_total,
            primary_attr,
            ability_points,
            total_ability_points,
            player_owner,
            hero_player_id,
            controllable_by_player64,
            owner_entity,
            owner_npc,
            respawn_penalty,
            reincarnating,
            is_phantom,
            is_clone,
            attack_cap,
            respawn_time,
            abilities,
            abilities_length,
            items,
            rune_type,
            phys_item_handle,
            network_activity,
            last_attack_time,
            replicating_hero,
            tower_attack_target,
        }
    }
}

fn classify_class_name(class: &str) -> ClassKind {
    match class {
        "CDOTAPlayerController" => ClassKind::PlayerController,
        "CDOTA_Unit_Courier" => ClassKind::Courier,
        "CDOTA_Unit_SpiritBear" => ClassKind::SpiritBear,
        "CDOTA_BaseNPC_Creep_Lane" => ClassKind::LaneCreep,
        "CDOTA_BaseNPC_Creep_Siege" => ClassKind::SiegeCreep,
        "CDOTA_BaseNPC_Creep_Neutral" => ClassKind::NeutralCreep,
        "CDOTA_NPC_Observer_Ward" => ClassKind::WardObserver,
        "CDOTA_NPC_Observer_Ward_TrueSight" => ClassKind::WardSentry,
        "CDOTA_BaseNPC_Tower" => ClassKind::Tower,
        "CDOTA_BaseNPC_Barracks" => ClassKind::Barracks,
        "CDOTA_BaseNPC_Fort" => ClassKind::Ancient,
        "CDOTA_Unit_Fountain" => ClassKind::Fountain,
        "CDOTA_BaseNPC_Building" | "CDOTA_BaseNPC_Filler" | "CDOTA_BaseNPC_Effigy_Statue" => {
            ClassKind::Filler
        }
        "CDOTA_BaseNPC_HallofFame"
        | "CDOTA_BaseNPC_NeutralItemStash"
        | "CDOTA_Unit_LoopingSound"
        | "CDOTA_Unit_Side_Gunner"
        | "CDOTA_Unit_Poogie"
        | "CDOTA_NPC_BaseBlocker" => ClassKind::Ignore,
        "CDOTA_BaseNPC_Additive" => ClassKind::Additive,
        "CDOTA_BaseNPC_Largo_Frogling" => ClassKind::PointVision,
        "CODTA_Unit_Warlock_Imp" => ClassKind::Summon,
        "CDOTA_BaseNPC_Watch_Tower" => ClassKind::Outpost,
        "CDOTA_NPC_Lantern" => ClassKind::Watcher,
        "CDOTA_BaseNPC_XP_Fountain" => ClassKind::Shrine,
        "CDOTA_BaseNPC_LotusPool" => ClassKind::LotusPool,
        "CDOTA_Unit_Twin_Gate" => ClassKind::TwinGate,
        "CDOTA_Unit_Roshan" => ClassKind::Roshan,
        "CDOTA_Unit_Roshans_Banner" => ClassKind::Banner,
        "CDOTA_Unit_Miniboss" => ClassKind::Tormentor,
        "CDOTA_Item_Physical" => ClassKind::GroundItem,
        "CDOTA_Item_Rune" => ClassKind::Rune,
        "CDOTA_TempTree" => ClassKind::TempTree,
        _ if class.starts_with("CDOTA_Unit_Hero_") => match catalogue().hero_by_name(class) {
            Some(hid) => ClassKind::Hero(Some(hid)),
            // Non-hero summons whose Source 2 class happens to start with `CDOTA_Unit_Hero_`
            // (e.g. `CDOTA_Unit_Hero_Beastmaster_Boar`, `_Hawk`, `_Thunderhide`).
            None => ClassKind::Summon,
        },
        _ if class.starts_with("CDOTA_BaseNPC_")
            || class.starts_with("CDOTA_Unit_")
            || class.starts_with("CDOTA_NPC_") =>
        {
            // Skip known non-combat cosmetic/UI/helper entities.
            if class.contains("Announcer")
                || class.contains("Shop")
                || class.contains("Wearable")
                || class.contains("CustomGame")
                || class.contains("Showcase")
                || class.contains("Data")
            {
                ClassKind::Ignore
            } else {
                ClassKind::Summon
            }
        }
        _ => ClassKind::Ignore,
    }
}

/// The kind the live server tells a unit of this name as: a body that never walks, and stands as a
/// ward does, is a ward.
fn summoned_kind(class: &str, npc: Option<&str>) -> UnitKind {
    let npc = npc.unwrap_or_default();
    if npc == "npc_dota_unit_underlord_portal" {
        UnitKind::TwinGate
    } else if npc == "npc_dota_witch_doctor_death_ward" {
        UnitKind::Summon
    } else if matches!(
        class,
        "CDOTA_Unit_VisageFamiliar" | "CDOTA_BaseNPC_Warlock_Golem"
    ) || class.starts_with("CDOTA_Unit_Brewmaster_Primal")
        || npc.starts_with("npc_dota_brewmaster_")
        || npc.starts_with("npc_dota_warlock_golem")
        || npc.starts_with("npc_dota_visage_familiar")
    {
        UnitKind::CreepHero
    } else if class.contains("Ward")
        || matches!(
            class,
            "CDOTA_NPC_Lich_Ice_Spire"
                | "CDOTA_NPC_TechiesMines"
                | "CDOTA_Unit_Undying_Tombstone"
                | "CDOTA_Unit_TemplarAssassin_PsionicTrap"
                | "CDOTA_Unit_Rattletrap_Cog"
                | "CDOTA_Unit_ZeusCloud"
                | "CDOTA_BaseNPC_Tinker_Turret"
                | "CDOTA_Unit_Clinkz_Skeleton_Army"
                | "CDOTA_BaseNPC_Clinkz_Skeleton_Army"
                | "CDOTA_Unit_IngisFatuus"
                | "CDOTA_Unit_IgnisFatuus"
                | "CDOTA_Unit_Broodmother_Web"
                | "CDOTA_Unit_Earth_Spirit_Stone"
        )
        || npc.contains("_ward")
        || matches!(
            npc,
            "npc_dota_rattletrap_cog"
                | "npc_dota_phoenix_sun"
                | "npc_dota_gyrocopter_homing_missile"
                | "npc_dota_weaver_swarm"
                | "npc_dota_grimstroke_ink_creature"
                | "npc_dota_clinkz_skeleton_archer"
                | "npc_dota_bex_tendril"
                | "npc_dota_radigull_egg"
                | "npc_dota_treant_eyes"
                | "npc_dota_unit_tidehunter_anchor"
                | "npc_dota_ember_spirit_remnant"
        )
    {
        UnitKind::WardCombat
    } else {
        UnitKind::Summon
    }
}

/// Returns whether a `ClassKind::Summon` class is a known combat summon or ward-like unit
/// explicitly handled by the converter (rather than an unexpected/unmapped entity class).
fn is_known_summon_class(class: &str) -> bool {
    matches!(
        class,
        "CDOTA_BaseNPC_Creep"
            | "CDOTA_Unit_VisageFamiliar"
            | "CDOTA_BaseNPC_Invoker_Forged_Spirit"
            | "CDOTA_BaseNPC_Warlock_Golem"
            | "CDOTA_Unit_Brewmaster_PrimalEarth"
            | "CDOTA_Unit_Brewmaster_PrimalStorm"
            | "CDOTA_Unit_Brewmaster_PrimalFire"
            | "CDOTA_Unit_Brewmaster_PrimalVoid"
            | "CDOTA_Unit_Broodmother_Spiderling"
            | "CDOTA_Unit_Bex_CosmicHorror"
            | "CDOTA_Unit_Broodmother_Web"
            | "CDOTA_Unit_Earth_Spirit_Stone"
            | "CDOTA_NPC_Techies_Minefield_Sign"
            | "CDOTA_Unit_Undying_Zombie"
            | "CDOTA_Unit_Clinkz_Skeleton_Army"
            | "CDOTA_BaseNPC_Clinkz_Skeleton_Army"
            | "CDOTA_Unit_TemplarAssassin_PsionicTrap"
            | "CDOTA_Unit_Undying_Tombstone"
            | "CDOTA_BaseNPC_Tinker_Turret"
            | "CDOTA_Unit_ZeusCloud"
            | "CDOTA_Unit_IngisFatuus"
            | "CDOTA_Unit_IgnisFatuus"
            | "CDOTA_Unit_Underlord_Portal"
            | "CDOTA_Unit_Tidehunter_Anchor"
            | "CDOTA_Unit_Elder_Titan_AncestralSpirit"
            | "CDOTA_Unit_Rattletrap_Cog"
            | "CDOTA_BaseNPC_ShadowShaman_SerpentWard"
            | "CDOTA_BaseNPC_Venomancer_PlagueWard"
            | "CDOTA_NPC_WitchDoctor_Ward"
            | "CDOTA_NPC_Lich_Ice_Spire"
            | "CDOTA_NPC_TechiesMines"
            | "CDOTA_NPC_Treant_EyesInTheForest"
            | "CDOTA_Unit_Hero_Meepo"
            | "CDOTA_Unit_AghsFort_Creature"
            | "CDOTA_BaseNPC_SDKTower"
            | "CODTA_Unit_Warlock_Imp"
            | "CDOTA_BaseNPC_Additive"
    ) || class.contains("Ward")
        || class.contains("Mine")
        || class.contains("Trap")
        || class.contains("Spirit")
        || class.contains("Familiar")
        || class.contains("Golem")
        || class.contains("Spider")
        || class.contains("Zombie")
        || class.contains("Skeleton")
        || class.contains("Turret")
        || class.contains("Hawk")
        || class.contains("Boar")
        || class.contains("Thunderhide")
        || class.contains("Bear")
        || class.contains("Treant")
        || class.contains("Eidolon")
        || class.contains("Wolf")
        || class.contains("HealingWard")
}

/// Whether a `CDOTA_BaseNPC_Additive` entity has a combat-unit row.
fn is_combat_additive(npc_name: Option<&str>) -> bool {
    npc_name.is_some_and(|n| {
        !n.is_empty()
            && !POINT_VISION_ADDITIVES.contains(&n)
            && !matches!(
                n,
                "npc_dota_base_additive"
                    | "npc_dota_slark_visual"
                    | "npc_dota_invisible_vision_source"
                    | "npc_dota_troll_warlord_axe"
                    | "npc_dota_beastmaster_axe"
            )
    })
}

/// Non-damageable / zero-HP / `EF_NODRAW`-carrying tactical combat entities that must still be
/// emitted into `WorldView::units` (Earth Spirit Stones, Broodmother Webs,
/// Techies Minefield Signs, Elder Titan Ancestral Spirit).
fn is_exempt_tactical_summon(class: &str) -> bool {
    matches!(
        class,
        "CDOTA_Unit_Earth_Spirit_Stone"
            | "CDOTA_Unit_Broodmother_Web"
            | "CDOTA_NPC_Techies_Minefield_Sign"
            | "CDOTA_Unit_Elder_Titan_AncestralSpirit"
    )
}

/// Summons Dota keeps, alive and undrawn, while there are none: Elder Titan's spirit between two
/// casts, and a Death Ward for the shots still under way once its channel is over.
fn is_put_away_undrawn(class: &str) -> bool {
    matches!(
        class,
        "CDOTA_Unit_Elder_Titan_AncestralSpirit" | "CDOTA_NPC_WitchDoctor_Ward"
    )
}

/// The converter retains the sheets of live actors whose model can briefly disappear.
fn can_hide_world_body(layout: &UnitClassLayout) -> bool {
    matches!(
        layout.kind,
        ClassKind::Hero(_)
            | ClassKind::Courier
            | ClassKind::SpiritBear
            | ClassKind::LaneCreep
            | ClassKind::SiegeCreep
            | ClassKind::NeutralCreep
    ) || (layout.kind == ClassKind::Summon
        && is_known_summon_class(&layout.class_name)
        && !is_exempt_tactical_summon(&layout.class_name))
}

/// Cached paths on `CDOTAGamerulesProxy`.
#[derive(Default)]
struct GamerulesPaths {
    handle: Option<Handle>,
    game_state: Option<FieldPath>,
    game_paused: Option<FieldPath>,
    total_paused_ticks: Option<FieldPath>,
    pause_start_tick: Option<FieldPath>,
    game_start_time: Option<FieldPath>,
    state_transition_time: Option<FieldPath>,
    pregame_start_time: Option<FieldPath>,
    game_winner: Option<FieldPath>,
    match_id64: Option<FieldPath>,
    good_glyph_cd: Option<FieldPath>,
    bad_glyph_cd: Option<FieldPath>,
    good_glyph_charges: Option<FieldPath>,
    bad_glyph_charges: Option<FieldPath>,
    good_glyph_active_end: Option<FieldPath>,
    bad_glyph_active_end: Option<FieldPath>,
    good_radar_cd: Option<FieldPath>,
    bad_radar_cd: Option<FieldPath>,
    good_radar_charges: Option<FieldPath>,
    bad_radar_charges: Option<FieldPath>,
    is_nightstalker_night: Option<FieldPath>,
    is_temporary_night: Option<FieldPath>,
    is_temporary_day: Option<FieldPath>,
    stock_team: Vec<Option<FieldPath>>,
    stock_item_id: Vec<Option<FieldPath>>,
    stock_time: Vec<Option<FieldPath>>,
    stock_count: Vec<Option<FieldPath>>,
    stock_max: Vec<Option<FieldPath>>,
}

impl GamerulesPaths {
    fn observe(&mut self, entities: &Entities, entity: &Entity) {
        if self.handle == Some(entity.handle()) {
            return;
        }
        self.handle = Some(entity.handle());
        let cls = entity.class_id();
        let [
            game_state,
            game_paused,
            total_paused_ticks,
            pause_start_tick,
            game_start_time,
            state_transition_time,
            pregame_start_time,
            game_winner,
            match_id64,
            good_glyph_cd,
            bad_glyph_cd,
            good_glyph_charges,
            bad_glyph_charges,
            good_glyph_active_end,
            bad_glyph_active_end,
            good_radar_cd,
            bad_radar_cd,
            good_radar_charges,
            bad_radar_charges,
            is_nightstalker_night,
            is_temporary_night,
            is_temporary_day,
        ] = paths(
            entities,
            cls,
            [
                "m_pGameRules.m_nGameState",
                "m_pGameRules.m_bGamePaused",
                "m_pGameRules.m_nTotalPausedTicks",
                "m_pGameRules.m_nPauseStartTick",
                "m_pGameRules.m_flGameStartTime",
                "m_pGameRules.m_flStateTransitionTime",
                "m_pGameRules.m_flPreGameStartTime",
                "m_pGameRules.m_nGameWinner",
                "m_pGameRules.m_unMatchID64",
                "m_pGameRules.m_fGoodGlyphCooldown",
                "m_pGameRules.m_fBadGlyphCooldown",
                "m_pGameRules.m_iGoodGlyphCharges",
                "m_pGameRules.m_iBadGlyphCharges",
                "m_pGameRules.m_fGoodGlyphActiveEndTime",
                "m_pGameRules.m_fBadGlyphActiveEndTime",
                "m_pGameRules.m_fGoodRadarCooldown",
                "m_pGameRules.m_fBadRadarCooldown",
                "m_pGameRules.m_iGoodRadarCharges",
                "m_pGameRules.m_iBadRadarCharges",
                "m_pGameRules.m_bIsNightstalkerNight",
                "m_pGameRules.m_bIsTemporaryNight",
                "m_pGameRules.m_bIsTemporaryDay",
            ],
        );
        self.game_state = game_state;
        self.game_paused = game_paused;
        self.total_paused_ticks = total_paused_ticks;
        self.pause_start_tick = pause_start_tick;
        self.game_start_time = game_start_time;
        self.state_transition_time = state_transition_time;
        self.pregame_start_time = pregame_start_time;
        self.game_winner = game_winner;
        self.match_id64 = match_id64;
        self.good_glyph_cd = good_glyph_cd;
        self.bad_glyph_cd = bad_glyph_cd;
        self.good_glyph_charges = good_glyph_charges;
        self.bad_glyph_charges = bad_glyph_charges;
        self.good_glyph_active_end = good_glyph_active_end;
        self.bad_glyph_active_end = bad_glyph_active_end;
        self.good_radar_cd = good_radar_cd;
        self.bad_radar_cd = bad_radar_cd;
        self.good_radar_charges = good_radar_charges;
        self.bad_radar_charges = bad_radar_charges;
        self.is_nightstalker_night = is_nightstalker_night;
        self.is_temporary_night = is_temporary_night;
        self.is_temporary_day = is_temporary_day;
        self.stock_team = indexed::<MAX_STOCK_SLOTS>(
            entities,
            cls,
            "m_pGameRules.m_vecItemStockInfo",
            "iTeamNumber",
        )
        .to_vec();
        self.stock_item_id = indexed::<MAX_STOCK_SLOTS>(
            entities,
            cls,
            "m_pGameRules.m_vecItemStockInfo",
            "nItemAbilityID",
        )
        .to_vec();
        self.stock_time = indexed::<MAX_STOCK_SLOTS>(
            entities,
            cls,
            "m_pGameRules.m_vecItemStockInfo",
            "fStockTime",
        )
        .to_vec();
        self.stock_count = indexed::<MAX_STOCK_SLOTS>(
            entities,
            cls,
            "m_pGameRules.m_vecItemStockInfo",
            "iStockCount",
        )
        .to_vec();
        self.stock_max = indexed::<MAX_STOCK_SLOTS>(
            entities,
            cls,
            "m_pGameRules.m_vecItemStockInfo",
            "iMaxCount",
        )
        .to_vec();
    }
}

/// Cached paths on `CDOTA_DataRadiant` / `CDOTA_DataDire` / `CDOTA_DataSpectator`.
#[derive(Default)]
struct TeamDataPaths {
    handle: Option<Handle>,
    visible_words: Vec<Option<FieldPath>>,
    world_tree_words: Vec<Option<FieldPath>>,
    reliable_gold: Vec<Option<FieldPath>>,
    unreliable_gold: Vec<Option<FieldPath>>,
    total_earned_gold: Vec<Option<FieldPath>>,
    total_earned_xp: Vec<Option<FieldPath>>,
    gold_lost_to_death: Vec<Option<FieldPath>>,
    net_worth: Vec<Option<FieldPath>>,
    last_hits: Vec<Option<FieldPath>>,
    denies: Vec<Option<FieldPath>>,
    buyback_cd: Vec<Option<FieldPath>>,
    hero_damage: Vec<Option<FieldPath>>,
    tower_damage: Vec<Option<FieldPath>>,
    next_power_rune_spawner: Option<FieldPath>,
    roshan_phase: Option<FieldPath>,
    roshan_phase_end: Option<FieldPath>,
    courier_handle: Vec<Option<FieldPath>>,
    lotuses_taken: Vec<Option<FieldPath>>,
    wisdom_shrines_taken: [Option<FieldPath>; TEAM_DATA_SLOTS],
    // Dota 7.42a Neutral Crafting & Madstone paths per team slot (`0..5`).
    current_madstone: Vec<Option<FieldPath>>,
    trinket_choices: Vec<Vec<Option<FieldPath>>>,
    enhancement_choices: Vec<Vec<Option<FieldPath>>>,
    selected_trinkets: Vec<Vec<Option<FieldPath>>>,
    selected_enhancements: Vec<Vec<Option<FieldPath>>>,
    times_crafted: Vec<Vec<Option<FieldPath>>>,
    quickbuys: Vec<QuickbuyPaths>,
}

/// Where a seat's quickbuy is in its side's team data.
struct QuickbuyPaths {
    length: Option<FieldPath>,
    items: [Option<FieldPath>; MAX_QUICKBUY_ITEMS],
    built_into: [Option<FieldPath>; MAX_QUICKBUY_ITEMS],
}

impl QuickbuyPaths {
    fn resolve(entities: &Entities, class: u32, team_slot: usize) -> Self {
        let list = format!("m_vecDataTeam.{team_slot:04}.m_vecItemSlots");
        Self {
            length: entities.path(class, &list).ok(),
            items: indexed(entities, class, &list, "m_nAbilityID"),
            built_into: indexed(entities, class, &list, "m_nTopLevelItemAbilityID"),
        }
    }

    fn read(&self, team_data: &Entity) -> impl Iterator<Item = QuickbuyItem> {
        let length = read_u32(team_data, self.length.as_ref()).unwrap_or(0) as usize;
        let item_at = move |path: &Option<FieldPath>| {
            read_ability_id(team_data, path.as_ref())
                .and_then(|valve_id| catalogue().item_by_valve_id(valve_id))
        };
        self.items
            .iter()
            .zip(&self.built_into)
            .take(length)
            .filter_map(move |(item, built_into)| {
                let item = item_at(item)?;
                Some(QuickbuyItem {
                    item,
                    part_of: item_at(built_into).filter(|&whole| whole != item),
                })
            })
    }
}

/// How many trees a whole forest has, by its standing bits; `None` before the game has filled them in.
fn forest_size(words: impl Iterator<Item = u64>) -> Option<usize> {
    words
        .zip((0usize..).step_by(64))
        .filter(|&(word, _)| word != 0)
        .map(|(word, base)| base + 64 - word.leading_zeros() as usize)
        .last()
}

impl TeamDataPaths {
    fn observe(&mut self, entities: &Entities, entity: &Entity, with_team_vec: bool) {
        if self.handle == Some(entity.handle()) {
            return;
        }
        self.handle = Some(entity.handle());
        let cls = entity.class_id();
        self.visible_words =
            indexed::<VISIBILITY_WORDS>(entities, cls, "m_bNPCVisibleState", "").to_vec();
        self.world_tree_words =
            indexed::<WORLD_TREE_WORDS>(entities, cls, "m_bWorldTreeState", "").to_vec();
        [
            self.next_power_rune_spawner,
            self.roshan_phase,
            self.roshan_phase_end,
        ] = paths(
            entities,
            cls,
            [
                "m_hNextPowerRuneSpawner",
                "m_eRoshanPhase",
                "m_flRoshanPhaseEndTime",
            ],
        );
        if with_team_vec {
            self.wisdom_shrines_taken =
                indexed(entities, cls, "m_vecDataTeam", "m_iWisdomShrinesTaken");
            self.reliable_gold =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iReliableGold")
                    .to_vec();
            self.unreliable_gold =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iUnreliableGold")
                    .to_vec();
            self.total_earned_gold =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iTotalEarnedGold")
                    .to_vec();
            self.total_earned_xp =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iTotalEarnedXP")
                    .to_vec();
            self.gold_lost_to_death =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iGoldLostToDeath")
                    .to_vec();
            self.net_worth =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iNetWorth").to_vec();
            self.last_hits =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iLastHitCount")
                    .to_vec();
            self.denies =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iDenyCount").to_vec();
            self.buyback_cd = indexed::<TEAM_DATA_SLOTS>(
                entities,
                cls,
                "m_vecDataTeam",
                "m_flBuybackCooldownTime",
            )
            .to_vec();
            self.hero_damage =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_flHeroDamage")
                    .to_vec();
            self.tower_damage =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_flTowerDamage")
                    .to_vec();
            self.courier_handle =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_hCourier").to_vec();
            self.lotuses_taken =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_iLotusesTaken")
                    .to_vec();
            self.current_madstone =
                indexed::<TEAM_DATA_SLOTS>(entities, cls, "m_vecDataTeam", "m_nCurrentMadstone")
                    .to_vec();
            self.trinket_choices = (0..TEAM_DATA_SLOTS)
                .map(|ts| {
                    indexed::<36>(
                        entities,
                        cls,
                        &format!("m_vecDataTeam.{ts:04}.m_vecTrinketChoices"),
                        "",
                    )
                    .to_vec()
                })
                .collect();
            self.enhancement_choices = (0..TEAM_DATA_SLOTS)
                .map(|ts| {
                    indexed::<36>(
                        entities,
                        cls,
                        &format!("m_vecDataTeam.{ts:04}.m_vecEnhancementChoices"),
                        "",
                    )
                    .to_vec()
                })
                .collect();
            self.selected_trinkets = (0..TEAM_DATA_SLOTS)
                .map(|ts| {
                    indexed::<4>(
                        entities,
                        cls,
                        &format!("m_vecDataTeam.{ts:04}.m_vecSelectedTrinkets"),
                        "",
                    )
                    .to_vec()
                })
                .collect();
            self.selected_enhancements = (0..TEAM_DATA_SLOTS)
                .map(|ts| {
                    indexed::<4>(
                        entities,
                        cls,
                        &format!("m_vecDataTeam.{ts:04}.m_vecSelectedEnhancements"),
                        "",
                    )
                    .to_vec()
                })
                .collect();
            self.times_crafted = (0..TEAM_DATA_SLOTS)
                .map(|ts| {
                    indexed::<4>(
                        entities,
                        cls,
                        &format!("m_vecDataTeam.{ts:04}.m_vecTimesCrafted"),
                        "",
                    )
                    .to_vec()
                })
                .collect();
            self.quickbuys = (0..TEAM_DATA_SLOTS)
                .map(|team_slot| QuickbuyPaths::resolve(entities, cls, team_slot))
                .collect();
        }
    }

    fn is_visible(&self, entity: &Entity, ent_idx: u32) -> bool {
        let word_idx = (ent_idx / 64) as usize;
        let bit = ent_idx % 64;
        self.visible_words
            .get(word_idx)
            .and_then(|p| p.as_ref())
            .and_then(|p| entity.u64(p))
            .is_some_and(|w| w & (1u64 << bit) != 0)
    }

    fn power_rune_forecast(&self, data: &Entity, entities: &Entities) -> Option<Vec2> {
        let handle = data.handle_at(self.next_power_rune_spawner.as_ref()?)?;
        let spawner = entities
            .by_handle(handle)
            .filter(|entity| entity.is_active())?;
        if entities.class_of(spawner)?.name() != "CDOTA_Item_RuneSpawner_Powerup" {
            return None;
        }
        let (x, y) =
            PosPaths::resolve(entities, spawner.class_id()).read_source2(entities, spawner)?;
        Some(source2_to_vec2(x, y))
    }

    fn roshan_forecast(&self, data: &Entity, now_secs: f32, tick: u32) -> Option<u32> {
        // Phase 2 is the respawn window. Earlier phases also transmit end times for
        // the public minimum wait and the Aegis timer.
        const ROSHAN_RESPAWN_WINDOW: u32 = 2;
        if read_u32(data, self.roshan_phase.as_ref())? != ROSHAN_RESPAWN_WINDOW {
            return None;
        }
        let deadline = read_f32(data, self.roshan_phase_end.as_ref())?;
        let left = deadline_to_ticks_left(deadline, now_secs);
        (left > 0).then(|| tick.saturating_add(left))
    }
}

/// CDOTATeam states whether the corresponding private team-data forecast is exact.
#[derive(Default)]
struct ForecastPermissions {
    handle: Option<Handle>,
    power_rune: Option<FieldPath>,
    roshan: Option<FieldPath>,
}

impl ForecastPermissions {
    fn observe(&mut self, entities: &Entities, entity: &Entity) {
        if self.handle == Some(entity.handle()) {
            return;
        }
        self.handle = Some(entity.handle());
        [self.power_rune, self.roshan] = paths(
            entities,
            entity.class_id(),
            [
                "m_bTeamCanSeeNextPowerRune",
                "m_bTeamCanSeeExactRoshanTimer",
            ],
        );
    }

    fn read(&self, entities: &Entities) -> Option<(bool, bool)> {
        let team = entities.by_handle(self.handle?)?;
        Some((
            read_bool(team, self.power_rune.as_ref()).unwrap_or_default(),
            read_bool(team, self.roshan.as_ref()).unwrap_or_default(),
        ))
    }
}

fn common_forecast<T: Copy + Eq>(mut forecasts: impl Iterator<Item = Option<T>>) -> Option<T> {
    let first = forecasts.next()??;
    forecasts
        .all(|forecast| forecast == Some(first))
        .then_some(first)
}

/// Cached paths on `CDOTA_PlayerResource`.
#[derive(Default)]
struct PlayerResourcePaths {
    handle: Option<Handle>,
    player_team: Vec<Option<FieldPath>>,
    connection_state: Vec<Option<FieldPath>>,
    selected_hero_id: Vec<Option<FieldPath>>,
    selected_hero_handle: Vec<Option<FieldPath>>,
    team_slot: Vec<Option<FieldPath>>,
    kills: Vec<Option<FieldPath>>,
    deaths: Vec<Option<FieldPath>>,
    assists: Vec<Option<FieldPath>>,
    level: Vec<Option<FieldPath>>,
    respawn_secs: Vec<Option<FieldPath>>,
    last_buyback_time: Vec<Option<FieldPath>>,
    pick_order: Vec<Option<FieldPath>>,
}

impl PlayerResourcePaths {
    /// The heroes of the seats that have a place in the order of picks, in that order.
    fn picks_in_order(&self, entities: &Entities, seats: &[SeatInfo]) -> Vec<(Team, HeroId)> {
        let Some(resource) = self.handle.and_then(|handle| entities.by_handle(handle)) else {
            return Vec::new();
        };
        let mut picks: Vec<_> = seats
            .iter()
            .filter_map(|seat| {
                let order = read_u32(resource, self.pick_order.get(seat.player_id)?.as_ref())?;
                (order > 0).then_some((order, seat.team, seat.hero))
            })
            .collect();
        picks.sort_unstable_by_key(|&(order, _, hero)| (order, hero));
        picks
            .into_iter()
            .map(|(_, team, hero)| (team, hero))
            .collect()
    }

    fn observe(&mut self, entities: &Entities, entity: &Entity) {
        if self.handle == Some(entity.handle()) {
            return;
        }
        self.handle = Some(entity.handle());
        let cls = entity.class_id();
        self.player_team =
            indexed::<MAX_PLAYER_RESOURCE_SLOTS>(entities, cls, "m_vecPlayerData", "m_iPlayerTeam")
                .to_vec();
        self.connection_state = indexed::<MAX_PLAYER_RESOURCE_SLOTS>(
            entities,
            cls,
            "m_vecPlayerData",
            "m_iConnectionState",
        )
        .to_vec();
        self.selected_hero_id = indexed::<MAX_PLAYER_RESOURCE_SLOTS>(
            entities,
            cls,
            "m_vecPlayerTeamData",
            "m_nSelectedHeroID",
        )
        .to_vec();
        self.selected_hero_handle = indexed::<MAX_PLAYER_RESOURCE_SLOTS>(
            entities,
            cls,
            "m_vecPlayerTeamData",
            "m_hSelectedHero",
        )
        .to_vec();
        self.team_slot = indexed::<MAX_PLAYER_RESOURCE_SLOTS>(
            entities,
            cls,
            "m_vecPlayerTeamData",
            "m_iTeamSlot",
        )
        .to_vec();
        self.kills =
            indexed::<MAX_PLAYER_RESOURCE_SLOTS>(entities, cls, "m_vecPlayerTeamData", "m_iKills")
                .to_vec();
        self.deaths =
            indexed::<MAX_PLAYER_RESOURCE_SLOTS>(entities, cls, "m_vecPlayerTeamData", "m_iDeaths")
                .to_vec();
        self.assists = indexed::<MAX_PLAYER_RESOURCE_SLOTS>(
            entities,
            cls,
            "m_vecPlayerTeamData",
            "m_iAssists",
        )
        .to_vec();
        self.level =
            indexed::<MAX_PLAYER_RESOURCE_SLOTS>(entities, cls, "m_vecPlayerTeamData", "m_iLevel")
                .to_vec();
        self.respawn_secs = indexed::<MAX_PLAYER_RESOURCE_SLOTS>(
            entities,
            cls,
            "m_vecPlayerTeamData",
            "m_iRespawnSeconds",
        )
        .to_vec();
        self.last_buyback_time = indexed::<MAX_PLAYER_RESOURCE_SLOTS>(
            entities,
            cls,
            "m_vecPlayerTeamData",
            "m_flLastBuybackTime",
        )
        .to_vec();
        self.pick_order = indexed::<MAX_PLAYER_RESOURCE_SLOTS>(
            entities,
            cls,
            "m_vecPlayerTeamData",
            "m_unPickOrder",
        )
        .to_vec();
    }
}

/// Stable seat metadata derived from `CDOTA_PlayerResource`.
#[derive(Clone, Copy, Debug)]
struct SeatInfo {
    slot: SlotId,
    player_id: usize,
    team: Team,
    team_slot: usize,
    hero: HeroId,
    hero_handle: Option<Handle>,
}

/// One buffered pregame tick before `MatchStart` is flushed (allows clean pregame hero-swap
/// recovery).
struct BufferedTick {
    tick: u32,
    #[cfg(feature = "viewer")]
    demo_tick: u32,
    #[cfg(feature = "viewer")]
    cameras: [Option<ReplayCamera>; MAX_SEATS],
    orders: TickOrders,
    quickbuys: Vec<(SlotId, Vec<QuickbuyItem>)>,
    side_facts: Option<SideFacts>,
    view: WorldView,
    events: Vec<EventKind>,
    heard: Vec<Heard>,
    leaves: Vec<SlotId>,
}

/// Ordered pregame record buffered before `MatchStart` is flushed.
enum PregameItem {
    Tick(Box<BufferedTick>),
    Pause { tick: u32, pause: PauseView },
}

struct PendingPing {
    player_id: i32,
    kind: PingKind,
    target: Option<Handle>,
    spot: Option<Vec2>,
}

/// What a ping was aimed at.
struct PingedEntity {
    index: u32,
    kind: Option<ClassKind>,
    team: Option<Team>,
}

fn ping_kind_from_source2(ping_source: Option<PingSource>, ping_type: Option<u32>) -> PingKind {
    // Dota 7.42a ping-wheel message IDs (`CDOTAMsg_LocationPing::type`):
    // 0 = regular, 1 = warning (X), 2 = on my way, 3 = retreat/caution, 4 = attack,
    // 5 = enemy vision, 6 = need vision, 7 = assist/gather, 8 = defend,
    // 9 = heart (cosmetic), 10 = badge (cosmetic).
    match ping_type {
        Some(1 | 3) => PingKind::Danger,
        Some(2) => PingKind::OnMyWay,
        Some(4) => PingKind::Attack,
        Some(5) => PingKind::EnemyVision,
        Some(6) => PingKind::NeedVision,
        Some(7) => PingKind::Gather,
        Some(8) => PingKind::Defend,
        _ if ping_source == Some(PingSource::WARNING) => PingKind::Danger,
        _ => PingKind::Regular,
    }
}

impl PendingPing {
    fn from_message(message: &LocationPing<'_>, entities: Option<&Entities>) -> Option<Self> {
        let player_id = message.player_id?;
        let ping = message.location_ping().ok().flatten()?;
        let kind = ping_kind_from_source2(ping.ping_source, ping.ping_type);
        let target = if ping.direct_ping == Some(true)
            && let Some(index) = ping.target.and_then(|id| u32::try_from(id).ok())
        {
            Some(entities?.get(index)?.handle())
        } else {
            None
        };
        let spot = ping
            .x
            .zip(ping.y)
            .and_then(|(x, y)| pointed_spot(x as f32, y as f32));
        Some(Self {
            player_id,
            kind,
            target,
            spot,
        })
    }
}

/// One active Scan radar tracked for [`WorldView::scans`].
#[derive(Clone, Copy, Debug)]
struct ActiveRadar {
    at: Vec2,
    ticks_left: u32,
    next_look: u32,
    found: bool,
    last_sample: bool,
}

#[derive(Clone, Copy)]
struct BagSaleMark {
    slot: ItemSlot,
    owner: SlotId,
    bound: Fixed,
    marked: bool,
}

struct TeleportSample {
    view: TeleportView,
    origin: Option<(EntityId, Vec2)>,
}

/// Cached identity, kind, and position of a structure entity for combat-log resolution.
type StructureEntry = (EntityId, UnitKind, Vec2);

struct TickBuildOutput {
    view: WorldView,
    events: Vec<EventKind>,
    leaves: Vec<SlotId>,
    side_facts: Option<SideFacts>,
    tower_targets: FxHashMap<EntityId, EntityId>,
    last_attack_times: FxHashMap<EntityId, f32>,
    meat_hook_caught: Vec<(EntityId, EntityId)>,
    team_vision_sources: [Vec<PointSight>; 2],
    mana_context: mana_costs::TickManaContext,
}

struct SnapshotClock {
    dotaoss_tick: u32,
    now_secs: f32,
    dt_secs: f64,
    horn_time: f32,
}

#[derive(Clone, Copy, Default)]
struct RoshanMovement {
    handle: Option<u32>,
    stops: u8,
    grab: Option<i32>,
    slam: Option<u32>,
}

impl RoshanMovement {
    fn observe(
        &mut self,
        handle: u32,
        moving: bool,
        grab: Option<i32>,
        slam: Option<u32>,
    ) -> Option<u8> {
        if self.handle != Some(handle) {
            *self = Self {
                handle: Some(handle),
                ..Self::default()
            };
        }
        let cast_grab = grab.is_some() && grab != self.grab;
        let cast_slam = slam
            .zip(self.slam)
            .is_some_and(|(now, before)| now > before);
        self.grab = grab;
        self.slam = slam;
        if !moving {
            self.stops = 0;
            return None;
        }
        if cast_grab || cast_slam {
            self.stops = self
                .stops
                .saturating_add(1)
                .min(dotaoss_core::ROSHAN_MIGRATION.max_stops);
        }
        Some(self.stops)
    }
}

#[derive(Clone, Copy)]
struct UnitStats {
    hp: Option<i32>,
    max_mana: i32,
    mana: i32,
    mana_fixed: Fixed,
    hp_regen: Fixed,
    mana_regen: Fixed,
    move_speed: i32,
    damage_min: i32,
    damage_max: i32,
    /// The bonus beside them. An entity that has no such field tells none.
    damage_bonus: Option<i32>,
    attack_range: Fixed,
    base_attack_time: Option<f32>,
    armor: Option<f32>,
    magic_resist: Option<f32>,
    day_vision: Option<i32>,
    night_vision: Option<i32>,
    attributes: Attributes,
    agility_present: bool,
    primary: Option<Attribute>,
    attack_cap: Option<i32>,
}

impl UnitStats {
    fn read(entity: &Entity, layout: &UnitClassLayout) -> Self {
        let integer = |path: &Option<FieldPath>| read_i32(entity, path.as_ref());
        let float = |path: &Option<FieldPath>| read_f32(entity, path.as_ref());
        let max_mana = float(&layout.max_mana).unwrap_or(0.0).max(0.0);
        let mana = float(&layout.mana).unwrap_or(0.0).clamp(0.0, max_mana);
        let damage_min = integer(&layout.dmg_min).unwrap_or(0).max(0);
        let damage_max = integer(&layout.dmg_max)
            .unwrap_or(damage_min)
            .max(damage_min);
        let (attributes, agility_present) =
            if matches!(layout.kind, ClassKind::Hero(_) | ClassKind::SpiritBear) {
                let agility = float(&layout.agi_total);
                (
                    Attributes {
                        strength: float(&layout.str_total).map_or(Fixed::ZERO, f32_to_fixed),
                        agility: agility.map_or(Fixed::ZERO, f32_to_fixed),
                        intelligence: float(&layout.int_total).map_or(Fixed::ZERO, f32_to_fixed),
                    },
                    agility.is_some(),
                )
            } else {
                (Attributes::ZERO, false)
            };
        let primary = if matches!(layout.kind, ClassKind::Hero(_)) {
            match integer(&layout.primary_attr) {
                Some(0) => Some(Attribute::Strength),
                Some(1) => Some(Attribute::Agility),
                Some(2) => Some(Attribute::Intelligence),
                _ => None,
            }
        } else {
            None
        };
        Self {
            hp: integer(&layout.hp),
            max_mana: believed(max_mana as i32),
            mana: believed(mana as i32),
            mana_fixed: f32_to_fixed(mana),
            hp_regen: float(&layout.hp_regen)
                .or_else(|| float(&layout.hp_regen_base))
                .map_or(Fixed::ZERO, regeneration),
            mana_regen: float(&layout.mana_regen)
                .or_else(|| float(&layout.mana_regen_base))
                .map_or(Fixed::ZERO, regeneration),
            move_speed: integer(&layout.move_speed).unwrap_or(0).max(0),
            damage_min,
            damage_max,
            damage_bonus: integer(&layout.dmg_bonus),
            attack_range: integer(&layout.attack_range)
                .map_or(Fixed::ZERO, |v| Fixed::from_int(v.max(0))),
            base_attack_time: float(&layout.bat),
            armor: float(&layout.armor),
            magic_resist: float(&layout.magic_resist),
            day_vision: integer(&layout.day_vision),
            night_vision: integer(&layout.night_vision),
            attributes,
            agility_present,
            primary,
            attack_cap: integer(&layout.attack_cap),
        }
    }
}

const fn team_bucket(team: Team) -> usize {
    match team {
        Team::Radiant => 0,
        Team::Dire => 1,
        Team::Neutral => 2,
        Team::Demo => 3,
    }
}

/// Core conversion state machine across ticks.
struct Converter {
    stats: ConvertStats,
    /// The map of the build that recorded the replay.
    map_data: &'static DotaMapData,
    /// Whether the header, which opens a recording and names its build, has been read.
    header_read: bool,
    /// Whether the replay's forest was found to be the one of `map_data`.
    forest_checked: bool,
    unit_observations: FxHashMap<UnitKind, u64>,
    /// Handles of the unowned creeps Source has drawn at least once. Source creates a wave's
    /// lane creeps and a camp's neutrals undrawn ahead of their spawn; until it first draws one,
    /// the creep is not yet in the match, as no unit of the live server is before it spawns.
    drawn_creeps: FxHashSet<u32>,
    anonymize_names: bool,
    layouts: FxHashMap<u32, UnitClassLayout>,
    name_idx_paths: RefCell<Vec<Option<Option<FieldPath>>>>,
    known_inflictors: RefCell<FxHashMap<u32, KnownInflictor>>,
    // Inactive entities can update without an event. Cache only active snapshot units.
    unit_stats: FxHashMap<u32, UnitStats>,
    kit_cache: KitFieldCache,
    resting_kits: RestingKits,
    gamerules: GamerulesPaths,
    draft: Draft,
    // Captured base Ability Draft abilities per `(player_id, hero_ability_place)` at draft
    // completion so match-end sub-ability swaps do not overwrite `DotaAbilityPick` metadata.
    drafted_hero_abilities: BTreeMap<(i32, usize), AbilityId>,
    radiant_data: TeamDataPaths,
    dire_data: TeamDataPaths,
    spectator_data: TeamDataPaths,
    forecast_permissions: [ForecastPermissions; 2],
    /// The names the demo gives Radiant and Dire (`CDOTATeam::m_szTeamname`), when it has them.
    #[cfg(feature = "viewer")]
    team_names: [Option<String>; 2],
    player_resource: PlayerResourcePaths,
    modifiers: ModifierTracker,
    projectiles: ProjectileTracker,
    orders: OrderDecoder,

    // Stable `EntityId` generation per Source 2 entity index (1..).
    slot_serial: Vec<Option<u32>>,
    slot_generation: Vec<u32>,
    illusion_births: FxHashMap<u32, (Handle, u32)>,
    // Generational / monotonic IDs for planted temp trees keyed by full Source 2 handle.
    temp_tree_ids: FxHashMap<u32, u32>,
    next_temp_tree_id: u32,
    // Track per-unit `(actor_ent_idx, ab_or_item_ent_idx)`, per-unit `(actor_ent_idx, AbilityId)`
    // (for multi-unit group casts referencing a sibling's ability entity), and seat-level
    // `(SlotId, ent_idx)` mappings from the previous tick so orders resolve accurately for heroes,
    // clones, couriers, Spirit Bear, and controllable summons.
    unit_ability_entity_map: FxHashMap<(u32, u32), (AbilitySlot, bool)>,
    unit_ability_id_map: FxHashMap<(u32, AbilityId), (AbilitySlot, bool)>,
    ability_entity_map: FxHashMap<(SlotId, u32), (AbilitySlot, bool)>,
    unit_item_entity_map: FxHashMap<(u32, u32), (ItemSlot, ItemId)>,
    bag_sale_marks: FxHashMap<(Handle, Handle), BagSaleMark>,
    item_entity_map: FxHashMap<(SlotId, u32), (ItemSlot, ItemId)>,
    // Remember all structure entities by `(name, team)` even after deletion so combat log deaths
    // resolve unambiguously for duplicate template names (`Tower4`, `Filler`) using `died_structures`.
    structure_index: [BTreeMap<String, Vec<StructureEntry>>; 4],
    prev_alive_structures: BTreeSet<EntityId>,
    died_structures_this_tick: BTreeSet<EntityId>,
    // Remember primary hero `EntityId` once spawned so dead heroes keep their handle.
    hero_entity_id: FxHashMap<SlotId, EntityId>,
    // Remember each seat's active courier entity index for empty-unit courier SELL_ITEM orders.
    seat_couriers: FxHashMap<SlotId, u32>,
    // Remember last known hero key -> (SlotId, EntityId, Team) for combat log attribution.
    hero_key_map: FxHashMap<&'static str, (SlotId, EntityId, Team)>,
    // Remember owned summon/ward/bear NPC name -> owning hero (SlotId, EntityId, Team) for combat log.
    summon_owner_map: [FxHashMap<String, (SlotId, EntityId, Team)>; 4],
    // The units of the latest samples by NPC name, so a combat log line finds the very bear, clone,
    // illusion or ward it names instead of its owner's hero.
    combat_units: CombatUnits,
    // Remember last known neutral crafting offer & craft counts per slot (7.42a Madstone/offers).
    prev_neutral_crafting: FxHashMap<SlotId, NeutralOfferView>,
    prev_neutral_crafts: FxHashMap<SlotId, [u16; 4]>,
    prev_quickbuys: FxHashMap<SlotId, Vec<QuickbuyItem>>,
    // Remember last known level per hero to emit LevelUp events if combat log omits one.
    prev_hero_level: FxHashMap<SlotId, u8>,
    emitted_hero_levels: FxHashMap<EntityId, u8>,
    // Remember previous talent/attribute-bonus state `(learned, attribute_bonus, may_learn_attr)`
    // to synthesize `Order::LearnTalent` and `Order::LearnAttributeBonus` (which Source 2 7.42a
    // omits from `SpectatorUnitOrders`).
    prev_talents: FxHashMap<SlotId, (Talents, u8, bool)>,
    /// By raw entity handle, as modifiers name whoever laid them.
    caster_facts: FxHashMap<u32, CasterFacts>,
    /// What was found out this tick of the casters that are no seat's own hero: summons, creeps,
    /// towers and second bodies, each of which lays its modifiers on many.
    other_casters: RefCell<FxHashMap<u32, Option<CasterFacts>>>,
    /// Latched cast-time caster-to-victim distance (whole units) per active Sinister Gaze
    /// modifier instance so pull speed stays constant while the victim walks toward Lich.
    sinister_gaze_dist: BTreeMap<(u32, i32, i32, u32), i32>,
    // Follows each Invoker's orbs until the numbered Scepter option it chose shows (the replay has
    // no order for it): see `upgrade_choice`.
    scepter_choices: FxHashMap<SlotId, ScepterChoiceWatch>,
    // Remember per-entity visible ability ID sequence for `UnitView::ability_layout_epoch`.
    prev_ability_layout: FxHashMap<u32, (Vec<AbilityId>, u32)>,
    kit_history: KitHistory,
    // Remember which items have passed through a hero's backpack (`(slot, item_ent_idx) -> true`).
    backpack_seen_items: BackpackHistory,
    // Remember active teleports from the previous tick to emit `EventKind::Teleported` diffs.
    prev_teleports: BTreeMap<(SlotId, Option<EntityId>), TeleportSample>,
    // Teleporting body entity IDs paired with the current tick's `build_teleports` output.
    pending_teleport_bodies: RefCell<Vec<(Option<EntityId>, TeleportView)>>,
    // Remember when each hero died (Source 2 GameTime_t) so `Kit::sellable_slots` marks items
    // purchased after death as refundable while dead (matching `dotaoss_server::sale_while_down`).
    hero_died_at_secs: FxHashMap<SlotId, f32>,
    source_events: SourceEvents,
    ground_effects: GroundEffects,
    // Remember each hero's stored rune to distinguish a release from a direct pickup.
    prev_bottled_rune: FxHashMap<SlotId, Option<RuneKind>>,
    rune_pickups: Vec<RunePickup>,
    rune_reports: RuneReports,
    pings: Vec<PendingPing>,
    // What was said since the last tick, in order; pauses hold it for the next playable tick,
    // while pre-match lines move to `prematch_said` and emit with `tick: None` at `MatchStart`.
    said: Vec<SaidLine>,
    prematch_said: Vec<SaidLine>,
    // Where each observer team last saw an opposing hero.
    last_seen: FxHashMap<(Team, HeroId), Vec2>,
    // Diff trackers for world events (runes, LotusPlucked, Captured, MegaCreeps).
    prev_rune_ids: BTreeSet<EntityId>,
    lotus_stock: LotusStock,
    prev_lotuses_taken: FxHashMap<SlotId, u32>,
    prev_capturable_team: FxHashMap<EntityId, Team>,
    mega_creeps_emitted: [bool; 2],
    // Track pause state (`Some(tick)` while paused) so same-tick `ServerMsg::Spectate` pause
    // updates are emitted on pause entry and exit (matching `dotaoss_server`'s pause protocol).
    paused_at_tick: Option<u32>,
    last_written_view: Option<WorldView>,
    last_written_side_facts: Option<SideFacts>,
    pending_pause_by: Option<SlotId>,
    active_pause_by: Option<SlotId>,
    pause_economy: Vec<CombatLogEntry<'static>>,
    pause_boundary_events: Vec<EventKind>,
    shrine_readiness: ShrineReadinessTracker,
    gathering: GatheringTracker,
    action_phases: ActionPhaseTracker,
    aggro: AggroTracker,
    mana_costs: ManaCosts,
    early_waves: EarlyWaves,
    melee_attacks: MeleeAttackTracker,
    #[cfg(feature = "viewer")]
    lifecycle_jumps: LifecycleAndJumpTracker,
    #[cfg(feature = "viewer")]
    recaps: RecapTracker,
    recent_aims: RecentAimTracker,
    hook_tethers: MeatHookTetherTracker,
    // Shared terrain + forest `SightCache` for honest FoW on runes, loot, and projectiles.
    sight_cache: SightCache,
    // Remember previously felled trees for TreeFelled / TreeGrew diff events.
    prev_felled_trees: Vec<u32>,
    // Track per-side Scan state for `WorldView::scans`.
    prev_scan_charges: [Option<u8>; 2],
    last_scan_clock: Option<u32>,
    active_radars: [Vec<ActiveRadar>; 2],
    // Track Roshan lair state for LairView.
    roshan_falls: u32,
    roshan_fell_at: Option<u32>,
    roshan_alive_seen: SeenBy,
    roshan_entity: Option<EntityId>,
    roshan_movement: RoshanMovement,
    tormentor_entity: Option<EntityId>,
    // Track player controller entindex -> player_id and team (for non-roster spectator/coach check).
    controller_to_player_id: FxHashMap<i32, i32>,
    controller_team: FxHashMap<i32, i32>,
    // Track per-seat abandon state to emit `ReplayRecord::Leave` once.
    abandoned_slots: BTreeSet<SlotId>,
    leaves: Vec<MatchLeave>,

    // Match lifecycle state.
    current_game_state: i32,
    #[cfg(feature = "viewer")]
    showcase: Option<showcase::Capture>,
    post_game_emitted: bool,
    file_info_match_id: Option<u64>,
    file_info_winner: Option<Team>,
    observed_winner: Option<Team>,
    match_started: bool,
    active_picks: Vec<Pick>,
    active_seats: Vec<SeatInfo>,
    player_id_to_slot: FxHashMap<i32, SlotId>,
    #[cfg(feature = "viewer")]
    recorded_cameras: [Option<ReplayCamera>; MAX_SEATS],
    #[cfg(feature = "viewer")]
    highlights: HighlightIndex,
    pregame_buffer: Vec<PregameItem>,
    // Ticks accepted for output, buffered or written. `admit_tick` is the only way a tick reaches
    // the output, so `max_ticks` also bounds the pregame buffer that `flush_match_start` writes in
    // one burst, and the tick the frame loop flushes after it stops.
    admitted_ticks: u32,
    max_ticks: u32,
    last_emitted_tick: Option<u32>,
    last_now_secs: Option<f32>,
    // Source's own tick of the last frame processed: the raw timeline combat log entries speak in,
    // which `last_now_secs` plus the paused total does not reproduce across a pause start.
    last_server_tick: Option<u32>,
    last_slot_stats: Vec<SlotStats>,
}

impl Converter {
    fn new(options: &ConvertOptions) -> Self {
        Self {
            stats: ConvertStats::default(),
            map_data: DotaMapData::latest(),
            header_read: false,
            forest_checked: false,
            unit_observations: FxHashMap::default(),
            drawn_creeps: FxHashSet::default(),
            anonymize_names: options.anonymize_names,
            layouts: FxHashMap::default(),
            name_idx_paths: RefCell::default(),
            known_inflictors: RefCell::default(),
            unit_stats: FxHashMap::default(),
            kit_cache: KitFieldCache::default(),
            resting_kits: RestingKits::default(),
            gamerules: GamerulesPaths::default(),
            draft: Draft::default(),
            drafted_hero_abilities: BTreeMap::new(),
            radiant_data: TeamDataPaths::default(),
            dire_data: TeamDataPaths::default(),
            spectator_data: TeamDataPaths::default(),
            forecast_permissions: Default::default(),
            #[cfg(feature = "viewer")]
            team_names: Default::default(),
            player_resource: PlayerResourcePaths::default(),
            modifiers: ModifierTracker::new(),
            projectiles: ProjectileTracker::new(),
            orders: OrderDecoder::new(),
            slot_serial: vec![None; MAX_ENTITY_SLOTS],
            slot_generation: vec![0; MAX_ENTITY_SLOTS],
            illusion_births: FxHashMap::default(),
            temp_tree_ids: FxHashMap::default(),
            next_temp_tree_id: 0,
            unit_ability_entity_map: FxHashMap::default(),
            unit_ability_id_map: FxHashMap::default(),
            ability_entity_map: FxHashMap::default(),
            unit_item_entity_map: FxHashMap::default(),
            bag_sale_marks: FxHashMap::default(),
            item_entity_map: FxHashMap::default(),
            structure_index: std::array::from_fn(|_| BTreeMap::new()),
            prev_alive_structures: BTreeSet::new(),
            died_structures_this_tick: BTreeSet::new(),
            hero_entity_id: FxHashMap::default(),
            seat_couriers: FxHashMap::default(),
            hero_key_map: FxHashMap::default(),
            summon_owner_map: std::array::from_fn(|_| FxHashMap::default()),
            combat_units: CombatUnits::default(),
            prev_neutral_crafting: FxHashMap::default(),
            prev_neutral_crafts: FxHashMap::default(),
            prev_quickbuys: FxHashMap::default(),
            prev_hero_level: FxHashMap::default(),
            emitted_hero_levels: FxHashMap::default(),
            prev_talents: FxHashMap::default(),
            caster_facts: FxHashMap::default(),
            other_casters: RefCell::default(),
            sinister_gaze_dist: BTreeMap::new(),
            scepter_choices: FxHashMap::default(),
            prev_ability_layout: FxHashMap::default(),
            kit_history: KitHistory::default(),
            backpack_seen_items: FxHashMap::default(),
            prev_teleports: BTreeMap::new(),
            pending_teleport_bodies: RefCell::new(Vec::new()),
            hero_died_at_secs: FxHashMap::default(),
            source_events: SourceEvents::default(),
            ground_effects: GroundEffects::default(),
            prev_bottled_rune: FxHashMap::default(),
            rune_pickups: Vec::new(),
            rune_reports: RuneReports::default(),
            pings: Vec::new(),
            said: Vec::new(),
            prematch_said: Vec::new(),
            last_seen: FxHashMap::default(),
            prev_rune_ids: BTreeSet::new(),
            lotus_stock: LotusStock::default(),
            prev_lotuses_taken: FxHashMap::default(),
            prev_capturable_team: FxHashMap::default(),
            mega_creeps_emitted: [false; 2],
            paused_at_tick: None,
            last_written_view: None,
            last_written_side_facts: None,
            pending_pause_by: None,
            active_pause_by: None,
            pause_economy: Vec::new(),
            pause_boundary_events: Vec::new(),
            shrine_readiness: ShrineReadinessTracker::default(),
            gathering: GatheringTracker::default(),
            action_phases: ActionPhaseTracker::default(),
            aggro: AggroTracker::default(),
            mana_costs: ManaCosts::default(),
            early_waves: EarlyWaves::default(),
            melee_attacks: MeleeAttackTracker::default(),
            #[cfg(feature = "viewer")]
            lifecycle_jumps: LifecycleAndJumpTracker::default(),
            #[cfg(feature = "viewer")]
            recaps: RecapTracker::default(),
            recent_aims: RecentAimTracker::default(),
            hook_tethers: MeatHookTetherTracker::default(),
            sight_cache: SightCache::new(),
            prev_felled_trees: Vec::new(),
            prev_scan_charges: [None; 2],
            last_scan_clock: None,
            active_radars: [Vec::new(), Vec::new()],
            roshan_falls: 0,
            roshan_fell_at: None,
            roshan_alive_seen: SeenBy::default(),
            roshan_entity: None,
            roshan_movement: RoshanMovement::default(),
            tormentor_entity: None,
            controller_to_player_id: FxHashMap::default(),
            controller_team: FxHashMap::default(),
            abandoned_slots: BTreeSet::new(),
            leaves: Vec::new(),
            current_game_state: 0,
            #[cfg(feature = "viewer")]
            showcase: None,
            post_game_emitted: false,
            file_info_match_id: None,
            file_info_winner: None,
            observed_winner: None,
            match_started: false,
            active_picks: Vec::new(),
            active_seats: Vec::new(),
            player_id_to_slot: FxHashMap::default(),
            #[cfg(feature = "viewer")]
            recorded_cameras: [None; MAX_SEATS],
            #[cfg(feature = "viewer")]
            highlights: HighlightIndex::new(options.dota_highlights.as_ref()),
            pregame_buffer: Vec::new(),
            admitted_ticks: 0,
            max_ticks: options.max_ticks,
            last_emitted_tick: None,
            last_now_secs: None,
            last_server_tick: None,
            last_slot_stats: Vec::new(),
        }
    }

    /// Returns a deterministic, stable `EntityId` for a Source 2 entity.
    fn entity_id(&mut self, entity: &Entity) -> EntityId {
        let idx = entity.index() as usize;
        if idx >= self.slot_serial.len() {
            return EntityId::new(entity.index(), entity.serial().max(1));
        }
        let serial = entity.serial();
        if self.slot_serial[idx] != Some(serial) {
            self.slot_serial[idx] = Some(serial);
            self.slot_generation[idx] = self.slot_generation[idx].saturating_add(1).max(1);
        }
        EntityId::new(entity.index(), self.slot_generation[idx])
    }

    fn planted_tree_id(&mut self, handle: Handle) -> u32 {
        *self.temp_tree_ids.entry(handle.raw()).or_insert_with(|| {
            let id = self.next_temp_tree_id;
            self.next_temp_tree_id = id.wrapping_add(1);
            id
        })
    }

    fn prune_planted_tree_ids(&mut self, live_handles: &FxHashSet<u32>) {
        self.temp_tree_ids
            .retain(|raw, _| live_handles.contains(raw));
    }

    fn peek_entity_id(&self, ent_idx: u32) -> Option<EntityId> {
        let idx = ent_idx as usize;
        let generation = *self.slot_generation.get(idx)?;
        if generation == 0 || self.slot_serial.get(idx).copied().flatten().is_none() {
            return None;
        }
        Some(EntityId::new(ent_idx, generation))
    }

    fn note_illusion_birth(&mut self, handle: Handle, created_at: u32) -> bool {
        let index = handle.index();
        if let Some(&(old_handle, old_time)) = self.illusion_births.get(&index)
            && old_handle == handle
        {
            if created_at <= old_time {
                return created_at == old_time;
            }
            // Source 2 reuses even the serial of some illusion slots. The creating
            // modifier identifies the new life before any references to it are emitted.
            self.slot_serial[index as usize] = None;
        }
        self.illusion_births.insert(index, (handle, created_at));
        true
    }

    fn process_packet(
        &mut self,
        pkt: &dotadem::message::demo::Packet<'_>,
        tables: &mut StringTables,
        mut entities: Option<&mut Entities>,
        max_classes: &mut Option<i32>,
        combat_log_buf: &mut CombatLogBuffer,
        limits: Limits,
    ) -> Result<(), ConvertError> {
        let mut packet_combat_msgs: Vec<(u32, Vec<u8>)> = Vec::new();
        for net_res in pkt.messages_with_limits(limits) {
            let net = net_res.map_err(|e| ConvertError::Demo(e.to_string()))?;
            if is_combat_log_kind(net.kind) {
                packet_combat_msgs.push((net.kind, net.payload.to_vec()));
                continue;
            }
            let decoded = net
                .decode()
                .map_err(|e| ConvertError::Demo(e.to_string()))?;
            self.handle_net_message(&decoded, tables, entities.as_deref_mut(), max_classes)?;
        }
        for (kind, payload) in &packet_combat_msgs {
            if combat_log_buf.push_net_message(*kind, payload).is_err() {
                self.stats.combat_log_errors += 1;
            }
        }
        Ok(())
    }

    fn handle_net_message(
        &mut self,
        msg: &Message<'_>,
        tables: &mut StringTables,
        mut entities: Option<&mut Entities>,
        max_classes: &mut Option<i32>,
    ) -> Result<(), ConvertError> {
        match msg {
            Message::ServerInfo(info) => {
                *max_classes = info.max_classes;
            }
            Message::CreateStringTable(_)
            | Message::UpdateStringTable(_)
            | Message::ClearAllStringTables(_) => {
                if matches!(msg, Message::ClearAllStringTables(_)) {
                    self.modifiers.clear();
                    self.known_inflictors.get_mut().clear();
                    self.resting_kits.clear();
                }
                tables
                    .apply_message(msg, |table, idx| {
                        let observed = self.modifiers.observe(table, idx);
                        #[cfg(feature = "viewer")]
                        if let Some((effect, modifier)) = observed {
                            self.source_events
                                .item_procs
                                .observe_modifier(effect, modifier);
                        }
                        #[cfg(not(feature = "viewer"))]
                        let _ = observed;
                    })
                    .map_err(|e| ConvertError::Demo(e.to_string()))?;
            }
            Message::Tick(_) => {
                if let Some(ents) = entities.as_deref_mut() {
                    ents.apply_message(msg, tables)
                        .map_err(|e| ConvertError::Demo(e.to_string()))?;
                }
            }
            Message::PacketEntities(_) => {
                if let Some(ents) = entities.as_deref_mut() {
                    ents.apply_message(msg, tables)
                        .map_err(|e| ConvertError::Demo(e.to_string()))?;
                    for ev in ents.events() {
                        self.unit_stats.remove(&ev.index);
                        self.known_inflictors.get_mut().remove(&ev.index);
                        self.resting_kits.entity_changed(ev.index);
                        let Some(ent) = ents.get(ev.index) else {
                            continue;
                        };
                        let cls_name = ents
                            .classes()
                            .get(ent.class_id())
                            .map(|c| c.name())
                            .unwrap_or("");
                        match cls_name {
                            "CDOTAGamerulesProxy" => {
                                self.gamerules.observe(ents, ent);
                                if let Some(gs) = read_i32(ent, self.gamerules.game_state.as_ref())
                                {
                                    self.current_game_state = gs;
                                }
                                self.draft.observe(ents, ent, self.current_game_state);
                            }
                            "CDOTA_DataRadiant" => self.radiant_data.observe(ents, ent, true),
                            "CDOTA_DataDire" => self.dire_data.observe(ents, ent, true),
                            "CDOTA_DataSpectator" => self.spectator_data.observe(ents, ent, false),
                            "CDOTATeam" => {
                                let team_path = ents.path(ent.class_id(), "m_iTeamNum").ok();
                                let team =
                                    read_i32(ent, team_path.as_ref()).and_then(team_from_dota);
                                if let Some(team @ (Team::Radiant | Team::Dire)) = team {
                                    self.forecast_permissions[team_bucket(team)].observe(ents, ent);
                                    #[cfg(feature = "viewer")]
                                    {
                                        let name_path =
                                            ents.path(ent.class_id(), "m_szTeamname").ok();
                                        self.team_names[team_bucket(team)] = name_path
                                            .and_then(|path| match ent.get(&path) {
                                                Some(Value::String(bytes)) => {
                                                    std::str::from_utf8(bytes)
                                                        .ok()
                                                        .map(str::to_owned)
                                                }
                                                _ => None,
                                            })
                                            .filter(|name| !name.is_empty());
                                    }
                                }
                            }
                            "CDOTA_PlayerResource" => self.player_resource.observe(ents, ent),
                            "CDOTAPlayerController" => {
                                let layout =
                                    self.layouts.entry(ent.class_id()).or_insert_with(|| {
                                        UnitClassLayout::resolve(ents, ent.class_id())
                                    });
                                if let Some(pid) = read_player_id(ent, layout.player_owner.as_ref())
                                {
                                    self.controller_to_player_id.insert(ent.index() as i32, pid);
                                }
                                if let Some(t) = read_i32(ent, layout.team.as_ref()) {
                                    self.controller_team.insert(ent.index() as i32, t);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Message::SpectatorUnitOrders(ord) => {
                if (matches!(
                    self.current_game_state,
                    DOTA_STATE_PRE_GAME | DOTA_STATE_GAME_IN_PROGRESS
                ) || (self.current_game_state == DOTA_STATE_POST_GAME
                    && self.match_started
                    && !self.post_game_emitted))
                    && let Some(ents) = entities.as_deref()
                {
                    self.decode_order(ord, ents, tables);
                }
            }
            Message::ChatEvent(chat) => {
                if chat.event_type == Some(ChatEventType::PAUSED)
                    && let Some(pid) = chat.playerid_1
                    && let Some(&slot) = self.player_id_to_slot.get(&pid)
                {
                    self.pending_pause_by = Some(slot);
                }
                self.source_events.chat(chat);
                if self.rune_pickups.len() < MAX_EVENTS_PER_BATCH
                    && let Some(pickup) = RunePickup::from_chat(chat)
                {
                    self.rune_pickups.push(pickup);
                }
            }
            Message::OverheadEvent(message) => {
                self.source_events.miss(message, entities.as_deref())
            }
            Message::ParticleManager(message) => {
                self.ground_effects.observe(message);
                #[cfg(feature = "viewer")]
                self.source_events.item_procs.observe(message, |handle| {
                    let ((x, y), _) =
                        projectile_body_position(entities.as_deref()?, &self.layouts, handle)?;
                    Some(source2_to_vec2(x, y))
                });
            }
            Message::SoundEventStart(message) => {
                #[cfg(feature = "viewer")]
                self.source_events
                    .item_procs
                    .observe_sound(message, |index| {
                        entities
                            .as_deref()?
                            .get(index)
                            .filter(|entity| entity.is_active())
                            .map(Entity::handle)
                    });
                #[cfg(not(feature = "viewer"))]
                let _ = message;
            }
            Message::LocationPing(ping) => {
                if self.pings.len() < MAX_EVENTS_PER_BATCH
                    && let Some(ping) = PendingPing::from_message(ping, entities.as_deref())
                {
                    self.pings.push(ping);
                }
            }
            Message::ChatMessage(message) => self.hear(SaidLine::typed(message)),
            Message::ChatWheel(message) => self.hear(SaidLine::picked(message)),
            Message::TrackingProjectile(tp) => {
                self.source_events.attack(tp);
                if let Some(ents) = entities.as_deref() {
                    let unit_pos_team =
                        |handle| projectile_body_position(ents, &self.layouts, handle);
                    let resolve_inf = |raw_handle: u32| -> Option<Inflictor> {
                        let h = Handle::from_raw(raw_handle);
                        if !h.is_valid() {
                            return None;
                        }
                        let ent = ents.by_handle(h)?;
                        let path = ents
                            .path(ent.class_id(), "m_pEntity.m_nameStringTableIndex")
                            .ok()?;
                        let key = entity_name(ent, Some(&path), tables)?;
                        let cat = catalogue();
                        cat.item_by_key(key)
                            .map(Inflictor::Item)
                            .or_else(|| cat.ability_by_key(key).map(Inflictor::Ability))
                    };
                    let recent_cast = projectile_launch_hint(
                        &self.orders,
                        ents,
                        &self.slot_serial,
                        &self.slot_generation,
                    );
                    self.projectiles.on_tracking(
                        tp,
                        ents.server_tick(),
                        &unit_pos_team,
                        &|ability, source| holder_of(ents, &self.layouts, ability, source),
                        &resolve_inf,
                        &recent_cast,
                    );
                }
            }
            Message::DestroyTrackingProjectile { handle } => {
                self.projectiles.on_destroy_tracking(*handle);
            }
            Message::DodgeTrackingProjectiles {
                entindex,
                attacks_only,
            } => {
                if let Some(entity) = u32::try_from(*entindex)
                    .ok()
                    .and_then(|idx| entities.as_deref()?.get(idx))
                    .filter(|entity| entity.is_active())
                {
                    self.projectiles.on_dodge(entity.handle(), *attacks_only);
                }
            }
            Message::LinearProjectile(lp) => {
                if let Some(ents) = entities.as_deref() {
                    let unit_pos_team =
                        |handle| projectile_body_position(ents, &self.layouts, handle);
                    let recent_cast = projectile_launch_hint(
                        &self.orders,
                        ents,
                        &self.slot_serial,
                        &self.slot_generation,
                    );
                    let now_secs = crate::fields::tick_to_secs(self.effective_tick(ents));
                    self.projectiles.on_linear(
                        lp,
                        ents.server_tick(),
                        now_secs,
                        &|idx| {
                            ents.get(idx)
                                .filter(|entity| entity.is_active())
                                .map(Entity::handle)
                        },
                        &unit_pos_team,
                        &recent_cast,
                    );
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn effective_tick(&self, entities: &Entities) -> u32 {
        let server_tick = entities.server_tick();
        let Some(gr_ent) = self.gamerules.handle.and_then(|h| entities.by_handle(h)) else {
            return server_tick;
        };
        let paused = read_bool(gr_ent, self.gamerules.game_paused.as_ref()).unwrap_or(false);
        let total_paused =
            read_i32(gr_ent, self.gamerules.total_paused_ticks.as_ref()).unwrap_or(0);
        let pause_start = read_i32(gr_ent, self.gamerules.pause_start_tick.as_ref()).unwrap_or(0);
        if paused && pause_start > 0 {
            pause_start.saturating_sub(total_paused).max(0) as u32
        } else {
            (server_tick as i32).saturating_sub(total_paused).max(0) as u32
        }
    }

    fn decode_order(
        &mut self,
        ord: &dotadem::message::dota::SpectatorUnitOrders<'_>,
        entities: &Entities,
        tables: &StringTables,
    ) {
        use dotadem::kinds::unit_orders as op;
        let entity_target = matches!(
            ord.order_type,
            Some(
                op::ATTACK_TARGET
                    | op::MOVE_TO_TARGET
                    | op::CAST_TARGET
                    | op::PICKUP_RUNE
                    | op::PICKUP_ITEM
                    | op::GIVE_ITEM
                    | op::INTERACT
            )
        );
        let target = ord.target_index.filter(|_| entity_target);
        for index in ord
            .units()
            .filter_map(Result::ok)
            .chain(target)
            .filter_map(|idx| u32::try_from(idx).ok())
        {
            if let Some(entity) = entities.get(index).filter(|entity| entity.is_active())
                && self.slot_serial.get(index as usize).copied().flatten() != Some(entity.serial())
                && entities.class_of(entity).is_some_and(|class| {
                    match classify_class_name(class.name()) {
                        ClassKind::Ignore
                        | ClassKind::PlayerController
                        | ClassKind::PointVision
                        | ClassKind::TempTree => false,
                        ClassKind::Additive => {
                            self.layouts.get(&entity.class_id()).is_some_and(|layout| {
                                is_combat_additive(unit_name(
                                    entity,
                                    layout.unit_name_st_idx.as_ref(),
                                    layout.name_idx.as_ref(),
                                    tables,
                                ))
                            })
                        }
                        _ => true,
                    }
                })
            {
                self.entity_id(entity);
            }
        }
        let controller_to_pid = &self.controller_to_player_id;
        let controller_team = &self.controller_team;
        let pid_to_slot = &self.player_id_to_slot;
        let seats = &self.active_seats;
        let unit_ab_map = &self.unit_ability_entity_map;
        let unit_ab_id_map = &self.unit_ability_id_map;
        let ab_map = &self.ability_entity_map;
        let unit_it_map = &self.unit_item_entity_map;
        let it_map = &self.item_entity_map;
        let seat_couriers = &self.seat_couriers;
        let slot_serial = &self.slot_serial;
        let slot_gen = &self.slot_generation;

        let slot_of_controller = |entindex: i32| -> Option<SlotId> {
            if let Some(&pid) = controller_to_pid.get(&entindex)
                && let Some(&slot) = pid_to_slot.get(&pid)
            {
                return Some(slot);
            }
            // Fallback: check CDOTAPlayerController entity directly if missed.
            let idx = u32::try_from(entindex).ok()?;
            let ent = entities.get(idx)?;
            let path = entities.path(ent.class_id(), "m_nPlayerID").ok()?;
            let pid = read_player_id(ent, Some(&path))?;
            pid_to_slot.get(&pid).copied()
        };
        let is_non_roster_controller = |entindex: i32| -> bool {
            if seats.is_empty() {
                return true;
            }
            if let Some(&team_num) = controller_team.get(&entindex)
                && team_num != 2
                && team_num != 3
            {
                return true;
            }
            if let Some(&pid) = controller_to_pid.get(&entindex) {
                return !pid_to_slot.contains_key(&pid);
            }
            if let Ok(idx) = u32::try_from(entindex)
                && let Some(ent) = entities.get(idx)
                && let Ok(tp) = entities.path(ent.class_id(), "m_iTeamNum")
                && let Some(team_num) = read_i32(ent, Some(&tp))
            {
                return team_num != 2 && team_num != 3;
            }
            false
        };
        let hero_of_slot = |slot: SlotId| -> Option<(u32, HeroId)> {
            seats
                .iter()
                .find(|s| s.slot == slot)
                .and_then(|s| Some((entities.by_handle(s.hero_handle?)?.index(), s.hero)))
        };
        let entity_id_of_index = |ent_idx: u32| -> Option<EntityId> {
            if entities.get(ent_idx).is_some_and(|ent| {
                self.layouts
                    .get(&ent.class_id())
                    .is_some_and(|layout| layout.kind == ClassKind::TempTree)
                    || entities
                        .class_of(ent)
                        .is_some_and(|class| class.name() == "CDOTA_TempTree")
            }) {
                return None;
            }
            let idx = ent_idx as usize;
            let generation = *slot_gen.get(idx)?;
            if generation == 0 || slot_serial.get(idx).copied().flatten().is_none() {
                return None;
            }
            Some(EntityId::new(ent_idx, generation))
        };
        let ability_key_of_entity = |ent_idx: u32| -> Option<&str> {
            let ent = entities.get(ent_idx)?;
            let path = entities
                .path(ent.class_id(), "m_pEntity.m_nameStringTableIndex")
                .ok()?;
            entity_name(ent, Some(&path), tables)
        };
        let ability_slot_of_entity =
            |slot: SlotId, actor_src: Option<u32>, ent_idx: u32| -> Option<(AbilitySlot, bool)> {
                entities.get(ent_idx).filter(|entity| entity.is_active())?;
                let ab_id =
                    ability_key_of_entity(ent_idx).and_then(|key| catalogue().ability_by_key(key));
                let allow_seat_fallback =
                    actor_src.is_none() || actor_src == hero_of_slot(slot).map(|(idx, _)| idx);
                resolve_unit_ability_slot(
                    slot,
                    actor_src,
                    allow_seat_fallback,
                    ent_idx,
                    ab_id,
                    unit_ab_map,
                    unit_ab_id_map,
                    ab_map,
                )
            };
        let resolve_live_item_slot =
            |carrier_idx: u32, ent_idx: u32| -> Option<(ItemSlot, ItemId)> {
                let carrier = entities.get(carrier_idx)?;
                let item_ent = entities.get(ent_idx).filter(|entity| entity.is_active())?;
                let item_handle = item_ent.handle();
                let layout = self.layouts.get(&carrier.class_id())?;
                let max_slots = if layout.kind == ClassKind::Courier {
                    dotaoss_proto::COURIER_ITEM_SLOTS
                } else {
                    dotaoss_proto::NEUTRAL_SLOT + 1
                };
                let slot_idx = layout.items.iter().take(max_slots).position(|path_opt| {
                    path_opt
                        .as_ref()
                        .is_some_and(|p| carrier.handle_at(p) == Some(item_handle))
                })?;
                let item_id = ability_key_of_entity(ent_idx)
                    .and_then(|key| catalogue().item_by_key(key))
                    .or_else(|| {
                        entities
                            .class_of(item_ent)
                            .and_then(|class| catalogue().item_by_name(class.name()))
                    })?;
                Some((
                    u8::try_from(slot_idx).ok().and_then(ItemSlot::new)?,
                    item_id,
                ))
            };
        let owned_courier_for_slot = |slot: SlotId, ent_idx: u32| -> Option<u32> {
            if let Some(&courier_idx) = seat_couriers.get(&slot)
                && entities.get(courier_idx).is_some_and(|ent| ent.is_active())
            {
                return Some(courier_idx);
            }
            let seat = seats.iter().find(|s| s.slot == slot)?;
            let item_ent = entities.get(ent_idx).filter(|ent| ent.is_active())?;
            let owner_path = entities.path(item_ent.class_id(), "m_hOwnerEntity").ok()?;
            let carrier = entities
                .by_handle(item_ent.handle_at(&owner_path)?)
                .filter(|ent| ent.is_active())?;
            let layout = self.layouts.get(&carrier.class_id())?;
            if layout.kind != ClassKind::Courier {
                return None;
            }
            let team = read_i32(carrier, layout.team.as_ref()).and_then(team_from_dota);
            if team != Some(seat.team) {
                return None;
            }
            let pid = seat.player_id as i32;
            let owned = read_player_id(carrier, layout.player_owner.as_ref()) == Some(pid)
                || read_player_id(carrier, layout.hero_player_id.as_ref()) == Some(pid)
                || seat.hero_handle.is_some_and(|hero_h| {
                    layout
                        .owner_entity
                        .as_ref()
                        .and_then(|p| carrier.handle_at(p))
                        == Some(hero_h)
                        || layout.owner_npc.as_ref().and_then(|p| carrier.handle_at(p))
                            == Some(hero_h)
                });
            owned.then_some(carrier.index())
        };
        let is_stash_slot = |item_slot: ItemSlot| {
            dotaoss_core::storage_class(i32::from(item_slot.index()))
                == Some(dotaoss_core::StorageClass::Stash)
        };
        let is_stash_mover = |actor_src: Option<u32>| {
            actor_src.is_some_and(|idx| {
                entities.get(idx).is_some_and(|ent| {
                    self.layouts
                        .get(&ent.class_id())
                        .map(|layout| layout.kind)
                        .or_else(|| {
                            entities
                                .class_of(ent)
                                .map(|class| classify_class_name(class.name()))
                        })
                        .is_some_and(|kind| {
                            matches!(kind, ClassKind::Courier | ClassKind::SpiritBear)
                        })
                })
            })
        };
        let item_slot_of_entity =
            |slot: SlotId, actor_src: Option<u32>, ent_idx: u32| -> Option<(ItemSlot, ItemId)> {
                let hero_idx = hero_of_slot(slot).map(|hero| hero.0);
                let is_hero_actor = actor_src.is_none() || actor_src == hero_idx;
                if ord.order_type == Some(dotadem::kinds::unit_orders::SET_ITEM_COMBINE_LOCK) {
                    let carrier = entities.get(actor_src.or(hero_idx)?)?;
                    let item = entities.get(ent_idx)?.handle();
                    let layout = self.layouts.get(&carrier.class_id())?;
                    if !layout
                        .items
                        .iter()
                        .flatten()
                        .any(|path| carrier.handle_at(path) == Some(item))
                    {
                        return None;
                    }
                }
                if let Some(hit) = actor_src
                    .and_then(|u| unit_it_map.get(&(u, ent_idx)).copied())
                    .or_else(|| {
                        is_hero_actor
                            .then(|| it_map.get(&(slot, ent_idx)).copied())
                            .flatten()
                    })
                {
                    return Some(hit);
                }
                // Live same-tick fallback: an item purchased or picked up on the current tick
                // is already present in the carrier's `m_hItems` before `emit_snapshot` runs.
                if let Some(carrier_idx) = actor_src.or(hero_idx)
                    && let Some(hit) = resolve_live_item_slot(carrier_idx, ent_idx)
                {
                    return Some(hit);
                }
                // Couriers and Spirit Bears can move items directly from their owner hero's stash
                // (slots 9..=14) into their own bag; never expose hero inventory/backpack or
                // dedicated slots, and never apply this fallback to item use or cast orders.
                if ord.order_type == Some(op::MOVE_ITEM)
                    && !is_hero_actor
                    && is_stash_mover(actor_src)
                    && let Some(hit) = it_map
                        .get(&(slot, ent_idx))
                        .copied()
                        .filter(|&(item_slot, _)| is_stash_slot(item_slot))
                        .or_else(|| {
                            hero_idx
                                .and_then(|hero| resolve_live_item_slot(hero, ent_idx))
                                .filter(|&(item_slot, _)| is_stash_slot(item_slot))
                        })
                {
                    return Some(hit);
                }
                // Source 2 encodes right-click sells of courier-held items with an empty `units`
                // list (`actor_src == None`); fall back to the seat's courier when the hero does
                // not hold the item.
                if ord.order_type == Some(op::SELL_ITEM)
                    && actor_src.is_none()
                    && let Some(courier_idx) = owned_courier_for_slot(slot, ent_idx)
                {
                    return unit_it_map
                        .get(&(courier_idx, ent_idx))
                        .copied()
                        .or_else(|| resolve_live_item_slot(courier_idx, ent_idx));
                }
                None
            };
        let secret_shop_pos = |slot: SlotId, enemy: bool| -> Vec2 {
            let team = seats
                .iter()
                .find(|s| s.slot == slot)
                .map_or(Team::Radiant, |s| s.team);
            let idx = match (team, enemy) {
                (Team::Radiant, false) | (Team::Dire, true) => 0,
                _ => 1,
            };
            dotaoss_core::DOTA_SECRET_SHOPS[idx].pos
        };

        let layouts = &self.layouts;
        let entity_pos_of_index = |ent_idx: u32| -> Option<Vec2> {
            let ent = entities.get(ent_idx)?;
            if !ent.is_active() {
                return None;
            }
            // The layout of a class that never becomes a view row (the shops, the neutral stash)
            // has no position paths, yet an order may name one of them.
            layouts
                .get(&ent.class_id())
                .and_then(|layout| layout.pos.read_vec2(entities, ent))
                .or_else(|| PosPaths::resolve(entities, ent.class_id()).read_vec2(entities, ent))
        };
        let planted_tree_pos = |ent_idx: u32| -> Option<Vec2> {
            let ent = entities.get(ent_idx)?;
            if !ent.is_active() {
                return None;
            }
            if let Some(layout) = layouts.get(&ent.class_id()) {
                return (layout.kind == ClassKind::TempTree)
                    .then(|| layout.pos.read_vec2(entities, ent))
                    .flatten();
            }
            let cls = entities.classes().get(ent.class_id())?.name();
            if cls != "CDOTA_TempTree" {
                return None;
            }
            PosPaths::resolve(entities, ent.class_id()).read_vec2(entities, ent)
        };
        let sale_mark = |slot: SlotId, actor: u32, item: u32| {
            let carrier = entities.get(actor)?;
            let item = entities.get(item)?.handle();
            let state = self.bag_sale_marks.get(&(carrier.handle(), item))?;
            let layout = layouts.get(&carrier.class_id())?;
            if slot != state.owner
                || read_u32(carrier, layout.life_state.as_ref()).unwrap_or(0) != 0
            {
                return None;
            }
            let pos = entity_pos_of_index(actor)?;
            let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
            let shop = dotaoss_core::MapShop::new(map, &dotaoss_core::default_rules(map));
            (!dotaoss_core::at_any_shop(&shop, pos, state.bound)).then_some((
                item,
                state.slot,
                state.marked,
            ))
        };

        let ctx = OrderContext {
            slot_of_controller: &slot_of_controller,
            is_non_roster_controller: &is_non_roster_controller,
            is_opposing_actor: &|slot, index| {
                let Some(seat) = seats.iter().find(|seat| seat.slot == slot) else {
                    return false;
                };
                entities
                    .get(index)
                    .and_then(|ent| {
                        let layout = layouts.get(&ent.class_id());
                        let team = layout
                            .and_then(|l| read_i32(ent, l.team.as_ref()))
                            .or_else(|| {
                                let path = entities.path(ent.class_id(), "m_iTeamNum").ok()?;
                                read_i32(ent, Some(&path))
                            })
                            .and_then(team_from_dota)?;
                        if team == seat.team {
                            return Some(false);
                        }
                        if team == Team::Neutral && seat.player_id < 64 {
                            let ctrl_mask = layout
                                .and_then(|l| l.controllable_by_player64.as_ref())
                                .and_then(|p| ent.u64(p))
                                .or_else(|| {
                                    let path = entities
                                        .path(ent.class_id(), "m_iIsControllableByPlayer64")
                                        .ok()?;
                                    ent.u64(&path)
                                })
                                .unwrap_or(0);
                            if ctrl_mask & (1u64 << seat.player_id) != 0 {
                                return Some(false);
                            }
                        }
                        Some(true)
                    })
                    .unwrap_or(false)
            },
            is_dead_non_primary_actor: &|slot, actor_idx| {
                if hero_of_slot(slot).is_some_and(|(h_idx, _)| h_idx == actor_idx) {
                    return false;
                }
                let Some(ent) = entities.get(actor_idx).filter(|entity| entity.is_active()) else {
                    return true;
                };
                let life_state = layouts
                    .get(&ent.class_id())
                    .and_then(|layout| read_u32(ent, layout.life_state.as_ref()))
                    .or_else(|| {
                        let path = entities.path(ent.class_id(), "m_lifeState").ok()?;
                        read_u32(ent, Some(&path))
                    })
                    .unwrap_or(0);
                life_state != 0
            },
            is_non_networked_cosmetic_ability: &|slot, ab_idx| {
                if entities
                    .get(ab_idx)
                    .is_some_and(|entity| entity.is_active())
                {
                    return false;
                }
                let Some((hero_idx, _)) = hero_of_slot(slot) else {
                    return false;
                };
                let Some(hero_ent) = entities.get(hero_idx) else {
                    return false;
                };
                let Some(layout) = layouts.get(&hero_ent.class_id()) else {
                    return false;
                };
                is_post_talent_non_networked_ability_slot(
                    ab_idx,
                    layout
                        .abilities
                        .iter()
                        .enumerate()
                        .filter_map(|(i, path_opt)| {
                            let path = path_opt.as_ref()?;
                            let handle = hero_ent.handle_at(path).filter(|h| h.is_valid())?;
                            let key = entities
                                .by_handle(handle)
                                .and_then(|ab| ability_key_of_entity(ab.index()));
                            Some((i, handle.index(), key))
                        }),
                )
            },
            hero_of_slot: &hero_of_slot,
            entity_id_of_index: &entity_id_of_index,
            entity_pos_of_index: &entity_pos_of_index,
            ability_slot_of_entity: &ability_slot_of_entity,
            ability_key_of_entity: &ability_key_of_entity,
            item_slot_of_entity: &item_slot_of_entity,
            sale_mark: &sale_mark,
            secret_shop_pos: &secret_shop_pos,
            planted_tree_pos: &planted_tree_pos,
            actor_facts: OrderActorFacts {
                is_own_actor: &|slot, actor_idx| {
                    let Some(seat) = seats.iter().find(|seat| seat.slot == slot) else {
                        return false;
                    };
                    let Some(ent) = entities.get(actor_idx).filter(|e| e.is_active()) else {
                        return false;
                    };
                    let Some(layout) = layouts.get(&ent.class_id()) else {
                        return false;
                    };
                    let team = read_i32(ent, layout.team.as_ref()).and_then(team_from_dota);
                    if team != Some(seat.team) {
                        return false;
                    }
                    let pid = seat.player_id as i32;
                    read_player_id(ent, layout.player_owner.as_ref()) == Some(pid)
                        || read_player_id(ent, layout.hero_player_id.as_ref()) == Some(pid)
                        || seat.hero_handle.is_some_and(|hero_h| {
                            layout.owner_entity.as_ref().and_then(|p| ent.handle_at(p))
                                == Some(hero_h)
                                || layout.owner_npc.as_ref().and_then(|p| ent.handle_at(p))
                                    == Some(hero_h)
                        })
                },
                is_shop_entity: &|ent_idx| {
                    entities
                        .get(ent_idx)
                        .filter(|e| e.is_active())
                        .and_then(|ent| entities.class_of(ent))
                        .is_some_and(|class| class.name() == "CDOTA_BaseNPC_Shop")
                },
                ability_slot_of_id: &|actor, id| {
                    unit_ab_id_map
                        .get(&(actor, id))
                        .map(|&(ab_slot, _)| ab_slot)
                },
                ability_level_of_entity: &|ent_idx| {
                    let ent = entities.get(ent_idx)?;
                    let path = entities.path(ent.class_id(), "m_iLevel").ok()?;
                    read_i32(ent, Some(&path)).and_then(|v| u8::try_from(v).ok())
                },
                ability_alt_cast_on: &|ent_idx| {
                    let Some(ent) = entities.get(ent_idx) else {
                        return false;
                    };
                    ["m_bAltCastState", "m_bAutoCastState", "m_bToggleState"]
                        .into_iter()
                        .any(|field| {
                            entities
                                .path(ent.class_id(), field)
                                .ok()
                                .and_then(|p| read_bool(ent, Some(&p)))
                                .unwrap_or(false)
                        })
                },
                hero_upgrades_of_actor: &|slot, actor_src| {
                    let Some(actor_idx) = actor_src.or_else(|| hero_of_slot(slot).map(|(h, _)| h))
                    else {
                        return (dotaoss_proto::HeroUpgrades::default(), Talents::default());
                    };
                    let Some(ent) = entities.get(actor_idx).filter(|e| e.is_active()) else {
                        return (dotaoss_proto::HeroUpgrades::default(), Talents::default());
                    };
                    let now_secs = self
                        .last_now_secs
                        .unwrap_or_else(|| crate::fields::tick_to_secs(entities.server_tick()));
                    let flags = self.modifiers.unit_flags(
                        ent.index(),
                        ent.handle().raw(),
                        now_secs,
                        tables,
                    );
                    let carried_scepter = layouts.get(&ent.class_id()).is_some_and(|layout| {
                        layout.items.iter().take(6).any(|path_opt| {
                            let Some(item_h) = path_opt
                                .as_ref()
                                .and_then(|p| ent.handle_at(p))
                                .filter(|h| h.is_valid())
                            else {
                                return false;
                            };
                            let Some(item_ent) =
                                entities.by_handle(item_h).filter(|e| e.is_active())
                            else {
                                return false;
                            };
                            let id = ability_key_of_entity(item_ent.index())
                                .and_then(|k| catalogue().item_by_key(k))
                                .or_else(|| {
                                    entities
                                        .class_of(item_ent)
                                        .and_then(|c| catalogue().item_by_name(c.name()))
                                });
                            id == Some(dotaoss_core::SCEPTER_ITEM)
                        })
                    });
                    let scepter_option = self
                        .scepter_choices
                        .get(&slot)
                        .map_or(0, crate::upgrade_choice::ScepterChoiceWatch::option);
                    let upgrades = dotaoss_proto::HeroUpgrades {
                        scepter_blessing: flags.scepter_active || carried_scepter,
                        scepter_option,
                        ..flags.upgrades
                    };
                    let talents = self
                        .prev_talents
                        .get(&slot)
                        .map(|&(t, _, _)| t)
                        .unwrap_or_default();
                    (upgrades, talents)
                },
                item_in_snapshot: &|slot, actor_src, ent_idx| {
                    let is_hero_actor =
                        actor_src.is_none() || actor_src == hero_of_slot(slot).map(|(idx, _)| idx);
                    let from_hero_stash = ord.order_type == Some(op::MOVE_ITEM)
                        && !is_hero_actor
                        && is_stash_mover(actor_src)
                        && it_map
                            .get(&(slot, ent_idx))
                            .is_some_and(|&(item_slot, _)| is_stash_slot(item_slot));
                    actor_src.is_some_and(|u| unit_it_map.contains_key(&(u, ent_idx)))
                        || (is_hero_actor && it_map.contains_key(&(slot, ent_idx)))
                        || from_hero_stash
                        || (ord.order_type == Some(op::SELL_ITEM)
                            && actor_src.is_none()
                            && seat_couriers
                                .get(&slot)
                                .is_some_and(|&c| unit_it_map.contains_key(&(c, ent_idx))))
                },
            },
            map: self.map_data,
        };
        self.orders.on_message(ord, &ctx, &mut self.stats.orders);
    }

    fn on_tick_end(
        &mut self,
        demo_tick: u32,
        server_tick: u32,
        entities: &Entities,
        tables: &StringTables,
        combat_log_buf: &mut CombatLogBuffer,
        writer: &mut ReplayWriter,
    ) -> Result<(), ConvertError> {
        // A spent budget ends the output: even a pause record would be emitted past the cap.
        if self.tick_budget_spent() {
            return Ok(());
        }
        let Some(gr_handle) = self.gamerules.handle else {
            self.clear_discarded_tick_buffers(combat_log_buf, true);
            return Ok(());
        };
        let Some(gr_ent) = entities.by_handle(gr_handle) else {
            self.clear_discarded_tick_buffers(combat_log_buf, true);
            return Ok(());
        };

        self.check_forest(entities)?;
        let game_state = read_i32(gr_ent, self.gamerules.game_state.as_ref()).unwrap_or(0);
        self.current_game_state = game_state;
        #[cfg(feature = "viewer")]
        self.observe_showcase(demo_tick, game_state, entities, gr_ent, tables);
        let paused = read_bool(gr_ent, self.gamerules.game_paused.as_ref()).unwrap_or(false);
        let total_paused =
            read_i32(gr_ent, self.gamerules.total_paused_ticks.as_ref()).unwrap_or(0);
        let pause_start = read_i32(gr_ent, self.gamerules.pause_start_tick.as_ref()).unwrap_or(0);
        let game_start_time =
            read_f32(gr_ent, self.gamerules.game_start_time.as_ref()).unwrap_or(0.0);
        let state_transition_time =
            read_f32(gr_ent, self.gamerules.state_transition_time.as_ref()).unwrap_or(0.0);
        let pregame_start_time =
            read_f32(gr_ent, self.gamerules.pregame_start_time.as_ref()).unwrap_or(0.0);
        if let Some(w) =
            read_i32(gr_ent, self.gamerules.game_winner.as_ref()).and_then(team_from_dota)
        {
            self.observed_winner = Some(w);
        }
        if let Some(mid) = self
            .gamerules
            .match_id64
            .as_ref()
            .and_then(|p| gr_ent.u64(p))
            && mid != 0
        {
            self.stats.match_id = mid;
        }

        let effective_tick = if paused && pause_start > 0 {
            pause_start.saturating_sub(total_paused).max(0) as u32
        } else {
            (server_tick as i32).saturating_sub(total_paused).max(0) as u32
        };
        let now_secs = crate::fields::tick_to_secs(effective_tick);

        // Emit playable ticks only in PRE_GAME (4) and GAME_IN_PROGRESS (5).
        // Skip pre-match states including HERO_SELECTION (2), STRATEGY_TIME (3),
        // TEAM_SHOWCASE (8), PLAYER_DRAFT (9), and WAIT_FOR_MAP_TO_LOAD (10) where map
        // entities are not yet loaded.
        // The first POST_GAME packet can still carry gameplay, final entity changes or a pause transition.
        let is_post_game_flush =
            game_state == DOTA_STATE_POST_GAME && self.match_started && !self.post_game_emitted;
        if is_post_game_flush {
            self.post_game_emitted = true;
        } else if game_state == DOTA_STATE_POST_GAME && self.match_started {
            self.post_game_emitted = true;
            self.refresh_roster_and_stats(entities);
            self.clear_discarded_tick_buffers(combat_log_buf, false);
            return Ok(());
        } else if !matches!(
            game_state,
            DOTA_STATE_PRE_GAME | DOTA_STATE_GAME_IN_PROGRESS
        ) {
            self.last_now_secs = Some(now_secs);
            self.last_server_tick = Some(server_tick);
            self.clear_discarded_tick_buffers(combat_log_buf, game_state != DOTA_STATE_POST_GAME);
            return Ok(());
        }

        // Refresh player roster from CDOTA_PlayerResource.
        let Some(seats) = self.read_roster(entities) else {
            self.clear_discarded_tick_buffers(combat_log_buf, true);
            return Ok(());
        };
        let picks: Vec<Pick> = seats
            .iter()
            .map(|s| Pick {
                slot: s.slot,
                team: s.team,
                hero: s.hero,
            })
            .collect();

        // Check for pregame hero swap before MatchStart is flushed!
        if !self.match_started {
            if !self.active_picks.is_empty() && self.active_picks != picks {
                self.reset_pregame_state();
                self.stats.pregame_swaps_discarded += 1;
            }
            self.active_picks = picks;
            self.active_seats = seats;
            self.rebuild_player_slot_map();
        } else {
            // Update hero entity indices while pinning `hero` to `MatchInfo::picks` for protocol
            // consistency.
            for seat in &mut self.active_seats {
                if let Some(latest) = seats.iter().find(|s| s.slot == seat.slot) {
                    seat.hero_handle = latest.hero_handle;
                }
            }
        }

        let pregame_ticks =
            dotaoss_core::default_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID))
                .pregame_ticks
                .count();
        let horn_time = resolve_horn_time(
            game_start_time,
            state_transition_time,
            pregame_start_time,
            game_state,
            pregame_ticks,
        );
        let raw_dotaoss_tick = game_time_to_tick(now_secs, horn_time, pregame_ticks);
        self.kit_history.drafted = self.draft.is_of_abilities();
        self.kit_history.pregame_since = pregame_opening(horn_time, pregame_ticks);
        if self.draft.is_of_abilities() {
            self.capture_drafted_abilities(entities, tables);
        }

        // Ensure strictly increasing tick; emit pause views on both pause entry and unpause
        // exit (matching `dotaoss_server`'s pause protocol) while preserving pause-legal orders and
        // combat-log purchases across paused ticks.
        if paused {
            if self.paused_at_tick.is_none() {
                if game_state == DOTA_STATE_GAME_IN_PROGRESS && pause_start > 0 {
                    #[cfg(feature = "viewer")]
                    self.observe_freeze_recaps(
                        raw_dotaoss_tick,
                        pause_start as u32,
                        tables,
                        combat_log_buf,
                    );
                    self.pause_boundary_events = self.events_lost_at_freeze(
                        pause_start as u32,
                        entities,
                        tables,
                        combat_log_buf,
                    );
                }
                let tick = self.last_emitted_tick.unwrap_or(raw_dotaoss_tick);
                let pauser = self.pending_pause_by.take();
                self.active_pause_by = pauser;
                self.emit_pause_changed(
                    tick,
                    PauseView {
                        paused_by: pauser,
                        resume_countdown: Ticks::ZERO,
                        unpause_lock: Ticks::ZERO,
                    },
                    writer,
                );
                self.paused_at_tick = Some(tick);
            }
            self.retain_pause_legal(combat_log_buf);
            self.last_now_secs = Some(now_secs);
            self.last_server_tick = Some(server_tick);
            return Ok(());
        }
        let resumed_from_pause = self.paused_at_tick.take();
        if let Some(pause_tick) = resumed_from_pause {
            let pauser = self
                .active_pause_by
                .take()
                .or_else(|| self.pending_pause_by.take());
            self.emit_pause_changed(
                pause_tick,
                PauseView {
                    paused_by: pauser,
                    resume_countdown: Ticks::new(u32::from(dotaoss_proto::PAUSE_RESUME_TICKS)),
                    unpause_lock: Ticks::ZERO,
                },
                writer,
            );
            if self.tick_budget_spent() {
                return Ok(());
            }
        } else {
            self.pending_pause_by = None;
        }
        let Some(dotaoss_tick) = advancing_record_tick(
            raw_dotaoss_tick,
            self.last_emitted_tick.or(resumed_from_pause),
            resumed_from_pause.is_some() || is_post_game_flush,
        ) else {
            return Ok(());
        };
        let dt_secs = crate::fields::delta_secs(now_secs, self.last_now_secs);
        self.last_now_secs = Some(now_secs);
        self.last_server_tick = Some(server_tick);

        // Ensure `MatchStart` has been flushed once `GAME_IN_PROGRESS` begins (or buffer full).
        if !self.match_started
            && (game_state >= DOTA_STATE_GAME_IN_PROGRESS
                || self.pregame_buffer.len() >= MAX_PREGAME_BUFFER_TICKS)
        {
            self.flush_match_start(writer);
        }

        // Build full `WorldView`, `events`, and `leaves` for `dotaoss_tick` BEFORE draining orders
        // so synthesized talent / attribute-bonus learn orders land in `Orders { tick: dotaoss_tick }`
        // immediately before `Snapshot { view }` (matching `dotaoss_server` pre-action causality).
        let mut bottled_before =
            (!self.rune_pickups.is_empty()).then(|| self.prev_bottled_rune.clone());
        let dt_ticks = self
            .last_emitted_tick
            .map_or(1, |prev| dotaoss_tick.saturating_sub(prev).max(1));
        let TickBuildOutput {
            mut view,
            mut events,
            leaves: new_leaves,
            side_facts,
            tower_targets,
            last_attack_times,
            meat_hook_caught,
            team_vision_sources,
            mana_context,
        } = self.build_tick_state(
            SnapshotClock {
                dotaoss_tick,
                now_secs,
                dt_secs,
                horn_time,
            },
            dt_ticks,
            entities,
            tables,
            gr_ent,
        );
        view.scans = self.step_scans(effective_tick, gr_ent, entities, &view);
        self.mana_costs.settle_in_tick(&mut view, &mana_context);
        let mut tick_orders = self.orders.drain_tick();
        let buffered = self
            .pregame_buffer
            .iter()
            .rev()
            .find_map(|item| match item {
                PregameItem::Tick(tick) => Some(&tick.view),
                PregameItem::Pause { .. } => None,
            });
        let before = buffered.or(self.last_written_view.as_ref());
        self.recent_aims
            .observe_orders(dotaoss_tick, (before, &view), &tick_orders.told);
        self.aggro
            .observe_orders(dotaoss_tick, &view, &tick_orders.told);

        // Drain combat log entries for this tick.
        #[cfg(feature = "viewer")]
        let mut attack_events = Vec::new();
        if !combat_log_buf.is_empty() || !self.pause_economy.is_empty() {
            let names = CombatLogNames::new(tables);
            let mut decoded_entries: Vec<CombatLogEntry<'_>> =
                std::mem::take(&mut self.pause_economy);
            for entry in combat_log_buf.entries().flatten() {
                decoded_entries.push(entry);
            }
            #[cfg(feature = "viewer")]
            {
                let hero_by_key: FxHashMap<String, (SlotId, HeroId)> = self
                    .active_seats
                    .iter()
                    .filter_map(|seat| {
                        let key = dotaoss_core::hero_def(seat.hero)?.key;
                        Some((key.to_owned(), (seat.slot, seat.hero)))
                    })
                    .collect();
                let hero_levels: FxHashMap<SlotId, u8> =
                    view.players.iter().map(|p| (p.slot, p.level)).collect();
                self.recaps.observe_combat_entries(
                    dotaoss_tick,
                    &decoded_entries,
                    &names,
                    &hero_by_key,
                    &hero_levels,
                );
            }
            let events_before_combat_log = events.len();
            let raw_attack_events = self.project_combat_entries(
                &decoded_entries,
                &names,
                &self.died_structures_this_tick,
                &mut events,
            );
            dedup_combat_log_teleports(&mut events, events_before_combat_log);
            #[cfg(feature = "viewer")]
            {
                attack_events = raw_attack_events;
            }
            #[cfg(not(feature = "viewer"))]
            let _ = raw_attack_events;
            let hero_entity_slot: FxHashMap<EntityId, (SlotId, Team)> = self
                .active_seats
                .iter()
                .filter_map(|seat| {
                    let &eid = self.hero_entity_id.get(&seat.slot)?;
                    Some((eid, (seat.slot, seat.team)))
                })
                .collect();
            bodies::name_who_cast(&view, &mut events);
            enrich_ability_cast_events(&view, &self.recent_aims, &hero_entity_slot, &mut events);
            name_who_felled(&mut events);
            combat_log_buf.clear();
            self.infer_purchase_orders(&events, &mut tick_orders);
        }
        #[cfg(feature = "viewer")]
        {
            let serials = &self.slot_serial;
            let generations = &self.slot_generation;
            self.source_events.item_procs.project_criticals(
                &view,
                |handle| replay_entity_id(handle, serials, generations),
                &attack_events,
                &mut events,
            );
        }
        // Only now: `attack_events` tells its blows by their places among the events.
        events.retain(|event| !self.recent_aims.only_switched_wards(event));
        let hook_map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let hook_map_data = self.map_data;
        let mut tethers = std::mem::take(&mut view.tethers);
        let hook_sight_block = self
            .sight_cache
            .block()
            .unwrap_or_else(|| hook_map_data.sight_map.terrain_block());
        self.hook_tethers.step(
            dotaoss_tick,
            dt_ticks,
            &view,
            &events,
            &meat_hook_caught,
            &|pos| {
                point_seen_by_geom(
                    pos,
                    hook_map_data.ground_tier(pos),
                    hook_map.boss_zones,
                    &team_vision_sources,
                    hook_sight_block,
                )
            },
            &mut tethers,
        );
        view.tethers = tethers;
        self.project_source_events(
            server_tick,
            now_secs,
            entities,
            tables,
            &mut view,
            &mut events,
        );
        let last_view_tick = self.last_emitted_tick;
        let skipped_tick = |secs| {
            dotaoss_tick
                .checked_sub(ticks_since(secs, now_secs))
                .filter(|&tick| tick < dotaoss_tick)
                .filter(|&tick| last_view_tick.is_some_and(|last| tick > last))
        };
        self.melee_attacks.detect(
            &mut view,
            &last_attack_times,
            skipped_tick,
            &self.aggro,
            &mut events,
        );
        self.projectiles.land_attacks(&mut view, &mut events);
        self.aggro.observe_strikes(dotaoss_tick, &view, &events);
        view.aggro = self.aggro.project(dotaoss_tick, &view, &tower_targets);
        #[cfg(feature = "viewer")]
        self.collect_viewer_state(dt_secs, dt_ticks, entities, tables, &mut view, &mut events);
        for ev in &events {
            if let EventKind::ShrineActivated { unit, .. } = *ev {
                self.shrine_readiness.mark_consumed(unit);
                self.gathering.reset(unit);
                if let Some(u) = view.units.iter_mut().find(|u| u.id == unit) {
                    u.objective_ready = Some(dotaoss_proto::ObjectiveReadiness {
                        radiant: false,
                        dire: false,
                    });
                    u.gathering = None;
                    u.effects.retain(|e| e.id != EffectId::XP_FOUNTAIN_AURA);
                }
            }
        }
        let pickups = self.rune_pickups.drain(..).filter_map(|pickup| {
            let slot = self.player_id_to_slot.get(&pickup.player_id)?;
            let unit = view.player(*slot)?.unit?;
            if pickup.fills_bottle {
                return Some(RuneReport::Bottled {
                    unit,
                    kind: pickup.kind,
                    source_time: pickup.source_time,
                });
            }
            let still_stored = self.prev_bottled_rune.get(slot) == Some(&Some(pickup.kind));
            let bottled = !still_stored
                && bottled_before
                    .as_mut()
                    .and_then(|before| before.get_mut(slot))
                    .is_some_and(|prior| {
                        if *prior == Some(pickup.kind) {
                            *prior = None;
                            true
                        } else {
                            false
                        }
                    });
            Some(RuneReport::Activated(RuneActivation {
                unit,
                kind: pickup.kind,
                bottled,
                gold: pickup.gold,
                source_time: pickup.source_time,
                still_stored,
            }))
        });
        self.rune_reports
            .merge(effective_tick, pickups, &mut events);
        let mut staged = std::mem::take(&mut self.pause_boundary_events);
        if !staged.is_empty() {
            events.retain(|event| {
                let unit = deceased_unit(event);
                unit.is_none() || staged.iter().all(|death| deceased_unit(death) != unit)
            });
            staged.append(&mut events);
            events = staged;
        }
        events.retain(|event| {
            let EventKind::LevelUp { unit, level } = *event else {
                return true;
            };
            let emitted = self.emitted_hero_levels.entry(unit).or_default();
            if level <= *emitted {
                return false;
            }
            *emitted = level;
            true
        });
        clamp_event_batch(&mut events);

        // Update high-level event stats & Roshan lair death/roar tracking.
        let mut roshan_lair_updated = false;
        for ev in &events {
            match ev {
                EventKind::StructureDestroyed { .. } => self.stats.structures_destroyed += 1,
                EventKind::Died { unit, .. }
                    if self.hero_entity_id.values().any(|id| id == unit) =>
                {
                    self.stats.hero_deaths += 1;
                }
                EventKind::BossFell { objective, .. } => {
                    self.stats.boss_falls += 1;
                    if *objective == ObjectiveKind::Roshan {
                        self.roshan_falls = self.roshan_falls.saturating_add(1);
                        self.roshan_fell_at = Some(dotaoss_tick);
                        self.roshan_alive_seen = SeenBy::default();
                        roshan_lair_updated = true;
                    }
                }
                EventKind::BossRoared {
                    objective: ObjectiveKind::Roshan,
                    ..
                } => {
                    self.roshan_alive_seen = SeenBy {
                        radiant: true,
                        dire: true,
                    };
                    roshan_lair_updated = true;
                }
                _ => {}
            }
        }
        if roshan_lair_updated
            && let Some(lair) = view
                .lairs
                .iter_mut()
                .find(|l| l.objective == ObjectiveKind::Roshan)
        {
            lair.falls = self.roshan_falls;
            lair.fell_at = self.roshan_fell_at.map(Tick::new);
            lair.alive_known_by = self.roshan_alive_seen;
        }

        self.last_emitted_tick = Some(dotaoss_tick);
        self.stats.last_tick = dotaoss_tick;

        let tick = BufferedTick {
            tick: dotaoss_tick,
            #[cfg(feature = "viewer")]
            demo_tick,
            #[cfg(feature = "viewer")]
            cameras: crate::camera::samples(
                entities,
                &self.controller_to_player_id,
                &self.player_id_to_slot,
            ),
            orders: tick_orders,
            quickbuys: self.changed_quickbuys(entities),
            side_facts,
            heard: self.project_heard(entities, &view),
            view,
            events,
            leaves: new_leaves,
        };
        #[cfg(not(feature = "viewer"))]
        let _ = demo_tick;
        self.admit_tick(tick, writer);
        Ok(())
    }

    #[cfg(feature = "viewer")]
    fn collect_viewer_state(
        &mut self,
        dt_secs: f64,
        dt_ticks: u32,
        entities: &Entities,
        tables: &StringTables,
        view: &mut WorldView,
        events: &mut Vec<EventKind>,
    ) {
        self.recaps.attach_to_players(view);
        let entity_fate = |id: EntityId| {
            let index = id.index() as usize;
            let Some(entity) = entities.get(id.index()) else {
                return combat_state::EntityFate::Deleted;
            };
            if self.slot_serial.get(index).copied().flatten() != Some(entity.serial())
                || self.slot_generation.get(index).copied() != Some(id.generation())
            {
                return combat_state::EntityFate::Deleted;
            }
            let alive = self.layouts.get(&entity.class_id()).is_some_and(|layout| {
                read_u32(entity, layout.life_state.as_ref()).unwrap_or_default() == 0
                    && read_i32(entity, layout.hp.as_ref()).is_none_or(|hp| hp > 0)
            });
            if alive {
                combat_state::EntityFate::Alive
            } else {
                combat_state::EntityFate::Dead
            }
        };
        self.lifecycle_jumps
            .step(view, dt_secs, entity_fate, events);
        let serials = &self.slot_serial;
        let generations = &self.slot_generation;
        let kits = &mut self.kit_cache;
        self.source_events.item_procs.project(
            view,
            dt_ticks,
            |handle| replay_entity_id(handle, serials, generations),
            |handle| {
                let item = entities.by_handle(handle)?;
                let paths = kits.item_paths(entities, item.class_id());
                resolve_item_id(item, paths, entities, tables)
            },
            events,
        );
    }

    fn clear_discarded_tick_buffers(
        &mut self,
        combat_log_buf: &mut CombatLogBuffer,
        keep_prematch_chat: bool,
    ) {
        self.source_events.clear_pending();
        self.rune_pickups.clear();
        self.pings.clear();
        if keep_prematch_chat && !self.match_started {
            self.stash_prematch_said();
        } else {
            self.said.clear();
        }
        combat_log_buf.clear();
        let _ = self.orders.drain_tick();
        let _ = self.orders.drain_scans();
    }

    fn stash_prematch_said(&mut self) {
        for said in self.said.drain(..) {
            if matches!(said.says, Says::Line(_)) && self.prematch_said.len() < MAX_EVENTS_PER_BATCH
            {
                self.prematch_said.push(said);
            }
        }
    }

    fn tick_budget_spent(&self) -> bool {
        self.admitted_ticks >= self.max_ticks
    }

    /// The only path of a tick to the output: buffered before `MatchStart`, written after it.
    fn admit_tick(&mut self, tick: BufferedTick, writer: &mut ReplayWriter) {
        assert!(
            !self.tick_budget_spent(),
            "tick {} admitted past the {} tick budget",
            tick.tick,
            self.max_ticks
        );
        self.admitted_ticks += 1;
        if self.match_started {
            self.write_tick(tick, writer);
        } else {
            self.pregame_buffer.push(PregameItem::Tick(Box::new(tick)));
        }
    }

    fn hear(&mut self, said: Option<SaidLine>) {
        if self.said.len() < MAX_EVENTS_PER_BATCH {
            self.said.extend(said);
        }
    }

    fn project_heard(&mut self, entities: &Entities, view: &WorldView) -> Vec<Heard> {
        self.remember_sightings(view);
        let mut heard = self.project_pings(entities, view);
        heard.extend(self.project_said(view));
        heard
    }

    fn remember_sightings(&mut self, view: &WorldView) {
        for unit in &view.units {
            if let Some(hero) = unit.hero
                && !unit.is_illusion
                && matches!(unit.team, Team::Radiant | Team::Dire)
                && unit.seen_by.is_some_and(|seen| seen.by(unit.team.enemy()))
            {
                self.last_seen.insert((unit.team.enemy(), hero), unit.pos);
            }
        }
    }

    fn project_said(&mut self, view: &WorldView) -> Vec<Heard> {
        std::mem::take(&mut self.said)
            .into_iter()
            .filter_map(|said| {
                let &slot = self.player_id_to_slot.get(&said.player_id)?;
                let line = match said.says {
                    Says::Line(line) => line,
                    Says::Missing { hero, returned } => {
                        let speaker_team = view.player(slot)?.team;
                        if !matches!(speaker_team, Team::Radiant | Team::Dire) {
                            return None;
                        }
                        Line {
                            to: Audience::Team,
                            body: Body::Call(TeamCall::Missing {
                                lane: nearest_lane(
                                    dotaoss_core::map_of(dotaoss_core::DOTA_ID),
                                    *self.last_seen.get(&(speaker_team, hero))?,
                                ),
                                hero: Some(hero),
                                returned,
                            }),
                        }
                    }
                };
                Some(Heard {
                    tick: Some(view.tick),
                    from: Speaker::Seat(slot),
                    line,
                })
            })
            .collect()
    }

    fn project_pings(&mut self, entities: &Entities, view: &WorldView) -> Vec<Heard> {
        let layouts = &self.layouts;
        let lookup = |handle: Handle| -> Option<PingedEntity> {
            let entity = entities.by_handle(handle)?;
            let layout = layouts.get(&entity.class_id());
            let kind = layout.map(|layout| layout.kind).or_else(|| {
                entities
                    .class_of(entity)
                    .map(|class| classify_class_name(class.name()))
            });
            Some(PingedEntity {
                index: entity.index(),
                kind,
                team: layout
                    .and_then(|layout| read_i32(entity, layout.team.as_ref()))
                    .and_then(team_from_dota),
            })
        };
        let pings = std::mem::take(&mut self.pings);
        self.project_pings_with_lookup(pings, view, lookup)
    }

    fn project_pings_with_lookup(
        &self,
        pings: Vec<PendingPing>,
        view: &WorldView,
        lookup: impl Fn(Handle) -> Option<PingedEntity>,
    ) -> Vec<Heard> {
        pings
            .into_iter()
            .filter_map(|ping| {
                let &slot = self.player_id_to_slot.get(&ping.player_id)?;
                let team = view.player(slot)?.team;
                let at = if let Some(handle) = ping.target {
                    let target = lookup(handle)?;
                    if let Some(id) = self.peek_entity_id(target.index)
                        && let Some(unit) = view.unit(id)
                    {
                        if unit.team != team && !unit.seen_by.is_some_and(|seen| seen.by(team)) {
                            return None;
                        }
                        PingAt::Unit(id)
                    } else if target.team == Some(team)
                        || matches!(
                            target.kind,
                            Some(
                                ClassKind::Ignore
                                    | ClassKind::Rune
                                    | ClassKind::GroundItem
                                    | ClassKind::TempTree
                                    | ClassKind::Additive
                            )
                        )
                    {
                        // Something with no body in the view, or a dead hero of one's own side.
                        PingAt::Spot(ping.spot?)
                    } else {
                        return None;
                    }
                } else {
                    PingAt::Spot(ping.spot?)
                };
                let body = Ping {
                    kind: ping.kind,
                    at,
                };
                if dotaoss_core::ping_fault(body) {
                    return None;
                }
                Some(Heard {
                    tick: Some(view.tick),
                    from: Speaker::Seat(slot),
                    line: Line {
                        to: Audience::Team,
                        body: Body::Ping(body),
                    },
                })
            })
            .collect()
    }

    fn project_combat_entries(
        &self,
        entries: &[CombatLogEntry<'_>],
        names: &CombatLogNames<'_>,
        died_structures: &BTreeSet<EntityId>,
        events: &mut Vec<EventKind>,
    ) -> Vec<usize> {
        let hero_key_map = &self.hero_key_map;
        let summon_owner_map = &self.summon_owner_map;
        let structure_index = &self.structure_index;
        let pid_to_slot = &self.player_id_to_slot;
        let hero_slot_by_key = |key: &str| hero_key_map.get(key).copied();
        let summon_owner_by_name = |name: &str, team: Team| {
            let bucket = &summon_owner_map[team_bucket(team)];
            bucket.get(name).copied().or_else(|| {
                // Also match stripped numeric suffix variants (e.g. `npc_dota_lone_druid_bear1`).
                let trimmed = name.trim_end_matches(|c: char| c.is_ascii_digit());
                if trimmed != name {
                    bucket
                        .iter()
                        .find(|(k, _)| k.starts_with(trimmed))
                        .map(|(_, &v)| v)
                } else {
                    None
                }
            })
        };
        let structure_by_name_team = |name: &str, team: Team| {
            let bucket = &structure_index[team_bucket(team)];
            bucket
                .get(name)
                .and_then(|entries| select_structure_entry(entries, died_structures))
                .or_else(|| {
                    // Fallback classify by combat log name prefix.
                    let kind = structure_kind_from_name(name)?;
                    let matching: Vec<(EntityId, UnitKind, Vec2)> = bucket
                        .values()
                        .flat_map(|list| list.iter().copied())
                        .filter(|&(_, k, _)| k == kind)
                        .collect();
                    select_structure_entry(&matching, died_structures)
                })
        };
        let slot_from_player_id = |pid: i32| pid_to_slot.get(&pid).copied();
        let vanished_runes: Vec<(RuneKind, Vec2)> = self
            .last_written_view
            .as_ref()
            .into_iter()
            .flat_map(|prev| prev.runes.iter())
            .filter(|r| !self.prev_rune_ids.contains(&r.id))
            .map(|r| (r.kind, r.pos))
            .collect();
        let kill_credits: Vec<(SlotId, EntityId)> = self
            .source_events
            .hero_kills()
            .filter_map(|(victim, credited)| {
                let credited = self.hero_entity_id.get(&slot_from_player_id(credited)?)?;
                Some((slot_from_player_id(victim)?, *credited))
            })
            .collect();
        let ctx = EventContext {
            hero_slot_by_key: &hero_slot_by_key,
            summon_owner_by_name: &summon_owner_by_name,
            structure_by_name_team: &structure_by_name_team,
            roshan_entity: self.roshan_entity,
            tormentor_entity: self.tormentor_entity,
            vanished_runes: &vanished_runes,
            slot_from_player_id: &slot_from_player_id,
            kill_credits: &kill_credits,
            units: &self.combat_units,
        };
        project_combat_log_batch(entries, names, &ctx, events)
    }

    #[cfg(feature = "viewer")]
    fn observe_freeze_recaps(
        &mut self,
        dotaoss_tick: u32,
        freeze_tick: u32,
        tables: &StringTables,
        batch: &CombatLogBuffer,
    ) {
        let Some(previous) = self.last_server_tick else {
            return;
        };
        let frozen_entries: Vec<CombatLogEntry<'_>> = batch
            .entries()
            .flatten()
            .filter(|entry| {
                entry
                    .timestamp_raw
                    .map(secs_to_ticks)
                    .is_some_and(|time| frozen_between(time, previous, freeze_tick))
            })
            .collect();
        if frozen_entries.is_empty() {
            return;
        }
        let names = CombatLogNames::new(tables);
        let hero_by_key: FxHashMap<String, (SlotId, HeroId)> = self
            .active_seats
            .iter()
            .filter_map(|seat| {
                let key = dotaoss_core::hero_def(seat.hero)?.key;
                Some((key.to_owned(), (seat.slot, seat.hero)))
            })
            .collect();
        let hero_levels: FxHashMap<SlotId, u8> = self
            .last_written_view
            .as_ref()
            .map(|view| view.players.iter().map(|p| (p.slot, p.level)).collect())
            .unwrap_or_else(|| self.prev_hero_level.clone());
        self.recaps.observe_combat_entries(
            dotaoss_tick,
            &frozen_entries,
            &names,
            &hero_by_key,
            &hero_levels,
        );
    }

    /// What a pause's first frame holds that the frozen frames would lose: combat log deaths
    /// stamped between the last frame processed and the freeze, of a unit the state shows dead now
    /// (a hero, Roshan, or a building that stood until the last frame), and the restorations
    /// stamped in the same stretch, which the healing ledger counts.
    fn events_lost_at_freeze(
        &self,
        freeze_tick: u32,
        entities: &Entities,
        tables: &StringTables,
        batch: &CombatLogBuffer,
    ) -> Vec<EventKind> {
        use dotadem::kinds::combat_log as log;
        let Some(previous) = self.last_server_tick else {
            return Vec::new();
        };
        let names = CombatLogNames::new(tables);
        let mut restored = Vec::new();
        let restorations: Vec<_> = batch
            .entries()
            .flatten()
            .filter(|entry| is_restoration_lost_at_freeze(entry, previous, freeze_tick))
            .collect();
        self.project_combat_entries(&restorations, &names, &BTreeSet::new(), &mut restored);
        let mut collected =
            self.collect_freeze_deaths(previous, freeze_tick, entities, &names, batch);
        if collected.victims.is_empty() {
            return restored;
        }
        let mut building_gold = Vec::new();
        for entry in batch.entries().flatten() {
            if entry.kind.is_some_and(|kind| kind.0 == log::GOLD)
                && collected
                    .death_times
                    .contains(&crate::events::combat_time(&entry))
            {
                match entry.gold_reason {
                    Some(12 | 14) => collected.entries.push(entry),
                    Some(11) => building_gold.push(entry),
                    _ => {}
                }
            }
        }
        let mut deaths = Vec::new();
        self.project_combat_entries(&collected.entries, &names, &collected.victims, &mut deaths);
        self.project_freeze_building_deaths(
            collected.buildings,
            &building_gold,
            &names,
            &mut deaths,
        );
        deaths.retain(|event| {
            deceased_unit(event).map_or_else(
                || {
                    matches!(event, EventKind::Paid { from: Some(u), .. } if collected.victims.contains(u))
                        || (collected.roshan_victim
                            && matches!(
                                event,
                                EventKind::BossFell {
                                    objective: ObjectiveKind::Roshan,
                                    ..
                                }
                            ))
                },
                |unit| collected.victims.contains(&unit),
            )
        });
        deaths.append(&mut restored);
        deaths
    }

    fn collect_freeze_deaths<'a>(
        &self,
        previous: u32,
        freeze_tick: u32,
        entities: &Entities,
        names: &CombatLogNames<'a>,
        batch: &'a CombatLogBuffer,
    ) -> FreezeDeaths<'a> {
        use dotadem::kinds::combat_log as log;
        let mut out = FreezeDeaths::default();
        for entry in batch.entries().flatten() {
            if entry.kind.is_none_or(|kind| kind.0 != log::DEATH)
                || entry.is_target_illusion == Some(true)
                || entry.will_reincarnate == Some(true)
            {
                continue;
            }
            let Some(time) = entry.timestamp_raw.map(secs_to_ticks) else {
                continue;
            };
            if !frozen_between(time, previous, freeze_tick) {
                continue;
            }
            let Some(unit) = self.freeze_death_victim(&entry, names, entities, &out.victims) else {
                continue;
            };
            out.victims.insert(unit);
            if self.roshan_entity == Some(unit) {
                out.roshan_victim = true;
            }
            out.death_times.insert(crate::events::combat_time(&entry));
            if entry.is_target_building == Some(true) {
                out.buildings.push((entry, unit));
            } else {
                out.entries.push(entry);
            }
        }
        out
    }

    /// Settles each building death found at the freeze boundary alongside its matching `GOLD(11)`
    /// bounty entries without letting two same-timestamp buildings double-consume one bounty.
    fn project_freeze_building_deaths(
        &self,
        buildings: Vec<(CombatLogEntry<'_>, EntityId)>,
        building_gold: &[CombatLogEntry<'_>],
        names: &CombatLogNames<'_>,
        deaths: &mut Vec<EventKind>,
    ) {
        let mut used_building_gold = vec![false; building_gold.len()];
        for (entry, unit) in buildings {
            let died = BTreeSet::from([unit]);
            let entry_time = crate::events::combat_time(&entry);
            let mut single_batch = vec![entry];
            let mut candidate_indices = Vec::new();
            for (gold_idx, gold_entry) in building_gold.iter().enumerate() {
                if !used_building_gold[gold_idx]
                    && crate::events::combat_time(gold_entry) == entry_time
                {
                    single_batch.push(*gold_entry);
                    candidate_indices.push(gold_idx);
                }
            }
            let before_len = deaths.len();
            self.project_combat_entries(&single_batch, names, &died, deaths);
            for ev in &deaths[before_len..] {
                if let EventKind::Paid {
                    to,
                    payment: dotaoss_proto::Payment::Gold { amount, .. },
                    from: Some(from_unit),
                    ..
                } = *ev
                    && from_unit == unit
                    && let Some(&gold_idx) = candidate_indices.iter().find(|&&gi| {
                        !used_building_gold[gi]
                            && building_gold[gi].value.and_then(|v| i32::try_from(v).ok())
                                == Some(amount)
                            && names
                                .get(building_gold[gi].target_name)
                                .and_then(|k| self.hero_key_map.get(k))
                                .is_some_and(|&(slot, _, _)| slot == to)
                    })
                {
                    used_building_gold[gold_idx] = true;
                }
            }
        }
    }

    /// The unit a death entry of the freeze frame speaks of, when the state corroborates it: a
    /// hero not yet marked dead, Roshan alive at the last frame, or a building of that name and
    /// side alive at the last frame, all with no health and a life state other than alive now.
    /// `claimed` are the units earlier entries of the same freeze settled.
    fn freeze_death_victim(
        &self,
        entry: &CombatLogEntry<'_>,
        names: &CombatLogNames<'_>,
        entities: &Entities,
        claimed: &BTreeSet<EntityId>,
    ) -> Option<EntityId> {
        let target = names.get(entry.target_name)?;
        let team = entry
            .target_team
            .and_then(|value| team_from_dota(value as i32));
        let dead_now = |unit: EntityId, team: Team, hero: bool| {
            let serial = self
                .slot_serial
                .get(unit.index() as usize)
                .copied()
                .flatten()?;
            let body = entities
                .by_handle(Handle::new(unit.index(), serial))
                .filter(|e| e.is_active())?;
            let layout = self.layouts.get(&body.class_id())?;
            let kind_matches = !hero || matches!(layout.kind, ClassKind::Hero(_));
            (kind_matches
                && read_i32(body, layout.team.as_ref()).and_then(team_from_dota) == Some(team)
                && read_u32(body, layout.life_state.as_ref())? != 0
                && read_i32(body, layout.hp.as_ref())? <= 0)
                .then_some(unit)
        };
        if target == "npc_dota_roshan" {
            let rosh = self.roshan_entity?;
            if claimed.contains(&rosh) {
                return None;
            }
            if let Some(dead) = dead_now(rosh, Team::Neutral, false) {
                return Some(dead);
            }
            let serial = self
                .slot_serial
                .get(rosh.index() as usize)
                .copied()
                .flatten();
            let gone = serial.is_none_or(|s| {
                entities
                    .by_handle(Handle::new(rosh.index(), s))
                    .is_none_or(|e| !e.is_active())
            });
            let was_alive = self
                .last_written_view
                .as_ref()
                .is_some_and(|view| view.units.iter().any(|u| u.id == rosh));
            return (gone && was_alive).then_some(rosh);
        }
        if entry.is_target_building == Some(true) {
            let team = team?;
            return self.structure_index[team_bucket(team)]
                .get(target)?
                .iter()
                .map(|&(unit, _, _)| unit)
                .filter(|unit| self.prev_alive_structures.contains(unit))
                .filter(|unit| !claimed.contains(unit))
                .find_map(|unit| dead_now(unit, team, false));
        }
        let &(slot, unit, body_team) = self.hero_key_map.get(target)?;
        if entry.is_target_hero != Some(true)
            || team.is_some_and(|team| team != body_team)
            || self.hero_died_at_secs.contains_key(&slot)
        {
            return None;
        }
        dead_now(unit, body_team, true)
    }

    fn retain_pause_legal(&mut self, combat_log_buf: &mut CombatLogBuffer) {
        self.orders.retain_pause_legal();
        let _ = self.orders.drain_scans();
        self.pings.clear();
        self.rune_pickups.clear();
        self.source_events.clear_pending();
        let remaining = MAX_EVENTS_PER_BATCH.saturating_sub(self.pause_economy.len());
        self.pause_economy.extend(
            combat_log_buf
                .entries()
                .flatten()
                .filter_map(|entry| {
                    use dotadem::kinds::combat_log as log;
                    if !matches!(entry.kind?.0, log::PURCHASE | log::BUYBACK) {
                        return None;
                    }
                    // These economy records only name the hero, item or player ID.
                    let mut saved = CombatLogEntry::decode(&[]).expect("empty combat log entry");
                    saved.kind = entry.kind;
                    saved.target_name = entry.target_name;
                    saved.attacker_name = entry.attacker_name;
                    saved.value = entry.value;
                    Some(saved)
                })
                .take(remaining),
        );
        combat_log_buf.clear();
    }

    fn emit_pause_changed(&mut self, tick: u32, pause: PauseView, writer: &mut ReplayWriter) {
        if self.tick_budget_spent() {
            return;
        }
        self.admitted_ticks += 1;
        if self.match_started {
            self.write_pause(tick, pause, writer);
        } else {
            self.pregame_buffer.push(PregameItem::Pause { tick, pause });
        }
    }

    fn write_pause(&mut self, tick: u32, pause: PauseView, writer: &mut ReplayWriter) {
        let tick = Tick::new(tick);
        let has_prev_view = self.last_written_view.is_some();
        let view = match self.last_written_view.clone() {
            Some(mut view) => {
                view.tick = tick;
                view.pause = Some(pause);
                view.skipped_ticks.clear();
                view
            }
            None => {
                let mut players: Vec<PlayerView> = self
                    .active_picks
                    .iter()
                    .map(|pick| PlayerView {
                        slot: pick.slot,
                        team: pick.team,
                        hero: pick.hero,
                        unit: None,
                        level: 1,
                        kills: 0,
                        deaths: 0,
                        assists: 0,
                        respawn_left: Ticks::ZERO,
                        seen_at: None,
                        bought_back_at: None,
                        abandoned: false,
                        connected: true,
                        own: Some(dotaoss_proto::OwnPlayerView {
                            xp: 0,
                            gold: 0,
                            reliable_gold: 0,
                            net_worth: 0,
                            creep_score: CreepScore::default(),
                            buyback: BuybackView::default(),
                            backpack: dotaoss_proto::BackpackView::default(),
                            upgrades: dotaoss_proto::HeroUpgrades::default(),
                            stash: Some(vec![None; STASH_SLOTS]),
                            kit: None,
                            kit_mana: None,
                            courier_bag: None,
                            courier_respawn_left: None,
                            neutral_offers: Vec::new(),
                        }),
                    })
                    .collect();
                players.sort_by_key(|p| p.slot.index());
                WorldView {
                    tick,
                    players,
                    pause: Some(pause),
                    ..WorldView::default()
                }
            }
        };
        if has_prev_view
            && let Some(ref facts) = self.last_written_side_facts
            && !facts.is_empty()
        {
            writer.record(&ReplayRecord::SideFacts(facts.clone()));
        }
        writer.record(&ReplayRecord::Msg(ServerMsg::Spectate(Box::new(
            FullRecord::new(tick, view, Vec::new()),
        ))));
    }

    /// Verifies that the recording's header names the single supported Dota build. A second
    /// header is refused because no server writes one.
    fn read_header(&mut self, build: Option<i32>) -> Result<(), ConvertError> {
        if self.header_read {
            return Err(ConvertError::RepeatedHeader);
        }
        self.map_data =
            build
                .and_then(DotaMapData::of_build)
                .ok_or(ConvertError::UnsupportedBuild {
                    build,
                    supported: crate::SUPPORTED_BUILD_NUM,
                })?;
        self.stats.build_num = build.unwrap_or_default();
        self.header_read = true;
        Ok(())
    }

    fn flush_match_start(&mut self, writer: &mut ReplayWriter) {
        if self.match_started || self.active_picks.is_empty() {
            return;
        }
        let match_id = self
            .file_info_match_id
            .or_else(|| (self.stats.match_id != 0).then_some(self.stats.match_id))
            .unwrap_or(1);
        self.stats.match_id = match_id;
        self.stats.heroes = self
            .active_picks
            .iter()
            .map(|p| {
                dotaoss_core::hero_def(p.hero)
                    .map_or("unknown", |d| d.key)
                    .to_owned()
            })
            .collect();

        let info = build_match_info(match_id, self.active_picks.clone());
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(info),
        }));
        #[cfg(feature = "viewer")]
        {
            if let Some(showcase) = self.showcase.take() {
                showcase.record(writer);
            }
            for (team, name) in self.team_names.iter().enumerate() {
                if let Some(name) = name {
                    writer.record_dota_team_name(team as u8, name.clone());
                }
            }
        }
        let mut radiant_ord = 0u8;
        let mut dire_ord = 0u8;
        for pick in &self.active_picks {
            let name = if self.anonymize_names {
                match pick.team {
                    Team::Radiant => {
                        radiant_ord += 1;
                        format!("Radiant {radiant_ord}")
                    }
                    Team::Dire => {
                        dire_ord += 1;
                        format!("Dire {dire_ord}")
                    }
                    Team::Neutral | Team::Demo => format!("Seat {}", pick.slot.index() + 1),
                }
            } else {
                format!("Player {}", pick.slot.index() + 1)
            };
            writer.record(&ReplayRecord::Msg(ServerMsg::SeatIdentity(
                dotaoss_proto::SeatIdentity {
                    slot: pick.slot,
                    name,
                    bot: false,
                    version: None,
                },
            )));
        }
        self.match_started = true;

        // Emit pick-phase / pre-match chat with `tick: None` before the first match tick,
        // matching `Heard::tick`'s documented pre-match contract and server lobby chat.
        for said in std::mem::take(&mut self.prematch_said) {
            let Some(&slot) = self.player_id_to_slot.get(&said.player_id) else {
                continue;
            };
            let Says::Line(line) = said.says else {
                continue;
            };
            writer.record(&ReplayRecord::Heard(Heard {
                tick: None,
                from: Speaker::Seat(slot),
                line,
            }));
        }

        let buffered = std::mem::take(&mut self.pregame_buffer);
        for item in buffered {
            match item {
                PregameItem::Tick(tick) => self.write_tick(*tick, writer),
                PregameItem::Pause { tick, pause } => self.write_pause(tick, pause, writer),
            }
        }
    }

    fn write_tick(&mut self, frame: BufferedTick, writer: &mut ReplayWriter) {
        let BufferedTick {
            tick,
            #[cfg(feature = "viewer")]
            demo_tick,
            #[cfg(feature = "viewer")]
            cameras,
            orders,
            quickbuys,
            side_facts,
            view,
            events,
            heard,
            leaves,
        } = frame;
        self.stats.events_emitted += view
            .skipped_ticks
            .iter()
            .map(|step| step.events.len() as u64)
            .sum::<u64>();
        let tick_val = Tick::new(tick);
        let TickOrders { told, inferred } = orders;
        if !told.is_empty() {
            self.stats.order_batches_emitted += 1;
            self.stats.orders_emitted += told.len() as u64;
            writer.record(&ReplayRecord::Orders {
                tick: tick_val,
                orders: told,
            });
        }
        if !inferred.is_empty() {
            writer.record(&ReplayRecord::InferredOrders {
                tick: tick_val,
                orders: inferred,
            });
        }
        for (slot, items) in quickbuys {
            writer.record(&ReplayRecord::Quickbuy {
                tick: tick_val,
                slot,
                items,
            });
        }
        #[cfg(feature = "viewer")]
        for (slot, (previous, current)) in self.recorded_cameras.iter_mut().zip(cameras).enumerate()
        {
            if let Some(view) = current
                && Some(view) != *previous
            {
                *previous = Some(view);
                if let Some(slot) = u8::try_from(slot).ok().and_then(SlotId::new) {
                    writer.record(&ReplayRecord::Camera {
                        tick: tick_val,
                        slot,
                        view,
                    });
                }
            }
        }
        // Keep the projection facts beside the snapshot they describe.
        let non_empty_facts = side_facts.filter(|facts| !facts.is_empty());
        if let Some(ref facts) = non_empty_facts {
            writer.record(&ReplayRecord::SideFacts(facts.clone()));
        }
        self.stats.snapshots_emitted += 1;
        self.stats.events_emitted += events.len() as u64;
        let msg = ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord::new(
            tick_val, view, events,
        ))));
        writer.record(&msg);
        if let ReplayRecord::Msg(ServerMsg::Spectate(record)) = msg {
            self.last_written_view = Some(record.view);
            self.last_written_side_facts = non_empty_facts;
        }
        #[cfg(feature = "viewer")]
        self.highlights.snapshot(demo_tick, tick, writer);
        for line in heard {
            writer.record(&ReplayRecord::Heard(line));
        }
        for slot in leaves {
            self.stats.leaves_emitted += 1;
            writer.record(&ReplayRecord::Leave {
                tick: tick_val,
                slot,
            });
        }
    }

    fn finish_match(
        &mut self,
        entities: Option<&Entities>,
        tables: &StringTables,
        writer: &mut ReplayWriter,
    ) -> Result<(), ConvertError> {
        if let Some(ents) = entities {
            self.refresh_roster_and_stats(ents);
        }
        if !self.match_started {
            if self.active_picks.is_empty() {
                return Err(ConvertError::NoMatchData);
            }
            self.flush_match_start(writer);
        }

        let duration = self.last_emitted_tick.unwrap_or(0);
        self.stats.duration_ticks = duration;

        let mut slots = if self.last_slot_stats.len() == self.active_picks.len() {
            self.last_slot_stats.clone()
        } else {
            self.active_picks
                .iter()
                .map(|p| SlotStats {
                    slot: p.slot,
                    kills: 0,
                    deaths: 0,
                    assists: 0,
                    last_hits: 0,
                    denies: 0,
                    net_worth: 0,
                    hero_damage: 0,
                    structure_damage: 0,
                    current_net_worth: 0,
                })
                .collect()
        };
        slots.sort_unstable_by_key(|s| s.slot);
        let match_stats = MatchStats {
            duration: Ticks::new(duration),
            slots,
            leaves: self.leaves.clone(),
        };

        if let Some(entities) = entities {
            self.record_draft(entities, tables, writer);
        }
        #[cfg(feature = "viewer")]
        self.highlights.finish(writer);

        let winner = self.observed_winner.or(self.file_info_winner);
        if let Some(w) = winner
            && matches!(w, Team::Radiant | Team::Dire)
        {
            self.stats.finished = true;
            self.stats.winner = format!("{w:?}");
            writer.record(&ReplayRecord::Msg(ServerMsg::MatchOver {
                winner: w,
                stats: match_stats,
            }));
        } else {
            self.stats.finished = false;
            self.stats.winner = "Aborted".into();
            writer.record(&ReplayRecord::Msg(ServerMsg::MatchAborted {
                reason: AbortReason::Stopped,
                stats: Some(match_stats),
            }));
        }
        Ok(())
    }

    fn capture_drafted_abilities(&mut self, entities: &Entities, tables: &StringTables) {
        const AD_PLACES: [usize; 4] = [0, 1, 2, 5];
        for seat in &self.active_seats {
            let Some(hero) = seat.hero_handle.and_then(|h| entities.by_handle(h)) else {
                continue;
            };
            let player = seat.player_id as i32;
            for place in AD_PLACES {
                let key = (player, place);
                if self.drafted_hero_abilities.contains_key(&key) {
                    continue;
                }
                if let Some(ability_id) = read_base_ability_at(entities, tables, hero, place) {
                    self.drafted_hero_abilities.insert(key, ability_id);
                }
            }
        }
    }

    fn record_draft(&self, entities: &Entities, tables: &StringTables, writer: &mut ReplayWriter) {
        let seat = |player: i32| {
            self.active_seats
                .iter()
                .find(|seat| seat.player_id as i32 == player)
        };
        let ability_at = |player, place: usize| {
            self.drafted_hero_abilities
                .get(&(player, place))
                .copied()
                .or_else(|| {
                    let hero = entities.by_handle(seat(player)?.hero_handle?)?;
                    read_base_ability_at(entities, tables, hero, place)
                })
        };
        self.draft.record(
            writer,
            |player| seat(player).map(|seat| (seat.slot, seat.team)),
            ability_at,
            &self
                .player_resource
                .picks_in_order(entities, &self.active_seats),
        );
    }

    fn reset_pregame_state(&mut self) {
        self.pregame_buffer.clear();
        // The discarded pregame ticks never reach the output, so they no longer spend the budget.
        self.admitted_ticks = 0;
        self.last_emitted_tick = None;
        self.prev_talents.clear();
        self.scepter_choices.clear();
        self.prev_ability_layout.clear();
        self.prev_hero_level.clear();
        self.emitted_hero_levels.clear();
        self.prev_neutral_crafting.clear();
        self.prev_neutral_crafts.clear();
        self.prev_quickbuys.clear();
        self.prev_teleports.clear();
        self.pending_teleport_bodies.get_mut().clear();
        self.hero_died_at_secs.clear();
        self.source_events = SourceEvents::default();
        self.prev_bottled_rune.clear();
        self.rune_pickups.clear();
        self.rune_reports = RuneReports::default();
        self.pings.clear();
        self.said.clear();
        self.last_seen.clear();
        self.prev_rune_ids.clear();
        self.lotus_stock = LotusStock::default();
        self.prev_lotuses_taken.clear();
        self.prev_capturable_team.clear();
        self.mega_creeps_emitted = [false; 2];
        self.paused_at_tick = None;
        self.last_written_view = None;
        self.last_written_side_facts = None;
        self.pending_pause_by = None;
        self.active_pause_by = None;
        self.pause_economy.clear();
        self.pause_boundary_events.clear();
        self.shrine_readiness = ShrineReadinessTracker::default();
        self.gathering = GatheringTracker::default();
        self.action_phases = ActionPhaseTracker::default();
        self.aggro = AggroTracker::default();
        self.melee_attacks = MeleeAttackTracker::default();
        self.hook_tethers = MeatHookTetherTracker::default();
        #[cfg(feature = "viewer")]
        {
            self.lifecycle_jumps = LifecycleAndJumpTracker::default();
            self.recaps = RecapTracker::default();
            self.recorded_cameras = [None; MAX_SEATS];
        }
        self.roshan_falls = 0;
        self.roshan_fell_at = None;
        self.roshan_alive_seen = SeenBy::default();
        self.roshan_entity = None;
        self.roshan_movement = RoshanMovement::default();
        self.tormentor_entity = None;
        self.drafted_hero_abilities.clear();
        self.prev_alive_structures.clear();
        self.died_structures_this_tick.clear();
        self.caster_facts.clear();
        self.other_casters.get_mut().clear();
        self.sinister_gaze_dist.clear();
        self.unit_ability_entity_map.clear();
        self.unit_ability_id_map.clear();
        self.ability_entity_map.clear();
        self.unit_item_entity_map.clear();
        self.item_entity_map.clear();
        self.unit_observations.clear();
        self.unit_stats.clear();
        self.prev_felled_trees.clear();
        self.sight_cache = SightCache::new();
        self.hero_entity_id.clear();
        self.seat_couriers.clear();
        self.illusion_births.clear();
        self.temp_tree_ids.clear();
        self.next_temp_tree_id = 0;
        self.hero_key_map.clear();
        for bucket in &mut self.summon_owner_map {
            bucket.clear();
        }
        self.combat_units.clear();
        self.abandoned_slots.clear();
        self.leaves.clear();
        self.kit_history = KitHistory::default();
        self.known_inflictors.get_mut().clear();
        self.resting_kits.clear();
        self.backpack_seen_items.clear();
        self.projectiles = ProjectileTracker::new();
        self.ground_effects = GroundEffects::default();
        self.mana_costs = ManaCosts::default();
        self.early_waves = EarlyWaves::default();
        self.recent_aims = RecentAimTracker::default();
        self.orders.clear();
        self.bag_sale_marks.clear();
        self.prev_scan_charges = [None; 2];
        self.last_scan_clock = None;
        self.active_radars = [Vec::new(), Vec::new()];
        // Reset per-match accumulated conversion counters while keeping header/swap metadata.
        let preserved_match_id = self.stats.match_id;
        let preserved_build = self.stats.build_num;
        let preserved_swaps = self.stats.pregame_swaps_discarded;
        let preserved_frames = self.stats.demo_frames;
        let preserved_input = self.stats.input_bytes;
        self.stats = ConvertStats {
            match_id: preserved_match_id,
            build_num: preserved_build,
            pregame_swaps_discarded: preserved_swaps,
            demo_frames: preserved_frames,
            input_bytes: preserved_input,
            ..ConvertStats::default()
        };
    }

    fn read_roster(&self, entities: &Entities) -> Option<Vec<SeatInfo>> {
        let pr_ent = entities.by_handle(self.player_resource.handle?)?;
        let cat = catalogue();
        let mut rad: Vec<(usize, usize, HeroId, Option<Handle>)> = Vec::new();
        let mut dire: Vec<(usize, usize, HeroId, Option<Handle>)> = Vec::new();

        for pid in 0..MAX_PLAYER_RESOURCE_SLOTS {
            let team = read_i32(pr_ent, self.player_resource.player_team[pid].as_ref())
                .and_then(team_from_dota);
            let Some(team) = team.filter(|t| matches!(t, Team::Radiant | Team::Dire)) else {
                continue;
            };
            let tslot_raw = read_i32(pr_ent, self.player_resource.team_slot[pid].as_ref());
            let valve_hid =
                read_i32(pr_ent, self.player_resource.selected_hero_id[pid].as_ref()).unwrap_or(0);
            let hero_handle = self.player_resource.selected_hero_handle[pid]
                .as_ref()
                .and_then(|p| pr_ent.handle_at(p))
                .filter(|h| h.is_valid());
            let hero_id = cat.hero_by_valve_id(valve_hid).or_else(|| {
                let ent = entities.by_handle(hero_handle?)?;
                let cls = entities.classes().get(ent.class_id())?.name();
                cat.hero_by_name(cls)
            });
            let Some(hero_id) = hero_id else {
                // Team coaches / non-playing staff carry `m_iPlayerTeam == 2|3` with no hero and
                // `m_iTeamSlot` outside `0..5`. Skip them rather than rejecting the whole match;
                // still wait if an active playing slot (`0..5`) has not resolved its hero yet.
                if tslot_raw.is_some_and(|v| (0..TEAM_DATA_SLOTS as i32).contains(&v)) {
                    return None;
                }
                continue;
            };
            let tslot = tslot_raw
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(pid);
            let entry = (tslot, pid, hero_id, hero_handle);
            if team == Team::Radiant {
                rad.push(entry);
            } else {
                dire.push(entry);
            }
        }
        if rad.is_empty()
            || dire.is_empty()
            || rad.len() + dire.len() > dotaoss_proto::limits::MAX_SEATS
        {
            return None;
        }
        rad.sort_unstable_by_key(|&(ts, pid, _, _)| (ts, pid));
        dire.sort_unstable_by_key(|&(ts, pid, _, _)| (ts, pid));

        // Keep genuine team seats even when one side is short. Retain compact
        // allocation for older replays without distinct, valid team-slot fields.
        let canonical_slots = [&rad, &dire].into_iter().all(|side| {
            side.last().is_some_and(|entry| entry.0 < TEAM_DATA_SLOTS)
                && side.windows(2).all(|pair| pair[0].0 != pair[1].0)
        });
        let mut seats = Vec::with_capacity(rad.len() + dire.len());
        for (i, (ts, pid, hero, hero_handle)) in rad.into_iter().enumerate() {
            let Some(slot) = SlotId::new(if canonical_slots { ts } else { i } as u8) else {
                continue;
            };
            seats.push(SeatInfo {
                slot,
                player_id: pid,
                team: Team::Radiant,
                team_slot: ts.min(TEAM_DATA_SLOTS - 1),
                hero,
                hero_handle,
            });
        }
        let rad_len = seats.len();
        for (i, (ts, pid, hero, hero_handle)) in dire.into_iter().enumerate() {
            let Some(slot) = SlotId::new(if canonical_slots {
                TEAM_DATA_SLOTS + ts
            } else {
                rad_len + i
            } as u8) else {
                continue;
            };
            seats.push(SeatInfo {
                slot,
                player_id: pid,
                team: Team::Dire,
                team_slot: ts.min(TEAM_DATA_SLOTS - 1),
                hero,
                hero_handle,
            });
        }
        Some(seats)
    }

    fn rebuild_player_slot_map(&mut self) {
        self.player_id_to_slot.clear();
        for seat in &self.active_seats {
            self.player_id_to_slot
                .insert(seat.player_id as i32, seat.slot);
        }
    }

    fn refresh_roster_and_stats(&mut self, entities: &Entities) {
        if self.active_seats.is_empty() {
            return;
        }
        let pr_ent = self
            .player_resource
            .handle
            .and_then(|h| entities.by_handle(h));
        let rad_ent = self.radiant_data.handle.and_then(|h| entities.by_handle(h));
        let dire_ent = self.dire_data.handle.and_then(|h| entities.by_handle(h));

        let mut stats = Vec::with_capacity(self.active_seats.len());
        for seat in &self.active_seats {
            let pid = seat.player_id;
            let (kills, deaths, assists) = pr_ent.map_or((0, 0, 0), |pr| {
                (
                    read_u32(pr, self.player_resource.kills[pid].as_ref())
                        .unwrap_or(0)
                        .min(u32::from(u16::MAX)) as u16,
                    read_u32(pr, self.player_resource.deaths[pid].as_ref())
                        .unwrap_or(0)
                        .min(u32::from(u16::MAX)) as u16,
                    read_u32(pr, self.player_resource.assists[pid].as_ref())
                        .unwrap_or(0)
                        .min(u32::from(u16::MAX)) as u16,
                )
            });
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, rad_ent),
                Team::Dire => (&self.dire_data, dire_ent),
                Team::Neutral | Team::Demo => (&self.radiant_data, None),
            };
            let ts = seat.team_slot;
            let (last_hits, denies, net_worth, hero_damage, structure_damage, current_net_worth) =
                td_ent.map_or((0, 0, 0, 0, 0, 0), |td| {
                    let lh = read_u32(td, td_paths.last_hits[ts].as_ref())
                        .unwrap_or(0)
                        .min(u32::from(u16::MAX)) as u16;
                    let dn = read_u32(td, td_paths.denies[ts].as_ref())
                        .unwrap_or(0)
                        .min(u32::from(u16::MAX)) as u16;
                    let earned = read_i32(td, td_paths.total_earned_gold[ts].as_ref()).unwrap_or(0);
                    let lost = read_i32(td, td_paths.gold_lost_to_death[ts].as_ref()).unwrap_or(0);
                    let nw = read_i32(td, td_paths.net_worth[ts].as_ref()).unwrap_or(0);
                    let hdmg = read_f32(td, td_paths.hero_damage[ts].as_ref())
                        .map_or(0, |v| v.max(0.0) as i32);
                    let tdmg = read_f32(td, td_paths.tower_damage[ts].as_ref())
                        .map_or(0, |v| v.max(0.0) as i32);
                    (
                        lh,
                        dn,
                        earned.saturating_sub(lost).max(0),
                        hdmg,
                        tdmg,
                        nw.max(0),
                    )
                });
            stats.push(SlotStats {
                slot: seat.slot,
                kills,
                deaths,
                assists,
                last_hits,
                denies,
                net_worth,
                hero_damage,
                structure_damage,
                current_net_worth,
            });
        }
        self.last_slot_stats = stats;
    }

    /// Projects the entire Source 2 entity snapshot at `dotaoss_tick` into a validated `WorldView`,
    /// state-diff `EventKind`s, and newly abandoned seats through five ordered passes:
    /// 1. `collect_entities`
    /// 2. `read_unit_kit_and_modifiers` & 3. `derive_unit_stats_and_statuses` (`build_units`)
    /// 4. `compute_visibility`
    /// 5. `step_combat_and_objectives`
    ///
    /// Followed by optional `#[cfg(feature = "viewer")] collect_viewer_state` in `process_tick`.
    fn build_tick_state(
        &mut self,
        clock: SnapshotClock,
        dt_ticks: u32,
        entities: &Entities,
        tables: &StringTables,
        gr_ent: &Entity,
    ) -> TickBuildOutput {
        self.kit_history.begin_tick();
        let env = self.build_snapshot_env(clock, dt_ticks, entities, tables, gr_ent);
        let mut events: Vec<EventKind> = Vec::new();
        let mut collected = self.collect_entities(&env, &mut events);
        let mut built = self.build_units(&env, &mut collected, &mut events);
        let vis = self.compute_visibility(&env, &collected, &mut built, &mut events);
        let mut output = self.step_combat_and_objectives(&env, collected, built, vis, events);
        self.seat_couriers.clear();
        for unit in &output.view.units {
            if unit.kind == UnitKind::Courier
                && let Some(owner) = unit.owner
            {
                self.seat_couriers.insert(owner, unit.id.index());
            }
        }
        self.enrich_projected_modifiers(&env, &mut output.view);
        self.apply_hostile_dot_statuses(&mut output.view);
        self.kit_history.reconcile_tick_view(
            &self.modifiers,
            entities,
            tables,
            env.clock.dotaoss_tick,
            env.clock.now_secs,
            &mut output.view,
        );
        self.name_idx_paths = env.name_idx_paths;
        self.known_inflictors = env.known_inflictors;
        output
    }

    fn enrich_projected_modifiers(&self, env: &tick_passes::SnapshotEnv<'_>, view: &mut WorldView) {
        let now_secs = env.clock.now_secs;
        self.modifiers
            .mark_broken_aura_effects(&mut view.units, now_secs, env.tables);
        self.modifiers.enrich_meat_shield_stacks(
            &mut view.units,
            &view.talents,
            now_secs,
            env.tables,
            |raw| self.caster_facts.get(&raw).copied(),
        );
        self.reconcile_unit_statuses(env, view);
        self.modifiers.refine_effective_controls(
            &mut view.units,
            &view.talents,
            now_secs,
            env.tables,
            |raw| self.caster_facts.get(&raw).copied(),
        );
        let units = &view.units;
        let talents = &view.talents;
        let players = &view.players;
        let caster_info = |raw: u32| -> Option<(crate::derived_stats::CasterFacts, i32)> {
            let handle = Handle::from_raw(raw);
            if !handle.is_valid() {
                return None;
            }
            if let Some(unit) = units.iter().find(|u| u.id.index() == handle.index()) {
                let facts = unit_caster_facts(unit, talents)?;
                return Some((facts, active_aoe_bonus(unit, players)));
            }
            self.caster_facts.get(&raw).copied().map(|facts| (facts, 0))
        };
        let team_of_handle = |raw: u32| -> Option<Team> {
            let handle = Handle::from_raw(raw);
            if !handle.is_valid() {
                return None;
            }
            if let Some(unit) = units.iter().find(|u| u.id.index() == handle.index()) {
                return Some(unit.team);
            }
            let ent = env.entities.by_handle(handle)?;
            let layout = self.layouts.get(&ent.class_id())?;
            read_i32(ent, layout.team.as_ref()).and_then(team_from_dota)
        };
        self.modifiers.enrich_ground_zones(
            now_secs,
            env.tables,
            |raw| env.resolve_inflictor(raw),
            caster_info,
            team_of_handle,
            &mut view.ground_zones,
        );
    }

    fn reconcile_unit_statuses(&self, env: &tick_passes::SnapshotEnv<'_>, view: &mut WorldView) {
        let ptv_breakable = dotaoss_core::passive_policy::is_breakable(AbilityId::PIERCE_THE_VEIL);

        for unit in &mut view.units {
            self.reconcile_pierce_the_veil_disarm(env, unit, ptv_breakable);
        }
    }

    /// Learned Pierce the Veil lets non-illusion, non-broken heroes attack while ethereal
    /// unless Source 2 explicitly set disarmed, hexed, or feared.
    fn reconcile_pierce_the_veil_disarm(
        &self,
        env: &tick_passes::SnapshotEnv<'_>,
        unit: &mut UnitView,
        ptv_breakable: bool,
    ) {
        if (unit.statuses.bits & StatusFlags::ETHEREAL == 0)
            || (unit.statuses.bits & StatusFlags::DISARMED == 0)
            || unit.is_illusion
            || (ptv_breakable && (unit.statuses.bits & StatusFlags::BROKEN != 0))
            || !unit
                .abilities
                .iter()
                .any(|a| a.id == AbilityId::PIERCE_THE_VEIL && a.level.is_some_and(|l| l > 0))
        {
            return;
        }
        let explicit_disarm = env
            .entities
            .get(unit.id.index())
            .and_then(|ent| {
                let layout = self.layouts.get(&ent.class_id())?;
                layout.unit_state64.as_ref().and_then(|p| ent.u64(p))
            })
            .is_some_and(|s| {
                s & (unit_state::DISARMED | unit_state::HEXED | unit_state::FEARED) != 0
            });
        if !explicit_disarm {
            unit.statuses.bits &= !StatusFlags::DISARMED;
        }
    }

    fn apply_hostile_dot_statuses(&self, view: &mut WorldView) {
        let unit_teams: FxHashMap<EntityId, Team> =
            view.units.iter().map(|u| (u.id, u.team)).collect();
        for unit in &mut view.units {
            if unit.statuses.bits & StatusFlags::DOT != 0 {
                continue;
            }
            let has_hostile_dot = unit.effects.iter().any(|effect| {
                crate::catalogue::wears_health_down_when_hostile(effect.id)
                    && effect.caster.is_some_and(|caster| {
                        unit_teams
                            .get(&caster)
                            .is_some_and(|&caster_team| caster_team != unit.team)
                    })
            });
            if has_hostile_dot {
                unit.statuses.bits |= StatusFlags::DOT;
            }
        }
    }

    fn project_forecasts(&self, entities: &Entities, now_secs: f32, view: &mut WorldView) {
        let entitled = [
            (Team::Radiant, &self.radiant_data),
            (Team::Dire, &self.dire_data),
        ]
        .into_iter()
        .filter(|(team, _)| dotaoss_core::visibility::team_knows_prognosticate(view, *team));
        let can_tell_team = entitled.clone().next().is_some();
        let forecasts = entitled.map(|(team, paths)| {
            let Some((power_rune, roshan)) =
                self.forecast_permissions[team_bucket(team)].read(entities)
            else {
                return (None, None);
            };
            let Some(data) = paths.handle.and_then(|handle| entities.by_handle(handle)) else {
                return (None, None);
            };
            (
                power_rune
                    .then(|| paths.power_rune_forecast(data, entities))
                    .flatten(),
                roshan
                    .then(|| paths.roshan_forecast(data, now_secs, view.tick.index()))
                    .flatten(),
            )
        });
        // The full view holds one forecast. Every team that the projector can tell
        // must have the same forecast in its own Source data.
        let (rune, respawn) = if can_tell_team {
            (
                common_forecast(forecasts.clone().map(|(rune, _)| rune)),
                common_forecast(forecasts.map(|(_, roshan)| roshan)),
            )
        } else {
            let paths = &self.spectator_data;
            let data = paths.handle.and_then(|handle| entities.by_handle(handle));
            (
                data.and_then(|d| paths.power_rune_forecast(d, entities)),
                data.and_then(|d| paths.roshan_forecast(d, now_secs, view.tick.index())),
            )
        };
        view.predicted_power_rune = rune;
        if let Some(lair) = view.lairs.first_mut() {
            lair.predicted_respawn_at = respawn.map(Tick::new);
        }
    }

    fn resolve_unit_owner(
        &self,
        ent: &Entity,
        layout: &UnitClassLayout,
        primary_hero_by_handle: &FxHashMap<Handle, SeatInfo>,
        unit_team: Team,
    ) -> Option<SlotId> {
        let on_unit_team = |slot: SlotId| -> bool {
            self.active_picks
                .iter()
                .any(|p| p.slot == slot && p.team == unit_team)
        };

        // 1. Single-bit `m_iIsControllableByPlayer64` on `unit_team` is the most authoritative
        //    owner signal for dominated creeps (Enchant, Infest, Holy Persuasion) and cross-hero
        //    illusions (Shadow Demon Disruption/Servant, Dark Seer Wall, Grimstroke Dark Portrait)
        //    where `m_iPlayerID` still holds the copied enemy hero's player ID.
        let ctrl_mask = layout
            .controllable_by_player64
            .as_ref()
            .and_then(|p| ent.u64(p))
            .unwrap_or(0);
        if ctrl_mask != 0 {
            let mut team_controllers = self.active_seats.iter().filter(|seat| {
                seat.team == unit_team
                    && seat.player_id < 64
                    && (ctrl_mask & (1u64 << seat.player_id)) != 0
            });
            if let Some(first) = team_controllers.next()
                && team_controllers.next().is_none()
            {
                return Some(first.slot);
            }
        }

        // 2. Explicit owner fields matching `unit_team`.
        if let Some(pid) = read_player_id(ent, layout.player_owner.as_ref())
            && let Some(&slot) = self.player_id_to_slot.get(&pid)
            && on_unit_team(slot)
        {
            return Some(slot);
        }
        if let Some(owner_h) = layout
            .owner_entity
            .as_ref()
            .and_then(|p| ent.handle_at(p))
            .filter(|h| h.is_valid())
        {
            if let Some(&pid) = self.controller_to_player_id.get(&(owner_h.index() as i32))
                && let Some(&slot) = self.player_id_to_slot.get(&pid)
                && on_unit_team(slot)
            {
                return Some(slot);
            }
            if let Some(seat) = primary_hero_by_handle.get(&owner_h)
                && seat.team == unit_team
            {
                return Some(seat.slot);
            }
        }
        if let Some(npc_h) = layout
            .owner_npc
            .as_ref()
            .and_then(|p| ent.handle_at(p))
            .filter(|h| h.is_valid())
            && let Some(seat) = primary_hero_by_handle.get(&npc_h)
            && seat.team == unit_team
        {
            return Some(seat.slot);
        }

        // 3. Multi-bit `m_iIsControllableByPlayer64` (shared unit control): pick the first
        //    matching seat on `unit_team` if no single explicit owner matched above.
        if ctrl_mask != 0
            && let Some(seat) = self.active_seats.iter().find(|seat| {
                seat.team == unit_team
                    && seat.player_id < 64
                    && (ctrl_mask & (1u64 << seat.player_id)) != 0
            })
        {
            return Some(seat.slot);
        }

        // 4. Fallback to `m_iPlayerID` ONLY when it matches `unit_team` (never attribute a
        //    cross-hero enemy replica back to the copied victim!).
        if let Some(pid) = read_player_id(ent, layout.hero_player_id.as_ref())
            && let Some(&slot) = self.player_id_to_slot.get(&pid)
            && on_unit_team(slot)
        {
            return Some(slot);
        }
        None
    }

    fn build_teleports(
        &self,
        now_secs: f32,
        entities: &Entities,
        tables: &StringTables,
        primary_hero_by_handle: &FxHashMap<Handle, SeatInfo>,
        visible_handle_set: &FxHashMap<u32, EntityId>,
        units: &[UnitView],
    ) -> Vec<TeleportView> {
        let mut pending = self.pending_teleport_bodies.borrow_mut();
        pending.clear();
        let active = self.modifiers.active_teleports(now_secs, tables);
        if active.is_empty() {
            return Vec::new();
        }
        let mut by_body: BTreeMap<(SlotId, bool, Option<EntityId>), TeleportView> = BTreeMap::new();
        for tp in active {
            let parent_handle = Handle::from_raw(tp.parent_handle);
            let Some(parent_ent) = entities.by_handle(parent_handle).filter(|e| e.is_active())
            else {
                continue;
            };
            let (seat, is_secondary, body_eid) =
                if let Some(&seat) = primary_hero_by_handle.get(&parent_handle) {
                    let eid = visible_handle_set
                        .get(&tp.parent_handle)
                        .copied()
                        .or_else(|| self.hero_entity_id.get(&seat.slot).copied());
                    (seat, false, eid)
                } else {
                    let Some(&eid) = visible_handle_set.get(&tp.parent_handle) else {
                        continue;
                    };
                    let Ok(unit_idx) = units.binary_search_by_key(&eid, |u| u.id) else {
                        continue;
                    };
                    let unit = &units[unit_idx];
                    let is_specialist = !unit.is_illusion
                        && (unit.kind == UnitKind::Hero
                            || (unit.kind == UnitKind::CreepHero
                                && self
                                    .layouts
                                    .get(&parent_ent.class_id())
                                    .is_some_and(|l| l.kind == ClassKind::SpiritBear)));
                    let Some(owner) = is_specialist.then_some(unit.owner).flatten() else {
                        continue;
                    };
                    let Some(&seat) = self.active_seats.iter().find(|s| s.slot == owner) else {
                        continue;
                    };
                    (seat, true, Some(eid))
                };
            let dest = source2_to_vec2(tp.destination_s2.0, tp.destination_s2.1);
            let (ticks_left, ticks_total) =
                match modifier_ticks(tp.creation_time, tp.duration, now_secs) {
                    Some((left, total)) => (left.max(1), total.max(left).max(1)),
                    None => {
                        let total = secs_to_ticks(tp.duration).max(1);
                        (total, total)
                    }
                };
            // Resolve target allied building/unit handle first, falling back to nearest allied
            // scroll-eligible structure, then structure, then allied unit to the destination.
            let building = tp
                .custom_entity_handle
                .and_then(|h| visible_handle_set.get(&h).copied())
                .or_else(|| {
                    units
                        .iter()
                        .filter(|u| {
                            u.team == seat.team && dotaoss_core::kind_def(u.kind).takes_scrolls
                        })
                        .min_by_key(|u| dist_sq_vec2(u.pos, dest))
                        .map(|u| u.id)
                })
                .or_else(|| {
                    units
                        .iter()
                        .filter(|u| u.team == seat.team && dotaoss_core::kind_def(u.kind).structure)
                        .min_by_key(|u| dist_sq_vec2(u.pos, dest))
                        .map(|u| u.id)
                })
                .or_else(|| {
                    units
                        .iter()
                        .filter(|u| u.team == seat.team)
                        .min_by_key(|u| dist_sq_vec2(u.pos, dest))
                        .map(|u| u.id)
                });
            let Some(building) = building else {
                continue;
            };
            by_body.insert(
                (seat.slot, is_secondary, body_eid),
                TeleportView {
                    slot: seat.slot,
                    team: seat.team,
                    building,
                    destination: dest,
                    ticks_left: Ticks::new(ticks_left),
                    ticks_total: Ticks::new(ticks_total),
                },
            );
        }
        let max_teleports = dotaoss_proto::limits::MAX_SEATS * 6;
        let mut out = Vec::with_capacity(by_body.len().min(max_teleports));
        for ((_, _, body_eid), view) in by_body.into_iter().take(max_teleports) {
            pending.push((body_eid, view));
            out.push(view);
        }
        out
    }

    fn diff_teleports(
        &mut self,
        current: &[TeleportView],
        units: &[UnitView],
        events: &mut Vec<EventKind>,
    ) {
        const TP_FINISH_TOLERANCE_TICKS: u32 = 15;
        let pending = std::mem::take(&mut *self.pending_teleport_bodies.borrow_mut());
        let use_pending = pending.len() == current.len();
        let unit_pos = |id: EntityId| {
            let index = units.binary_search_by_key(&id, |u| u.id).ok()?;
            Some(units[index].pos)
        };
        let body_at = |body_id: Option<EntityId>| {
            let id = body_id?;
            Some((id, unit_pos(id)?))
        };
        let mut next: BTreeMap<(SlotId, Option<EntityId>), TeleportSample> = BTreeMap::new();
        for (idx, view) in current.iter().enumerate() {
            let body_id = if use_pending { pending[idx].0 } else { None }
                .or_else(|| self.hero_entity_id.get(&view.slot).copied());
            let key = (view.slot, body_id);
            let origin = self
                .prev_teleports
                .get(&key)
                .filter(|prev| {
                    prev.view.destination == view.destination
                        && prev.view.ticks_total == view.ticks_total
                        && prev.view.ticks_left >= view.ticks_left
                })
                .and_then(|prev| prev.origin)
                .filter(|(id, _)| body_id == Some(*id))
                .or_else(|| body_at(body_id));
            next.insert(
                key,
                TeleportSample {
                    view: *view,
                    origin,
                },
            );
        }
        for (&key @ (slot, body_id), prev) in &self.prev_teleports {
            if next.contains_key(&key) || events.len() >= MAX_EVENTS_PER_BATCH {
                continue;
            }
            let building_pos = (Some(prev.view.building) != body_id)
                .then(|| unit_pos(prev.view.building))
                .flatten();
            let near_target = |point: Vec2, radius: Fixed| {
                point.within(prev.view.destination, radius)
                    || building_pos.is_some_and(|bp| point.within(bp, radius))
            };
            let landed = prev.origin.zip(body_at(body_id)).is_some_and(
                |((before_id, before), (id, pos))| {
                    if before_id != id || pos.within(before, Fixed::from_int(32)) {
                        return false;
                    }
                    if prev.view.ticks_left.count() <= TP_FINISH_TOLERANCE_TICKS {
                        near_target(pos, Fixed::from_int(800))
                    } else {
                        !near_target(before, Fixed::from_int(800))
                            && !pos.within(before, Fixed::from_int(800))
                            && near_target(pos, Fixed::from_int(100))
                    }
                },
            );
            events.push(EventKind::Teleported { slot, landed });
        }
        self.prev_teleports = next;
    }

    /// Tells an order for every purchase whose own the replay does not hold: one made through the
    /// quickbuy, of which the log is all there is.
    fn infer_purchase_orders(&mut self, events: &[EventKind], orders: &mut TickOrders) {
        for event in events {
            let &EventKind::ItemBought { slot, item } = event else {
                continue;
            };
            if !self.orders.explain_purchase(slot, item) {
                orders.infer(slot, Order::Buy { item });
                self.stats.orders.total_messages += 1;
                self.stats.orders.record_mapped("PURCHASE_ITEM_SYNTH");
            }
        }
    }

    /// The quickbuy of every seat that changed it since the last tick.
    fn changed_quickbuys(&mut self, entities: &Entities) -> Vec<(SlotId, Vec<QuickbuyItem>)> {
        let mut changed = Vec::new();
        let standing =
            |paths: &TeamDataPaths| paths.handle.and_then(|handle| entities.by_handle(handle));
        let (radiant, dire) = (standing(&self.radiant_data), standing(&self.dire_data));
        for seat in &self.active_seats {
            let (paths, team_data) = match seat.team {
                Team::Radiant => (&self.radiant_data, radiant),
                Team::Dire => (&self.dire_data, dire),
                Team::Neutral | Team::Demo => continue,
            };
            let (Some(team_data), Some(quickbuy)) =
                (team_data, paths.quickbuys.get(seat.team_slot))
            else {
                continue;
            };
            let before = self.prev_quickbuys.entry(seat.slot).or_default();
            if !quickbuy.read(team_data).eq(before.iter().copied()) {
                *before = quickbuy.read(team_data).collect();
                changed.push((seat.slot, before.clone()));
            }
        }
        changed
    }

    fn synthesize_talent_orders(
        &mut self,
        hero_talents: &BTreeMap<SlotId, dotaoss_proto::TalentView>,
    ) {
        for (&slot, tv) in hero_talents {
            let may_learn_attr = tv.may_learn_attribute_bonus.unwrap_or(false);
            if let Some((prev_learned, prev_attr, prev_may_learn_attr)) = self
                .prev_talents
                .insert(slot, (tv.learned, tv.attribute_bonus, may_learn_attr))
            {
                for ts in (0..TalentSlot::COUNT).filter_map(TalentSlot::new) {
                    if tv.learned.has(ts) && !prev_learned.has(ts) {
                        self.orders
                            .push_synthetic(slot, Order::LearnTalent { talent: ts });
                        self.stats.orders.total_messages += 1;
                        self.stats.orders.record_mapped("TRAIN_TALENT_SYNTH");
                    }
                }
                // Dota 7.42a auto-increments `special_bonus_attributes` on empty levels (15, 17,
                // 19, 21..26) without a player click or unspent skill point. Only synthesize
                // `Order::LearnAttributeBonus` when the hero could actually spend a skill point
                // on Attribute Bonus on the preceding tick.
                if tv.attribute_bonus > prev_attr && prev_may_learn_attr {
                    for _ in 0..(tv.attribute_bonus - prev_attr) {
                        self.orders.push_synthetic(slot, Order::LearnAttributeBonus);
                        self.stats.orders.total_messages += 1;
                        self.stats.orders.record_mapped("TRAIN_ATTR_SYNTH");
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn step_lotus_pools(
        &mut self,
        dotaoss_tick: u32,
        schedule: rules::Schedule,
        pools: &mut [PoolView],
        units: &[UnitView],
        rad_ent: Option<&Entity>,
        dire_ent: Option<&Entity>,
        events: &mut Vec<EventKind>,
    ) {
        if pools.is_empty() {
            return;
        }
        let mut plucks: Vec<LotusPluck> = Vec::new();
        for seat in &self.active_seats {
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, rad_ent),
                Team::Dire => (&self.dire_data, dire_ent),
                Team::Neutral | Team::Demo => continue,
            };
            let Some(td) = td_ent else { continue };
            let Some(cur) = td_paths
                .lotuses_taken
                .get(seat.team_slot)
                .and_then(|p| read_u32(td, p.as_ref()))
            else {
                continue;
            };
            let prev = self
                .prev_lotuses_taken
                .insert(seat.slot, cur)
                .unwrap_or(cur);
            if cur > prev {
                let primary_eid = self.hero_entity_id.get(&seat.slot).copied();
                let candidates: Vec<(EntityId, Vec2)> = units
                    .iter()
                    .filter(|u| {
                        u.kind == UnitKind::Hero
                            && !u.is_illusion
                            && (u.owner == Some(seat.slot) || Some(u.id) == primary_eid)
                    })
                    .map(|u| (u.id, u.pos))
                    .collect();
                plucks.push(LotusPluck {
                    fallback: primary_eid,
                    candidates,
                    delta: cur - prev,
                });
            }
        }
        advance_lotus_pools_with_candidates(
            dotaoss_tick,
            schedule,
            &mut self.lotus_stock,
            pools,
            units,
            &plucks,
            events,
        );
    }

    // The snapshot before the order is the last unambiguous mark. Source 2 can send the
    // item delta and its order in either order within the next packet.
    fn refresh_bag_sale_marks(
        &mut self,
        entities: &Entities,
        units: &[UnitView],
        unit_indices: &FxHashMap<u32, (EntityId, (f64, f64), usize)>,
    ) {
        self.bag_sale_marks.clear();
        #[expect(
            clippy::iter_over_hash_type,
            reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
        )]
        for (&(actor_index, item_index), &(slot, _)) in &self.unit_item_entity_map {
            if usize::from(slot.index()) >= dotaoss_core::BAG_SLOTS {
                continue;
            }
            let Some((_, _, unit_index)) = unit_indices.get(&actor_index) else {
                continue;
            };
            let unit = &units[*unit_index];
            let Some(item) = unit.items.get(usize::from(slot.index())).copied().flatten() else {
                continue;
            };
            let Some(marked) = item.selling() else {
                continue;
            };
            if item.rune.is_some()
                || unit.effects.iter().any(|effect| {
                    matches!(
                        effect.id,
                        EffectId::ILLUSION | EffectId::REFLECTION_ILLUSION
                    )
                })
            {
                continue;
            }
            if let (Some(actor), Some(item_entity)) =
                (entities.get(actor_index), entities.get(item_index))
            {
                self.bag_sale_marks.insert(
                    (actor.handle(), item_entity.handle()),
                    BagSaleMark {
                        slot,
                        owner: item.owner,
                        bound: unit.bound,
                        marked,
                    },
                );
            }
        }
    }

    fn step_scans(
        &mut self,
        clock: u32,
        gr_ent: &Entity,
        entities: &Entities,
        view: &WorldView,
    ) -> Vec<ScanView> {
        let now_secs = crate::fields::tick_to_secs(clock);
        let scan_radius = rules::units(rules::SCAN_RADIUS);
        let spirit_bears: Vec<EntityId> = view
            .units
            .iter()
            .filter(|u| {
                u.kind == UnitKind::CreepHero
                    && entities
                        .get(u.id.index())
                        .and_then(|e| self.layouts.get(&e.class_id()))
                        .is_some_and(|l| l.kind == ClassKind::SpiritBear)
            })
            .map(|u| u.id)
            .collect();
        // Match live Dota / simulator Scan detection: enemy heroes (including illusions and
        // heroes inside Roshan's pit) and enemy Spirit Bear, excluding invulnerable units.
        let enemy_hero_within = |side_team: Team, at: Vec2| -> bool {
            view.units.iter().any(|u| {
                (u.kind == UnitKind::Hero
                    || (u.kind == UnitKind::CreepHero && spirit_bears.contains(&u.id)))
                    && u.team != side_team
                    && u.team != Team::Neutral
                    && (u.statuses.bits & StatusFlags::INVULNERABLE == 0)
                    && u.pos.within(at, scan_radius + u.bound)
            })
        };

        self.advance_scans(clock, enemy_hero_within);
        for (side, radars) in self.active_radars.iter_mut().enumerate() {
            let team = SCAN_TEAMS[side];
            for radar in radars {
                radar.last_sample = enemy_hero_within(team, radar.at);
            }
        }

        let (cur_charges, cur_next_in, mut available_budget) =
            self.read_scan_charge_state(gr_ent, now_secs);
        self.ingest_scan_orders(&mut available_budget, enemy_hero_within);

        let mut out = Vec::with_capacity(SCAN_TEAMS.len());
        for side_idx in 0..SCAN_TEAMS.len() {
            let charges = cur_charges[side_idx];
            self.prev_scan_charges[side_idx] = Some(charges);
            let mut radars: Vec<RadarView> = self.active_radars[side_idx]
                .iter()
                .map(|radar| RadarView {
                    at: radar.at,
                    ticks_left: Ticks::new(radar.ticks_left),
                    found: radar.found,
                })
                .collect();
            radars.sort_by_key(|radar| radar.ticks_left);
            out.push(ScanView {
                team: SCAN_TEAMS[side_idx],
                charges,
                next_charge_in: cur_next_in[side_idx].map(Ticks::new),
                radars,
            });
        }
        out
    }

    /// Reads current Scan charges, next-charge countdowns, and per-tick order budget per side.
    fn read_scan_charge_state(
        &self,
        gr_ent: &Entity,
        now_secs: f32,
    ) -> ([u8; 2], [Option<u32>; 2], [u8; 2]) {
        let mut cur_charges = [0u8; 2];
        let mut cur_next_in = [None; 2];
        let mut available_budget = [0u8; 2];
        for side_idx in 0..2 {
            let (ch_path, cd_path) = if side_idx == 0 {
                (
                    self.gamerules.good_radar_charges.as_ref(),
                    self.gamerules.good_radar_cd.as_ref(),
                )
            } else {
                (
                    self.gamerules.bad_radar_charges.as_ref(),
                    self.gamerules.bad_radar_cd.as_ref(),
                )
            };
            let charges = read_i32(gr_ent, ch_path)
                .unwrap_or(0)
                .clamp(0, i32::from(rules::SCAN_MAX_CHARGES)) as u8;
            let next_charge_in = if charges < rules::SCAN_MAX_CHARGES {
                read_f32(gr_ent, cd_path)
                    .map(|t| deadline_to_ticks_left(t, now_secs))
                    .filter(|&left| left > 0)
            } else {
                None
            };
            cur_charges[side_idx] = charges;
            cur_next_in[side_idx] = next_charge_in;
            available_budget[side_idx] = match self.prev_scan_charges[side_idx] {
                Some(prev) if prev > charges => prev - charges,
                _ => charges,
            };
        }
        (cur_charges, cur_next_in, available_budget)
    }

    /// Ingests newly issued `RADAR` (Scan) orders on this tick, consuming one charge of the
    /// side's remaining tick budget per accepted radar so duplicate orders cannot spawn extra
    /// radars from a single Scan charge.
    fn ingest_scan_orders(
        &mut self,
        available_budget: &mut [u8; 2],
        enemy_hero_within: impl Fn(Team, Vec2) -> bool,
    ) {
        for (slot, at) in self.orders.drain_scans() {
            let Some(team) = self
                .active_seats
                .iter()
                .find(|s| s.slot == slot)
                .map(|s| s.team)
            else {
                continue;
            };
            let Some(side_idx) = dotaoss_core::side_index(team) else {
                continue;
            };
            if available_budget[side_idx] == 0 {
                continue;
            }
            let radars = &mut self.active_radars[side_idx];
            if radars.len() < MAX_SCAN_RADARS {
                available_budget[side_idx] -= 1;
                let found = enemy_hero_within(team, at);
                radars.push(ActiveRadar {
                    at,
                    ticks_left: rules::SCAN_DURATION_TICKS,
                    next_look: rules::SCAN_LOOK_TICKS,
                    found,
                    last_sample: found,
                });
            }
        }
    }

    fn advance_scans(&mut self, clock: u32, sees_enemy: impl Fn(Team, Vec2) -> bool) -> [bool; 2] {
        let previous_clock = self.last_scan_clock.unwrap_or(clock);
        self.last_scan_clock = Some(clock.max(previous_clock));
        let mut remaining = clock.saturating_sub(previous_clock);
        let mut changed_now = [false; 2];

        while remaining > 0 {
            let Some(until_boundary) = self
                .active_radars
                .iter()
                .flatten()
                .map(|radar| radar.ticks_left.min(radar.next_look))
                .min()
            else {
                break;
            };
            let step = until_boundary.min(remaining);
            remaining -= step;
            let mut changed = [false; 2];
            for (side, radars) in self.active_radars.iter_mut().enumerate() {
                radars.retain_mut(|radar| {
                    radar.ticks_left -= step;
                    if radar.ticks_left == 0 {
                        changed[side] = true;
                        return false;
                    }
                    radar.next_look -= step;
                    if radar.next_look == 0 {
                        radar.next_look = rules::SCAN_LOOK_TICKS;
                        // The source only samples state on some game ticks. Between samples,
                        // use the last observed position rather than looking into a future frame.
                        radar.found = if remaining == 0 {
                            sees_enemy(SCAN_TEAMS[side], radar.at)
                        } else {
                            radar.last_sample
                        };
                        changed[side] = true;
                    }
                    true
                });
            }
            if remaining == 0 {
                for side in 0..SCAN_TEAMS.len() {
                    changed_now[side] |= changed[side];
                }
            }
        }
        changed_now
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_unit_seen_by(
        &self,
        ent_idx: u32,
        ent_handle: u32,
        kind: UnitKind,
        class_kind: ClassKind,
        team: Team,
        effects_bits: u32,
        state64: u64,
        mod_truesight_immune: bool,
        banish_nodraw_exempt: bool,
        now_secs: f32,
        rad_ent: Option<&Entity>,
        dire_ent: Option<&Entity>,
        tables: &StringTables,
        handle_to_team: &FxHashMap<u32, Team>,
        alive_reveal_handles: &FxHashSet<u32>,
    ) -> SeenBy {
        if dotaoss_core::kind_def(kind).always_seen {
            return SeenBy {
                radiant: true,
                dire: true,
            };
        }
        let raw_hidden =
            effects_bits & unit_state::EF_NODRAW != 0 || state64 & unit_state::OUT_OF_GAME != 0;
        let hidden = raw_hidden
            && !banish_nodraw_exempt
            && !self.modifiers.for_entity(ent_idx, ent_handle).any(|m| {
                m.holds(now_secs)
                    && self.modifiers.modifier_name(m, tables)
                        == Some("modifier_ringmaster_the_box_buff")
            });
        let invisible = state64 & unit_state::INVISIBLE != 0;
        let truesight_immune = state64 & unit_state::TRUESIGHT_IMMUNE != 0 || mod_truesight_immune;
        let needs_reveal = invisible
            || truesight_immune
            || matches!(class_kind, ClassKind::WardObserver | ClassKind::WardSentry);
        let team_of = |h: u32, requires_alive: bool| {
            if requires_alive && !alive_reveal_handles.contains(&h) {
                return None;
            }
            handle_to_team.get(&h).copied()
        };

        let enemy_sees = |observer: Team, data_paths: &TeamDataPaths, data_ent: Option<&Entity>| {
            if hidden {
                return false;
            }
            let Some(de) = data_ent else {
                return false;
            };
            if !data_paths.is_visible(de, ent_idx) {
                return false;
            }
            if needs_reveal {
                if truesight_immune {
                    return false;
                }
                return self
                    .modifiers
                    .is_revealed_to(ent_idx, ent_handle, observer, now_secs, tables, team_of);
            }
            true
        };

        SeenBy {
            radiant: team == Team::Radiant
                || enemy_sees(Team::Radiant, &self.radiant_data, rad_ent),
            dire: team == Team::Dire || enemy_sees(Team::Dire, &self.dire_data, dire_ent),
        }
    }

    fn record_visibility_stats(
        stats: &mut VisibilityStats,
        kind: UnitKind,
        team: Team,
        seen: SeenBy,
        is_illusion: bool,
    ) {
        if kind == UnitKind::Hero && !is_illusion {
            match team {
                Team::Radiant => {
                    stats.enemy_hero_obs_total += 1;
                    if seen.dire {
                        stats.enemy_hero_obs_visible += 1;
                    } else {
                        stats.enemy_hero_obs_hidden += 1;
                    }
                }
                Team::Dire => {
                    stats.enemy_hero_obs_total += 1;
                    if seen.radiant {
                        stats.enemy_hero_obs_visible += 1;
                    } else {
                        stats.enemy_hero_obs_hidden += 1;
                    }
                }
                Team::Neutral | Team::Demo => {}
            }
        } else if matches!(
            kind,
            UnitKind::Ward | UnitKind::WardSentry | UnitKind::WardCombat
        ) {
            match team {
                Team::Radiant => {
                    stats.enemy_ward_obs_total += 1;
                    if seen.dire {
                        stats.enemy_ward_obs_visible += 1;
                    }
                }
                Team::Dire => {
                    stats.enemy_ward_obs_total += 1;
                    if seen.radiant {
                        stats.enemy_ward_obs_visible += 1;
                    }
                }
                Team::Neutral | Team::Demo => {}
            }
        } else if kind == UnitKind::CreepNeutral {
            stats.neutral_obs_total += 1;
            if seen.radiant {
                stats.neutral_obs_visible_radiant += 1;
            }
            if seen.dire {
                stats.neutral_obs_visible_dire += 1;
            }
        }
    }

    /// The entity that tells which trees stand, and where it tells it.
    fn world_tree_source<'a>(
        &self,
        spectator: Option<&'a Entity>,
        radiant: Option<&'a Entity>,
        dire: Option<&'a Entity>,
    ) -> Option<(&TeamDataPaths, &'a Entity)> {
        spectator
            .filter(|_| !self.spectator_data.world_tree_words.is_empty())
            .map(|entity| (&self.spectator_data, entity))
            .or_else(|| radiant.map(|entity| (&self.radiant_data, entity)))
            .or_else(|| dire.map(|entity| (&self.dire_data, entity)))
    }

    /// Checks the first forest the replay tells, which stands whole, against the map of its build: with other trees every
    /// tree number would name the wrong one.
    fn check_forest(&mut self, entities: &Entities) -> Result<(), ConvertError> {
        if self.forest_checked {
            return Ok(());
        }
        let by_handle = |data: &TeamDataPaths| data.handle.and_then(|h| entities.by_handle(h));
        let Some((paths, entity)) = self.world_tree_source(
            by_handle(&self.spectator_data),
            by_handle(&self.radiant_data),
            by_handle(&self.dire_data),
        ) else {
            return Ok(());
        };
        let words = paths
            .world_tree_words
            .iter()
            .map(|path| path.as_ref().and_then(|p| entity.u64(p)).unwrap_or(0));
        let Some(found) = forest_size(words) else {
            return Ok(());
        };
        let expected = self.map_data.tree_count();
        if found != expected {
            return Err(ConvertError::UnknownForest {
                build: self.stats.build_num,
                found,
                expected,
            });
        }
        self.forest_checked = true;
        Ok(())
    }

    fn read_felled_trees(
        &self,
        spec_ent: Option<&Entity>,
        rad_ent: Option<&Entity>,
        dire_ent: Option<&Entity>,
    ) -> Vec<u32> {
        let Some((paths, ent)) = self.world_tree_source(spec_ent, rad_ent, dire_ent) else {
            return Vec::new();
        };

        let mut felled = Vec::new();
        let total = self.map_data.tree_count();
        for (word_idx, path_opt) in paths.world_tree_words.iter().enumerate() {
            let base = word_idx * 64;
            if base >= total {
                break;
            }
            let Some(word) = path_opt.as_ref().and_then(|p| ent.u64(p)) else {
                continue;
            };
            // In Source 2 `m_bWorldTreeState`: bit = 1 means standing, bit = 0 means felled!
            // Ignore words that are all-zero before trees initialize? On tick 0 before world init,
            // check if at least some trees are standing overall below.
            let mut missing = !word;
            while missing != 0 {
                let bit = missing.trailing_zeros() as usize;
                missing &= missing - 1;
                let trm_id = base + bit;
                if trm_id < total
                    && let Some(dotaoss_idx) = self.map_data.tree_index(trm_id)
                {
                    felled.push(dotaoss_idx);
                }
            }
        }
        // Guard against uninitialized all-zero bitfield before map trees are populated.
        if felled.len() >= total.saturating_sub(10) {
            return Vec::new();
        }
        felled.sort_unstable();
        felled.dedup();
        felled
    }

    fn emit_tree_diffs(&mut self, current_felled: &[u32], events: &mut Vec<EventKind>) {
        if self.prev_felled_trees.is_empty() && current_felled.is_empty() {
            return;
        }
        let trees = &self.map_data.trees;
        let mut i = 0;
        let mut j = 0;
        let prev = &self.prev_felled_trees;
        while i < prev.len() || j < current_felled.len() {
            if events.len() >= MAX_EVENTS_PER_BATCH {
                break;
            }
            match (prev.get(i), current_felled.get(j)) {
                (Some(&p), Some(&c)) if p == c => {
                    i += 1;
                    j += 1;
                }
                (Some(&p), Some(&c)) if p < c => {
                    if let Some(&at) = trees.get(p as usize) {
                        events.push(EventKind::TreeGrew { at });
                    }
                    i += 1;
                }
                (Some(&p), None) => {
                    if let Some(&at) = trees.get(p as usize) {
                        events.push(EventKind::TreeGrew { at });
                    }
                    i += 1;
                }
                (_, Some(&c)) => {
                    if let Some(&at) = trees.get(c as usize) {
                        events.push(EventKind::TreeFelled { at, by: None });
                    }
                    j += 1;
                }
                (None, None) => break,
            }
        }
        self.prev_felled_trees = current_felled.to_vec();
    }

    fn read_glyphs(&self, gr_ent: &Entity, now_secs: f32) -> Vec<GlyphView> {
        let make = |team: Team,
                    cd_path: Option<&FieldPath>,
                    ch_path: Option<&FieldPath>,
                    end_path: Option<&FieldPath>| {
            let recharge_left =
                read_f32(gr_ent, cd_path).map_or(0, |t| deadline_to_ticks_left(t, now_secs));
            let active_for =
                read_f32(gr_ent, end_path).map_or(0, |t| deadline_to_ticks_left(t, now_secs));
            let charges = read_i32(gr_ent, ch_path)
                .unwrap_or(1)
                .clamp(0, i32::from(u8::MAX)) as u8;
            // Match `dotaoss_server::game::components::glyph::Glyph::ready_after`:
            // while at least one charge is held, the next use only waits for the 7-second
            // between-use lockout (`active_for`), NOT the 6-minute second-charge recharge timer
            // (`m_fGoodGlyphCooldown`). When `charges == 0`, it waits for the recharge timer.
            let ready_after = if charges > 0 {
                active_for
            } else {
                active_for.max(recharge_left)
            };
            GlyphView {
                team,
                active_for: Ticks::new(active_for),
                ready_after: Some(Ticks::new(ready_after)),
                charges: Some(charges),
            }
        };
        vec![
            make(
                Team::Radiant,
                self.gamerules.good_glyph_cd.as_ref(),
                self.gamerules.good_glyph_charges.as_ref(),
                self.gamerules.good_glyph_active_end.as_ref(),
            ),
            make(
                Team::Dire,
                self.gamerules.bad_glyph_cd.as_ref(),
                self.gamerules.bad_glyph_charges.as_ref(),
                self.gamerules.bad_glyph_active_end.as_ref(),
            ),
        ]
    }

    fn read_stock(&self, gr_ent: &Entity, now_secs: f32) -> Vec<StockView> {
        let cat = catalogue();
        let mut by_key: BTreeMap<(Team, ItemId), StockView> = BTreeMap::new();
        for i in 0..MAX_STOCK_SLOTS {
            let Some(team) = read_i32(gr_ent, self.gamerules.stock_team[i].as_ref())
                .and_then(team_from_dota)
                .filter(|t| matches!(t, Team::Radiant | Team::Dire))
            else {
                continue;
            };
            let Some(valve_id) = read_ability_id(gr_ent, self.gamerules.stock_item_id[i].as_ref())
            else {
                continue;
            };
            let Some(item) = cat.item_by_valve_id(valve_id) else {
                continue;
            };
            let left = read_i32(gr_ent, self.gamerules.stock_count[i].as_ref())
                .unwrap_or(0)
                .clamp(0, i32::from(u8::MAX)) as u8;
            let max = read_i32(gr_ent, self.gamerules.stock_max[i].as_ref())
                .unwrap_or(i32::from(left))
                .clamp(i32::from(left), i32::from(u8::MAX)) as u8;
            let restock_left = if left < max {
                read_f32(gr_ent, self.gamerules.stock_time[i].as_ref())
                    .map_or(0, |t| deadline_to_ticks_left(t, now_secs))
            } else {
                0
            };
            by_key.insert(
                (team, item),
                StockView {
                    team,
                    item,
                    left,
                    restock_left: Ticks::new(restock_left),
                },
            );
        }
        by_key.into_values().collect()
    }

    fn read_lotus_count(
        kit_cache: &mut KitFieldCache,
        pool_ent: &Entity,
        item_paths: &[Option<FieldPath>],
        entities: &Entities,
    ) -> u8 {
        let mut count = 0u8;
        for p in item_paths.iter().take(6) {
            let Some(path) = p.as_ref() else { continue };
            let Some(h) = pool_ent.handle_at(path).filter(|h| h.is_valid()) else {
                continue;
            };
            let Some(it) = entities.by_handle(h) else {
                continue;
            };
            let ip = kit_cache.item_paths(entities, it.class_id());
            let c = read_i32(it, ip.current_charges.as_ref())
                .unwrap_or(1)
                .clamp(0, i32::from(u8::MAX)) as u8;
            count = count.saturating_add(c);
        }
        count
    }

    /// Reads Dota 7.42a `DataTeamPlayer_t` Madstone and Neutral Crafting choices from
    /// `CDOTA_DataRadiant` / `CDOTA_DataDire`, returning each seat's `NeutralOfferView`
    /// and synthesizing `Order::CraftNeutral` whenever `m_vecTimesCrafted[t]` increments.
    fn step_neutral_crafting(
        &mut self,
        dotaoss_tick: u32,
        schedule: rules::Schedule,
        rad_ent: Option<&Entity>,
        dire_ent: Option<&Entity>,
        seat_current_neutral: &FxHashMap<SlotId, NeutralEquipmentView>,
    ) -> FxHashMap<SlotId, NeutralOfferView> {
        let cat = catalogue();
        let game_secs = dotaoss_core::neutral_game_seconds(dotaoss_tick, schedule);
        let seats = self.active_seats.clone();
        let mut offers = FxHashMap::default();
        for seat in seats {
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, rad_ent),
                Team::Dire => (&self.dire_data, dire_ent),
                Team::Neutral | Team::Demo => continue,
            };
            let Some(td) = td_ent else {
                continue;
            };
            let ts = seat.team_slot;
            if ts >= td_paths.times_crafted.len() {
                continue;
            }
            let madstone = read_i32(td, td_paths.current_madstone[ts].as_ref())
                .unwrap_or(0)
                .clamp(0, i32::from(u16::MAX)) as u16;
            let mut times_crafted = [0u16; 4];
            for (t, dst) in times_crafted.iter_mut().enumerate() {
                *dst = read_i32(td, td_paths.times_crafted[ts][t].as_ref())
                    .unwrap_or(0)
                    .clamp(0, i32::from(u16::MAX)) as u16;
            }

            let read_tier_offers = |tier_idx: usize| -> (Vec<ItemId>, Vec<NeutralEnchantmentView>) {
                let base = tier_idx * 9;
                let mut artifacts = Vec::new();
                let mut enchantments = Vec::new();
                for offset in 0..9usize {
                    let k = base + offset;
                    if artifacts.len() < MAX_NEUTRAL_ARTIFACTS
                        && let Some(p) = td_paths.trinket_choices[ts].get(k)
                        && let Some(vid) = read_ability_id(td, p.as_ref())
                        && let Some(item) = cat.item_by_valve_id(vid)
                    {
                        artifacts.push(item);
                    }
                    if enchantments.len() < MAX_NEUTRAL_ENCHANTMENTS
                        && let Some(p) = td_paths.enhancement_choices[ts].get(k)
                        && let Some(vid) = read_ability_id(td, p.as_ref())
                        && let Some(item) = cat.item_by_valve_id(vid)
                    {
                        let level = neutral_enchantment_level(tier_idx, item);
                        enchantments.push(NeutralEnchantmentView { item, level });
                    }
                }
                (artifacts, enchantments)
            };

            // Synthesize `Order::CraftNeutral` whenever any tier's craft counter increments.
            let prev_crafts = self
                .prev_neutral_crafts
                .insert(seat.slot, times_crafted)
                .unwrap_or([0; 4]);
            for tier_idx in 0..4usize {
                if times_crafted[tier_idx] > prev_crafts[tier_idx] {
                    let prev_offer = self.prev_neutral_crafting.get(&seat.slot);
                    let (tier_artifacts, tier_enchs) = if let Some(po) = prev_offer
                        && po.offer_tier == Some((tier_idx + 1) as u8)
                        && !po.artifacts.is_empty()
                    {
                        (po.artifacts.clone(), po.enchantments.clone())
                    } else {
                        read_tier_offers(tier_idx)
                    };
                    let equipped = seat_current_neutral.get(&seat.slot).copied();
                    let artifact_idx = equipped
                        .and_then(|eq| {
                            let art = eq.artifact?;
                            tier_artifacts.iter().position(|&a| a == art)
                        })
                        .or_else(|| {
                            read_i32(td, td_paths.selected_trinkets[ts][tier_idx].as_ref())
                                .and_then(|i| usize::try_from(i).ok())
                                .filter(|&i| i < tier_artifacts.len())
                        })
                        .unwrap_or(0)
                        .min(u8::MAX as usize) as u8;
                    let enchantment_idx = equipped
                        .and_then(|eq| {
                            let ench = eq.enchantment?.item;
                            tier_enchs.iter().position(|e| e.item == ench)
                        })
                        .or_else(|| {
                            read_i32(td, td_paths.selected_enhancements[ts][tier_idx].as_ref())
                                .and_then(|i| usize::try_from(i).ok())
                                .filter(|&i| i < tier_enchs.len())
                        })
                        .unwrap_or(0)
                        .min(u8::MAX as usize) as u8;
                    if let (Some(artifact), Some(enchantment)) = (
                        dotaoss_proto::ArtifactIndex::new(artifact_idx),
                        dotaoss_proto::EnchantmentIndex::new(enchantment_idx),
                    ) {
                        self.orders.push_synthetic(
                            seat.slot,
                            Order::CraftNeutral {
                                artifact,
                                enchantment,
                            },
                        );
                    }
                }
            }

            let crafted_tier = (0..4usize)
                .rev()
                .find(|&t| times_crafted[t] > 0)
                .map_or(0u8, |t| (t + 1) as u8);
            let recrafts = times_crafted[3].saturating_sub(1);
            let madstone_cap = dotaoss_core::madstone_cap(crafted_tier, game_secs);
            let next_tier = dotaoss_core::next_neutral_tier(crafted_tier);
            let craft_cost = dotaoss_core::neutral_craft_cost(crafted_tier, recrafts);
            let (raw_artifacts, raw_enchs) = next_tier.map_or_else(
                || (Vec::new(), Vec::new()),
                |t| read_tier_offers(usize::from(t.saturating_sub(1))),
            );
            let has_offer = !raw_artifacts.is_empty() && !raw_enchs.is_empty();
            let offer_tier = has_offer.then_some(next_tier).flatten();
            // Dota fills every tier's choices when pregame starts; a DotaOSS client is told the
            // options of an offer only while it can craft one.
            let told_options =
                dotaoss_core::neutral_offer_open(game_secs, madstone, crafted_tier, recrafts);
            let view = NeutralOfferView {
                tier: offer_tier.unwrap_or(crafted_tier.max(1)),
                madstone,
                madstone_cap,
                crafted_tier,
                recrafts,
                offer_tier,
                craft_cost: offer_tier.and(craft_cost),
                artifacts: if offer_tier.is_some() && told_options {
                    raw_artifacts
                } else {
                    Vec::new()
                },
                enchantments: if offer_tier.is_some() && told_options {
                    raw_enchs
                } else {
                    Vec::new()
                },
                selected_artifact: None,
                selected_enchantment: None,
            };

            let prev_view = self.prev_neutral_crafting.get(&seat.slot);
            let meaningful =
                madstone > 0 || crafted_tier > 0 || offer_tier.is_some() || prev_view.is_some();
            if meaningful {
                self.prev_neutral_crafting.insert(seat.slot, view.clone());
                offers.insert(seat.slot, view);
            }
        }
        offers
    }
}

/// Whether `ent` has entered the match: anything but an unowned creep always has; a pooled
/// creep enters once Source first draws it. Records the live unowned creeps in `live_creeps`.
fn has_spawned(
    ent: &Entity,
    layout: &UnitClassLayout,
    drawn_creeps: &mut FxHashSet<u32>,
    live_creeps: &mut FxHashSet<u32>,
) -> bool {
    if !matches!(
        layout.kind,
        ClassKind::LaneCreep | ClassKind::SiegeCreep | ClassKind::NeutralCreep
    ) || layout
        .owner_entity
        .as_ref()
        .and_then(|path| ent.handle_at(path))
        .is_some_and(|owner| owner.is_valid())
    {
        return true;
    }
    let handle = ent.handle().raw();
    live_creeps.insert(handle);
    if read_u32(ent, layout.effects.as_ref()).unwrap_or(0) & unit_state::EF_NODRAW == 0 {
        drawn_creeps.insert(handle);
    }
    drawn_creeps.contains(&handle)
}

fn neutral_enchantment_level(tier_idx: usize, item: ItemId) -> u8 {
    let Some(tier) = dotaoss_core::NEUTRAL_CRAFTING.tiers.get(tier_idx) else {
        return 1;
    };
    let pools = [
        tier.enchantments.global,
        tier.enchantments.strength,
        tier.enchantments.agility,
        tier.enchantments.intelligence,
        tier.enchantments.universal,
    ];
    for pool in pools {
        if let Some(entry) = pool.iter().find(|e| e.item == item) {
            return entry.level;
        }
    }
    1
}

#[inline]
pub(crate) fn dist_sq_vec2(a: Vec2, b: Vec2) -> u128 {
    let dx = (i128::from(a.x.raw) - i128::from(b.x.raw)).unsigned_abs();
    let dy = (i128::from(a.y.raw) - i128::from(b.y.raw)).unsigned_abs();
    dx * dx + dy * dy
}

fn nearest_rune_spot_kind(map: &dotaoss_core::MapDef, pos: Vec2) -> dotaoss_core::RuneSpotKind {
    map.rune_spots
        .iter()
        .min_by_key(|spot| dist_sq_vec2(spot.at, pos))
        .map_or(dotaoss_core::RuneSpotKind::River, |spot| spot.kind)
}

fn find_bottled_rune(
    items: &[Option<dotaoss_proto::ItemView>],
    stash: &[Option<dotaoss_proto::ItemView>],
) -> Option<RuneKind> {
    items
        .iter()
        .chain(stash)
        .flatten()
        .find_map(|item| (item.id == ItemId::BOTTLE).then_some(item.rune).flatten())
}

/// What the Lotus Pools hold, counted from what they grow and what is plucked: a pool's entity
/// does not say.
struct LotusStock {
    growth_cycles: u32,
    tier: dotaoss_proto::LotusTier,
    held: FxHashMap<EntityId, u8>,
}

impl Default for LotusStock {
    fn default() -> Self {
        Self {
            growth_cycles: 0,
            tier: dotaoss_proto::LotusTier::Healing,
            held: FxHashMap::default(),
        }
    }
}

fn read_base_ability_at(
    entities: &Entities,
    tables: &StringTables,
    hero: &Entity,
    place: usize,
) -> Option<AbilityId> {
    let path = entities
        .path(hero.class_id(), &format!("m_vecAbilities.{place:04}"))
        .ok()?;
    let ability = entities.by_handle(hero.handle_at(&path)?)?;
    let name = entities
        .path(ability.class_id(), "m_pEntity.m_nameStringTableIndex")
        .ok();
    let id = catalogue().ability_by_key(entity_name(ability, name.as_ref(), tables)?)?;
    Some(crate::kit::hidden_sub_ability_parent(id).unwrap_or(id))
}

fn dedup_combat_log_teleports(events: &mut Vec<EventKind>, before_combat_log: usize) {
    if before_combat_log == 0 || before_combat_log >= events.len() {
        return;
    }
    let mut diff_by_slot: [VecDeque<usize>; dotaoss_proto::limits::MAX_SEATS] =
        std::array::from_fn(|_| VecDeque::new());
    for (idx, event) in events[..before_combat_log].iter().enumerate() {
        if let EventKind::Teleported { slot, .. } = *event
            && let Some(queue) = diff_by_slot.get_mut(usize::from(slot.index()))
        {
            queue.push_back(idx);
        }
    }
    let mut keep = vec![true; events.len()];
    for idx in before_combat_log..events.len() {
        let EventKind::Teleported { slot, landed: true } = events[idx] else {
            continue;
        };
        if let Some(prev_idx) = diff_by_slot
            .get_mut(usize::from(slot.index()))
            .and_then(VecDeque::pop_front)
        {
            if let EventKind::Teleported { landed, .. } = &mut events[prev_idx] {
                *landed = true;
            }
            keep[idx] = false;
        }
    }
    let mut idx = 0usize;
    events.retain(|_| {
        let keep_event = keep[idx];
        idx += 1;
        keep_event
    });
}

struct LotusPluck {
    fallback: Option<EntityId>,
    candidates: Vec<(EntityId, Vec2)>,
    delta: u32,
}

#[allow(
    clippy::too_many_arguments,
    reason = "lotus pool progression needs tick, schedule, persistent stock, pools, units, plucks, and event sink"
)]
fn advance_lotus_pools_with_candidates(
    dotaoss_tick: u32,
    schedule: rules::Schedule,
    stock: &mut LotusStock,
    pools: &mut [PoolView],
    units: &[UnitView],
    plucks: &[LotusPluck],
    events: &mut Vec<EventKind>,
) {
    let LotusStock {
        growth_cycles: prev_growth_cycles,
        tier: held_tier,
        held: pool_counts,
    } = stock;
    let tier = dotaoss_core::grown_at(dotaoss_tick, schedule);
    #[expect(
        clippy::iter_over_hash_type,
        reason = "existing FxHashMap iteration; tracked for BTreeMap replacement"
    )]
    for held in pool_counts.values_mut() {
        *held = dotaoss_core::disclosure::advance_lotuses(*held, *held_tier, tier, 0);
    }
    *held_tier = tier;
    let first = schedule.horn + dotaoss_core::POOL_GROWTH.first;
    let growths = if dotaoss_tick < first {
        0
    } else {
        1 + (dotaoss_tick - first) / dotaoss_core::POOL_GROWTH.period
    };
    for pool in pools.iter() {
        let entry = pool_counts.entry(pool.id).or_insert(pool.lotuses);
        if pool.lotuses > *entry {
            *entry = pool.lotuses.min(dotaoss_core::POOL_MAX_LOTUSES);
        }
    }
    if growths > *prev_growth_cycles {
        let cycles =
            (growths - *prev_growth_cycles).min(u32::from(dotaoss_core::POOL_MAX_LOTUSES)) as u8;
        *prev_growth_cycles = growths;
        for pool in pools.iter() {
            let entry = pool_counts.entry(pool.id).or_insert(0);
            let added = dotaoss_core::POOL_MAX_LOTUSES
                .saturating_sub(*entry)
                .min(cycles);
            *entry = entry.saturating_add(added);
        }
    }
    for LotusPluck {
        fallback: fallback_eid,
        candidates,
        delta,
    } in plucks
    {
        let counts_ref: &FxHashMap<EntityId, u8> = pool_counts;
        let (target_pool, plucker_eid) = if !candidates.is_empty() {
            candidates
                .iter()
                .flat_map(|&(cand_eid, cand_pos)| {
                    pools.iter().filter_map(move |p| {
                        let ppos = units
                            .binary_search_by_key(&p.id, |u| u.id)
                            .ok()
                            .map(|i| units[i].pos)?;
                        let dist = dist_sq_vec2(cand_pos, ppos);
                        let empty_penalty = if counts_ref.get(&p.id).copied().unwrap_or(0) == 0 {
                            1u8
                        } else {
                            0u8
                        };
                        // `dist_sq_vec2` returns Q32.32 (`world_units^2 << 32`).
                        Some((
                            (p.id, Some(cand_eid)),
                            (dist > ((1600u128 * 1600) << 32), empty_penalty, dist),
                        ))
                    })
                })
                .min_by_key(|&(_, key)| key)
                .map_or((None, *fallback_eid), |((pid, eid), _)| (Some(pid), eid))
        } else {
            let pid = pools
                .iter()
                .max_by_key(|p| counts_ref.get(&p.id).copied().unwrap_or(0))
                .map(|p| p.id);
            (pid, *fallback_eid)
        };
        if let Some(pid) = target_pool {
            let entry = pool_counts.entry(pid).or_insert(0);
            let count = (*delta).min(u32::from(dotaoss_core::POOL_MAX_LOTUSES)) as u8;
            *entry = entry.saturating_sub(count);
            for _ in 0..count {
                if events.len() < MAX_EVENTS_PER_BATCH {
                    events.push(EventKind::LotusPlucked {
                        pool: pid,
                        unit: plucker_eid,
                        tier,
                    });
                }
            }
        }
    }
    for pool in pools.iter_mut() {
        pool.lotuses = pool_counts.get(&pool.id).copied().unwrap_or(0);
    }
}

#[cfg(test)]
fn advance_lotus_pools(
    dotaoss_tick: u32,
    schedule: rules::Schedule,
    stock: &mut LotusStock,
    pools: &mut [PoolView],
    units: &[UnitView],
    plucks: &[(SlotId, Option<EntityId>, Option<Vec2>, u32)],
    events: &mut Vec<EventKind>,
) {
    let adapted: Vec<LotusPluck> = plucks
        .iter()
        .map(|&(_slot, eid, pos, delta)| LotusPluck {
            fallback: eid,
            candidates: eid.zip(pos).into_iter().collect(),
            delta,
        })
        .collect();
    advance_lotus_pools_with_candidates(
        dotaoss_tick,
        schedule,
        stock,
        pools,
        units,
        &adapted,
        events,
    );
}

fn observe_hero_level(
    levels: &mut FxHashMap<SlotId, u8>,
    slot: SlotId,
    unit: EntityId,
    level: u8,
    standing: bool,
    events: &mut Vec<EventKind>,
) {
    if level == 0 {
        return;
    }
    let previous = levels.entry(slot).or_insert(level);
    let prev = *previous;
    if level > prev {
        *previous = level;
        if standing {
            for lv in (prev + 1).max(2)..=level {
                if events.len() >= MAX_EVENTS_PER_BATCH {
                    break;
                }
                events.push(EventKind::LevelUp { unit, level: lv });
            }
        }
    }
}

fn advancing_record_tick(nominal: u32, previous: Option<u32>, forced: bool) -> Option<u32> {
    match previous {
        Some(tick) if nominal <= tick => forced.then(|| tick.saturating_add(1)),
        _ => Some(nominal),
    }
}

fn replay_entity_id(
    handle: Handle,
    serials: &[Option<u32>],
    generations: &[u32],
) -> Option<EntityId> {
    let index = handle.index() as usize;
    let serial = serials.get(index).copied().flatten()?;
    (serial == handle.serial()).then(|| EntityId::new(handle.index(), generations[index]))
}

fn projectile_body_position(
    entities: &Entities,
    layouts: &FxHashMap<u32, UnitClassLayout>,
    handle: Handle,
) -> Option<((f64, f64), Team)> {
    let entity = entities
        .by_handle(handle)
        .filter(|entity| entity.is_active())?;
    // The layout of a class that makes no unit, as Bedlam's wisp's, holds no place.
    let layout = layouts
        .get(&entity.class_id())
        .filter(|layout| layout.kind != ClassKind::Ignore);
    let (pos, team) = if let Some(layout) = layout {
        (
            layout.pos.read_source2(entities, entity)?,
            read_i32(entity, layout.team.as_ref()),
        )
    } else {
        let pos = PosPaths::resolve(entities, entity.class_id()).read_source2(entities, entity)?;
        let team_path = entities.path(entity.class_id(), "m_iTeamNum").ok();
        (pos, read_i32(entity, team_path.as_ref()))
    };
    Some((pos, team.and_then(team_from_dota).unwrap_or(Team::Neutral)))
}

/// The game time the pregame opens at.
#[allow(
    clippy::float_arithmetic,
    reason = "Source 2 GameTime_t stamps are binary32"
)]
fn pregame_opening(horn_time: f32, pregame_ticks: u32) -> f32 {
    horn_time - pregame_ticks as f32 / rules::TICKS_PER_SECOND as f32
}

/// Whose book an ability is in: `likely`'s, or else that of another unit.
fn holder_of(
    entities: &Entities,
    layouts: &FxHashMap<u32, UnitClassLayout>,
    ability: Handle,
    likely: Handle,
) -> Option<Handle> {
    let holds = |unit: &&Entity| {
        let layout = layouts.get(&unit.class_id());
        let mut book = layout
            .into_iter()
            .flat_map(|layout| layout.ability_places(unit));
        book.any(|path| {
            path.as_ref()
                .is_some_and(|path| unit.handle_at(path) == Some(ability))
        })
    };
    let likely = entities.by_handle(likely).filter(holds);
    let holder = likely.or_else(|| {
        let mut standing = entities.iter().filter(|unit| unit.is_active());
        standing.find(holds)
    });
    holder.map(Entity::handle)
}

fn projectile_launch_hint<'a>(
    orders: &'a OrderDecoder,
    entities: &'a Entities,
    serials: &'a [Option<u32>],
    generations: &'a [u32],
) -> impl Fn(Handle, bool, Option<Handle>) -> Option<Inflictor> + 'a {
    let identify = move |handle: Handle| {
        let idx = handle.index();
        let generation = *generations.get(idx as usize)?;
        (serials.get(idx as usize).copied().flatten()? == handle.serial()
            && entities.by_handle(handle).is_some_and(Entity::is_active))
        .then_some(EntityId::new(idx, generation))
    };
    move |source, linear, target| {
        let aim = if linear {
            ProjectileAim::Linear
        } else if let Some(target) = target {
            ProjectileAim::Tracking(identify(target)?)
        } else {
            ProjectileAim::Ground
        };
        orders.recent_inflictor(identify(source)?, aim)
    }
}

fn point_seen_by_geom(
    pos: Vec2,
    tier: u8,
    pits: &[dotaoss_core::PitZone],
    vision_sources: &[Vec<PointSight>; 2],
    sight_block: &SightBlock,
) -> SeenBy {
    let seen_team = |side: usize| -> bool {
        vision_sources[side]
            .iter()
            .any(|eye| eye.sees(pos, tier, pits, sight_block))
    };
    SeenBy {
        radiant: seen_team(0),
        dire: seen_team(1),
    }
}

/// Health or mana a second as Dota networks it: in steps that miss zero, so that what mends nothing
/// is told as mending a hundredth less.
fn regeneration(per_second: f32) -> Fixed {
    const HALF_A_STEP: f32 = 0.0125;
    if per_second.abs() < HALF_A_STEP {
        Fixed::ZERO
    } else {
        f32_to_fixed(per_second)
    }
}

fn default_vision(kind: ClassKind, night: bool) -> i32 {
    match kind {
        ClassKind::Hero(_) => {
            if night {
                800
            } else {
                1800
            }
        }
        ClassKind::WardObserver => 1600,
        ClassKind::WardSentry => 150,
        ClassKind::Tower => {
            if night {
                800
            } else {
                1900
            }
        }
        ClassKind::Ancient => 2600,
        ClassKind::Fountain => 1800,
        ClassKind::Barracks | ClassKind::Filler => 900,
        ClassKind::LaneCreep | ClassKind::SiegeCreep => 750,
        ClassKind::Courier => 350,
        ClassKind::Outpost => 1400,
        ClassKind::Watcher => {
            if night {
                dotaoss_core::WATCHER_NIGHT_VISION
            } else {
                dotaoss_core::WATCHER_DAY_VISION
            }
        }
        _ => 600,
    }
}

fn default_true_sight(kind: ClassKind) -> i32 {
    match kind {
        ClassKind::WardSentry => 1050,
        ClassKind::Tower => 700,
        ClassKind::Fountain => 1200,
        ClassKind::Ancient => 900,
        ClassKind::Outpost => 700,
        _ => 0,
    }
}

fn unit_caster_facts(
    unit: &UnitView,
    talents: &[dotaoss_proto::TalentView],
) -> Option<crate::derived_stats::CasterFacts> {
    let hero = unit.hero?;
    let learned = unit
        .owner
        .and_then(|slot| talents.iter().find(|t| t.slot == slot).map(|t| t.learned))
        .unwrap_or_default();
    Some(crate::derived_stats::CasterFacts {
        hero,
        talents: learned,
        level: unit.level,
        scepter: unit.upgrades.scepter,
        shard: unit.upgrades.shard,
    })
}

fn active_aoe_bonus(unit: &UnitView, players: &[dotaoss_proto::PlayerView]) -> i32 {
    let items = unit
        .items
        .iter()
        .take(dotaoss_core::rules::INVENTORY_SLOTS)
        .flatten()
        .filter(|item| {
            item.mute_left().is_zero()
                && !dotaoss_core::item_muted_by_owner(
                    item.id,
                    item.owner,
                    unit.owner,
                    Some(unit.team),
                    |owner| players.iter().find(|p| p.slot == owner).map(|p| p.team),
                )
        })
        .map(|item| item.id)
        .chain(unit.neutral.iter().flat_map(|neutral| {
            neutral
                .artifact
                .into_iter()
                .chain(neutral.enchantment.map(|enc| enc.item))
        }));
    dotaoss_core::item_aoe_units(items)
}

fn effect_grants_invulnerable(id: EffectId) -> bool {
    matches!(
        id,
        EffectId::CYCLONE | EffectId::INVOKER_TORNADO | EffectId::STORM_CYCLONE
    ) || dotaoss_core::effect_def(id).is_some_and(|def| {
        def.states
            .at(dotaoss_core::Phase::Held)
            .contains(dotaoss_core::State::INVULNERABLE)
    })
}

fn effect_grants_invisible(id: EffectId) -> bool {
    matches!(
        id,
        EffectId::RUNE_INVISIBILITY
            | EffectId::SHADOW_BLADE_INVIS
            | EffectId::SILVER_EDGE_INVIS
            | EffectId::SHADOW_AMULET_FADE
            | EffectId::GLIMMER_CAPE_FADE
            | EffectId::WEAVER_SHUKUCHI
            | EffectId::CLINKZ_WIND_WALK
            | EffectId::BOUNTY_HUNTER_WIND_WALK
            | EffectId::MOONLIGHT_SHADOW
            | EffectId::WIND_WALK
            | EffectId::NATURES_GUISE
    ) || dotaoss_core::effect_def(id).is_some_and(|def| {
        def.states
            .at(dotaoss_core::Phase::Held)
            .contains(dotaoss_core::State::INVISIBLE)
    })
}

/// Builds `StatusFlags` bits from Source 2 `m_nUnitState64`, modifier flags, projected effects,
/// derived slow state, and active cast/channel state.
fn compute_unit_status_bits(
    state64: u64,
    mod_flags: crate::modifiers::UnitModifierFlags,
    effects: &[dotaoss_proto::EffectView],
    derived_slowed: bool,
    has_cast: bool,
    has_channel: bool,
) -> u32 {
    let mut status_bits = 0;
    for (source, flag) in [
        (
            unit_state::MUTED | unit_state::HEXED | unit_state::FEARED,
            StatusFlags::MUTED,
        ),
        (unit_state::HEXED, StatusFlags::HEXED),
        (unit_state::PASSIVES_DISABLED, StatusFlags::BROKEN),
        (unit_state::TAUNTED, StatusFlags::TAUNTED),
        (unit_state::TETHERED, StatusFlags::LEASHED),
        (unit_state::DEBUFF_IMMUNE, StatusFlags::DEBUFF_IMMUNE),
        (unit_state::NO_UNIT_COLLISION, StatusFlags::PHASED),
        (
            unit_state::FLYING | unit_state::FLYING_FOR_PATHING,
            StatusFlags::FLYING_MOVEMENT,
        ),
        (
            unit_state::FLYING | unit_state::FORCED_FLYING_VISION,
            StatusFlags::FLYING_VISION,
        ),
        (
            unit_state::UNTARGETABLE | unit_state::UNTARGETABLE_ENEMY,
            StatusFlags::UNTARGETABLE,
        ),
        (unit_state::OUT_OF_GAME, StatusFlags::OUT_OF_GAME),
        (unit_state::TRUESIGHT_IMMUNE, StatusFlags::TRUESIGHT_IMMUNE),
    ] {
        if state64 & source != 0 {
            status_bits |= flag;
        }
    }
    if state64 & unit_state::STUNNED != 0 {
        status_bits |= StatusFlags::STUNNED;
    }
    if state64 & (unit_state::SILENCED | unit_state::HEXED | unit_state::FEARED) != 0 {
        status_bits |= StatusFlags::SILENCED;
    }
    if state64 & unit_state::ROOTED != 0 {
        status_bits |= StatusFlags::ROOTED;
    }
    // Source 2 sets `ATTACK_IMMUNE` for many non-ethereal states (PA Blur, Shadow Realm,
    // Guardian Angel, Cold Embrace, Watchers, Outposts, Fountain Spawn Invulnerability).
    // Only set `StatusFlags::ETHEREAL` when an ethereal modifier is active alongside
    // `ATTACK_IMMUNE`. Classic ghost/decrepify forms also disarm unless the wearer can attack
    // while ethereal (Muerta Pierce the Veil); other `State::ETHEREAL` effects such as Centaur
    // Cart, Riki Tricks of the Trade, and Meepo Dig defer to Source 2's own disarm bit.
    let has_disarming_ethereal = mod_flags.is_ethereal
        || effects.iter().any(|e| {
            matches!(
                e.id,
                EffectId::GHOST_FORM
                    | EffectId::ETHEREAL_BLADE_ETHEREAL
                    | EffectId::CRELLAS_CROZIER_ACTIVE
                    | EffectId::NECROPHOS_GHOST_SHROUD
                    | EffectId::PUGNA_DECREPIFY
                    | EffectId::NECROPHOS_DEATH_SEEKER_HIDE
            )
        });
    let has_ethereal_effect = has_disarming_ethereal
        || effects.iter().any(|e| {
            e.id != EffectId::FOUNTAIN_INVULNERABLE
                && (matches!(
                    e.id,
                    EffectId::PIERCE_THE_VEIL | EffectId::SPECTRAL_SLUG_ETHEREAL
                ) || dotaoss_core::effect_def(e.id).is_some_and(|def| {
                    def.states
                        .at(dotaoss_core::Phase::Held)
                        .contains(dotaoss_core::State::ETHEREAL)
                }))
        });
    let is_ethereal = state64 & unit_state::ATTACK_IMMUNE != 0 && has_ethereal_effect;
    if is_ethereal {
        status_bits |= StatusFlags::ETHEREAL;
    }
    // Muerta's Pierce the Veil (and Spectral Slug ethereal form) keeps the unit ethereal while
    // still allowing attacks (matching `dotaoss_server::World::disarmed`).
    let attack_immune_can_attack = effects.iter().any(|e| {
        matches!(
            e.id,
            EffectId::PIERCE_THE_VEIL | EffectId::SPECTRAL_SLUG_ETHEREAL
        )
    });
    let is_disarming_ethereal = state64 & unit_state::ATTACK_IMMUNE != 0 && has_disarming_ethereal;
    if state64 & (unit_state::DISARMED | unit_state::HEXED | unit_state::FEARED) != 0
        || (is_disarming_ethereal && !attack_immune_can_attack)
    {
        status_bits |= StatusFlags::DISARMED;
    }
    if state64 & unit_state::INVISIBLE != 0 {
        // Concealment (such as Slark Shadow Dance) hides from sight via `State::CONCEALED`
        // without setting `StatusFlags::INVISIBLE` unless an independent invisibility source is
        // active.
        let has_concealed = effects.iter().any(|e| {
            dotaoss_core::effect_def(e.id).is_some_and(|def| {
                def.states
                    .at(dotaoss_core::Phase::Held)
                    .contains(dotaoss_core::State::CONCEALED)
            })
        });
        let has_invis_source =
            mod_flags.windwalk_active || effects.iter().any(|e| effect_grants_invisible(e.id));
        if !has_concealed || has_invis_source {
            status_bits |= StatusFlags::INVISIBLE;
        }
    }
    if state64 & (unit_state::MAGIC_IMMUNE | unit_state::DEBUFF_IMMUNE) != 0 {
        status_bits |= StatusFlags::MAGIC_IMMUNE;
    }
    if state64 & unit_state::INVULNERABLE != 0 {
        status_bits |= StatusFlags::INVULNERABLE;
    }
    if state64 & unit_state::FEARED != 0 {
        status_bits |= StatusFlags::FEARED;
    }
    let has_other_invuln = effects
        .iter()
        .any(|e| e.id != EffectId::SONG_OF_THE_SIREN && effect_grants_invulnerable(e.id));
    if mod_flags.song_sleep
        && (status_bits & StatusFlags::INVULNERABLE != 0)
        && (status_bits & StatusFlags::OUT_OF_GAME == 0)
        && !has_other_invuln
    {
        status_bits |= StatusFlags::SONG_SLEEP_ONLY;
    }
    let debuff_immune = state64 & (unit_state::DEBUFF_IMMUNE | unit_state::MAGIC_IMMUNE) != 0;
    if derived_slowed || (!debuff_immune && mod_flags.has_slow) {
        status_bits |= StatusFlags::SLOWED;
    }
    if (effects.iter()).any(|effect| {
        crate::catalogue::wears_health_down(effect.id)
            || effect.id == EffectId::ESSENCE_DISTILLER_DAMAGE
    }) {
        status_bits |= StatusFlags::DOT;
    }
    if effects
        .iter()
        .any(|effect| matches!(effect.id, EffectId::DISSIMILATE_PHASE | EffectId::WAVEFORM))
    {
        status_bits |= StatusFlags::HIDDEN_BODY;
    }
    let _ = has_cast;
    if has_channel {
        status_bits |= StatusFlags::CHANNELLING;
    }
    status_bits
}

#[derive(Default)]
struct FreezeDeaths<'a> {
    victims: BTreeSet<EntityId>,
    roshan_victim: bool,
    death_times: BTreeSet<Option<u32>>,
    entries: Vec<CombatLogEntry<'a>>,
    buildings: Vec<(CombatLogEntry<'a>, EntityId)>,
}

/// Whether a combat log entry stamped `time` (Source ticks) belongs to the freeze that starts at
/// `freeze_tick`: after the last frame processed and no later than the freeze itself.
fn frozen_between(time: u32, last_frame: u32, freeze_tick: u32) -> bool {
    last_frame < time && time <= freeze_tick
}

/// Whether a combat log entry is a restoration stamped in the stretch a freeze would swallow.
fn is_restoration_lost_at_freeze(
    entry: &CombatLogEntry<'_>,
    last_frame: u32,
    freeze_tick: u32,
) -> bool {
    use dotadem::kinds::combat_log as log;
    entry
        .kind
        .is_some_and(|kind| matches!(kind.0, log::HEAL | log::MANA_RESTORED))
        && entry
            .timestamp_raw
            .map(secs_to_ticks)
            .is_some_and(|time| frozen_between(time, last_frame, freeze_tick))
}

fn deceased_unit(event: &EventKind) -> Option<EntityId> {
    match event {
        EventKind::Died { unit, .. } | EventKind::StructureDestroyed { unit, .. } => Some(*unit),
        _ => None,
    }
}

fn select_structure_entry(
    entries: &[StructureEntry],
    died_this_tick: &BTreeSet<EntityId>,
) -> Option<StructureEntry> {
    entries
        .iter()
        .copied()
        .find(|(eid, _, _)| died_this_tick.contains(eid))
        .or_else(|| entries.first().copied())
}

fn structure_kind_from_name(name: &str) -> Option<UnitKind> {
    if name.contains("tower") {
        Some(UnitKind::Tower)
    } else if name.contains("rax") {
        Some(UnitKind::Barracks)
    } else if name.contains("fort") {
        Some(UnitKind::Ancient)
    } else if name.contains("filler") {
        Some(UnitKind::Filler)
    } else {
        None
    }
}

/// What an Invoker's orbs say of its Scepter option this sample: the option, once, the sample it
/// shows chosen (Source 2 sends no order for it, see `upgrade_choice`).
fn observe_scepter_choice(
    watches: &mut FxHashMap<SlotId, ScepterChoiceWatch>,
    (slot, hero): (SlotId, HeroId),
    (total_points, unspent_points): (i32, i32),
    kit: &mut crate::kit::HeroKitSnapshot,
) -> Option<u8> {
    if hero != HeroId::INVOKER {
        return None;
    }
    let level_of = |orb: AbilityId| {
        kit.abilities
            .iter()
            .find(|view| view.id == orb)
            .and_then(|view| view.level)
    };
    let (quas, wex, exort) = (
        level_of(AbilityId::QUAS)?,
        level_of(AbilityId::WEX)?,
        level_of(AbilityId::EXORT)?,
    );
    let sample = OrbSample {
        orbs: [quas, wex, exort],
        spent: total_points - unspent_points,
        elsewhere: i32::try_from(kit.talents.learned.bits.count_ones()).unwrap_or(0)
            + i32::from(kit.talents.attribute_bonus),
    };
    let watch = watches.entry(slot).or_default();
    let chosen = watch.observe(sample);
    watch.show_raised_maximum_with_learnable(
        &mut kit.abilities,
        kit.hero_level,
        unspent_points,
        kit.can_learn_directly,
    );
    chosen
}

fn build_visible_unit_sets(
    candidates: impl IntoIterator<Item = (u32, u32)>,
    live_unit_ids: &FxHashMap<u32, EntityId>,
    max_units: usize,
) -> (FxHashMap<u32, EntityId>, FxHashMap<u32, EntityId>) {
    let mut visible_unit_set = FxHashMap::default();
    let mut visible_handle_set = FxHashMap::default();
    for (idx, raw_handle) in candidates.into_iter().take(max_units) {
        if let Some(&eid) = live_unit_ids.get(&idx) {
            visible_unit_set.insert(idx, eid);
            visible_handle_set.insert(raw_handle, eid);
        }
    }
    (visible_unit_set, visible_handle_set)
}

fn scepter_choice_order(option: u8) -> Option<Order> {
    Some(Order::ChooseUpgrade {
        upgrade: dotaoss_proto::UpgradeKind::Scepter,
        option: core::num::NonZeroU8::new(option)?,
    })
}

fn should_read_controllable_unit_kit(
    kind: ClassKind,
    team: Team,
    owner: Option<SlotId>,
    controllable_mask: u64,
) -> bool {
    match kind {
        // A neutral of the jungle, Roshan and the Tormentor hold abilities of their own.
        ClassKind::SpiritBear
        | ClassKind::NeutralCreep
        | ClassKind::Roshan
        | ClassKind::Tormentor => true,
        ClassKind::Summon => team != Team::Neutral,
        ClassKind::LaneCreep | ClassKind::SiegeCreep => owner.is_some() || controllable_mask != 0,
        _ => false,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "order ability resolution joins per-unit, per-ability-id, and seat fallback maps"
)]
fn resolve_unit_ability_slot(
    slot: SlotId,
    actor_src: Option<u32>,
    allow_seat_fallback: bool,
    ent_idx: u32,
    ab_id: Option<AbilityId>,
    unit_ab_map: &FxHashMap<(u32, u32), (AbilitySlot, bool)>,
    unit_ab_id_map: &FxHashMap<(u32, AbilityId), (AbilitySlot, bool)>,
    ab_map: &FxHashMap<(SlotId, u32), (AbilitySlot, bool)>,
) -> Option<(AbilitySlot, bool)> {
    actor_src
        .and_then(|actor| unit_ab_map.get(&(actor, ent_idx)).copied())
        .or_else(|| {
            let actor = actor_src?;
            let id = ab_id?;
            unit_ab_id_map.get(&(actor, id)).copied().or_else(|| {
                crate::kit::hidden_sub_ability_parent(id)
                    .filter(|_| crate::ability_bar::takes_anothers_button(id))
                    .and_then(|parent| unit_ab_id_map.get(&(actor, parent)).copied())
            })
        })
        .or_else(|| {
            allow_seat_fallback
                .then(|| ab_map.get(&(slot, ent_idx)).copied())
                .flatten()
        })
}

/// Returns `true` when `target_ent_idx` is a non-networked handle in a hero's `m_vecAbilities`
/// strictly after its talent / `special_bonus_*` / `ad_special_bonus_gold_lvl*` slots (e.g.
/// Dota Plus High Five, Guild Banner, and seasonal consumables that Source 2 omits from spectator
/// entity updates).
fn is_post_talent_non_networked_ability_slot<'a>(
    target_ent_idx: u32,
    slots: impl IntoIterator<Item = (usize, u32, Option<&'a str>)>,
) -> bool {
    let mut last_talent_slot: Option<usize> = None;
    let mut target_slot: Option<usize> = None;
    for (slot_idx, handle_idx, key) in slots {
        if key.is_some_and(|k| {
            k.starts_with("special_bonus_") || k.starts_with("ad_special_bonus_gold_lvl")
        }) {
            last_talent_slot = Some(last_talent_slot.map_or(slot_idx, |prev| prev.max(slot_idx)));
        }
        if handle_idx == target_ent_idx && key.is_none() {
            target_slot = Some(slot_idx);
        }
    }
    matches!((last_talent_slot, target_slot), (Some(t), Some(s)) if s > t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_forest_tells_how_many_trees_its_map_has() {
        let forest = |trees: usize| {
            (0..64).map(move |word| match trees.saturating_sub(word * 64) {
                0 => 0,
                left @ 1..64 => (1u64 << left) - 1,
                _ => u64::MAX,
            })
        };
        assert_eq!(forest_size(forest(2_394)), Some(2_394));
        assert_eq!(forest_size(forest(2_405)), Some(2_405));
        assert_eq!(forest_size(forest(64)), Some(64));
        assert_eq!(forest_size(forest(0)), None);
    }

    #[test]
    fn roshan_migration_counts_each_cast_once_and_resets_for_the_next_journey() {
        let mut journey = RoshanMovement::default();
        assert_eq!(journey.observe(12, false, None, Some(0)), None);
        assert_eq!(journey.observe(12, true, None, Some(0)), Some(0));
        assert_eq!(journey.observe(12, true, Some(3), Some(0)), Some(1));
        assert_eq!(journey.observe(12, true, Some(3), Some(0)), Some(1));
        assert_eq!(journey.observe(12, true, None, Some(150)), Some(2));
        assert_eq!(journey.observe(12, false, None, Some(149)), None);
        assert_eq!(journey.observe(12, true, None, Some(148)), Some(0));
        assert_eq!(journey.observe(12, true, Some(5), Some(147)), Some(1));
        assert_eq!(journey.observe(16_396, true, None, Some(0)), Some(0));
    }

    #[test]
    fn level_gain_and_talent_training_in_one_source_packet_emits_the_train_order() {
        let mut converter = Converter::new(&ConvertOptions::default());
        let slot = SlotId::of::<0>();
        let mut talents = dotaoss_proto::TalentView {
            slot,
            learned: Talents::default(),
            attribute_bonus: 0,
            may_learn: Some(Talents::default()),
            may_learn_attribute_bonus: Some(true),
        };
        converter.synthesize_talent_orders(&BTreeMap::from([(slot, talents)]));
        talents.learned = talents
            .learned
            .with(TalentSlot::of::<0>())
            .expect("valid talent slot");
        talents.attribute_bonus = 2;
        talents.may_learn_attribute_bonus = Some(false);
        converter.synthesize_talent_orders(&BTreeMap::from([(slot, talents)]));
        let orders: Vec<_> = converter
            .orders
            .drain_tick()
            .told
            .into_iter()
            .filter_map(|o| match o.order {
                dotaoss_proto::RecordedOrder::Unit { order, .. } => Some(order),
                _ => None,
            })
            .collect();
        assert_eq!(
            orders,
            [
                Order::LearnTalent {
                    talent: TalentSlot::of::<0>()
                },
                Order::LearnAttributeBonus,
                Order::LearnAttributeBonus,
            ]
        );
        // An automatic attribute-bonus grant without an available skill point must not synthesize
        // an illegal `Order::LearnAttributeBonus`.
        talents.attribute_bonus = 3;
        converter.synthesize_talent_orders(&BTreeMap::from([(slot, talents)]));
        assert!(converter.orders.drain_tick().told.is_empty());
    }

    #[test]
    fn a_logged_purchase_without_an_order_is_told_as_an_inferred_one() {
        let mut converter = Converter::new(&ConvertOptions::default());
        let mut orders = TickOrders::default();
        let bought = |slot, item| EventKind::ItemBought { slot, item };
        let events = [
            bought(SlotId::of::<1>(), ItemId::TANGO),
            bought(SlotId::of::<0>(), ItemId::TANGO),
        ];
        converter.infer_purchase_orders(&events, &mut orders);
        assert_eq!(orders.inferred, [0, 1]);
        let slots: Vec<_> = orders.told.iter().map(|order| order.slot).collect();
        assert_eq!(slots, [SlotId::of::<0>(), SlotId::of::<1>()]);
        assert_eq!(
            converter
                .stats
                .orders
                .mapped_by_opcode
                .get("PURCHASE_ITEM_SYNTH"),
            Some(&2)
        );
    }

    #[test]
    fn a_level_gained_while_dead_is_not_emitted_on_respawn() {
        let mut levels = FxHashMap::default();
        let slot = SlotId::of::<0>();
        let hero = EntityId::new(10, 1);
        let mut events = Vec::new();
        for (level, standing) in [(3, true), (4, false), (4, true), (5, true)] {
            observe_hero_level(&mut levels, slot, hero, level, standing, &mut events);
        }
        assert_eq!(
            events,
            [EventKind::LevelUp {
                unit: hero,
                level: 5
            }]
        );
    }

    #[test]
    fn resumed_packets_cannot_increment_the_clock_while_source_time_catches_up() {
        let forced = advancing_record_tick(100, Some(100), true);
        assert_eq!(forced, Some(101));
        assert_eq!(advancing_record_tick(101, forced, false), None);
        assert_eq!(advancing_record_tick(102, forced, false), Some(102));
    }

    #[test]
    fn the_neutrals_of_the_jungle_and_the_bosses_are_read_with_their_abilities() {
        for kind in [
            ClassKind::NeutralCreep,
            ClassKind::Roshan,
            ClassKind::Tormentor,
        ] {
            assert!(should_read_controllable_unit_kit(
                kind,
                Team::Neutral,
                None,
                0
            ));
        }
        assert!(!should_read_controllable_unit_kit(
            ClassKind::Summon,
            Team::Neutral,
            None,
            0
        ));
    }

    #[test]
    fn infested_or_dominated_lane_and_siege_creeps_read_controllable_kit() {
        assert!(!should_read_controllable_unit_kit(
            ClassKind::LaneCreep,
            Team::Radiant,
            None,
            0
        ));
        assert!(!should_read_controllable_unit_kit(
            ClassKind::SiegeCreep,
            Team::Dire,
            None,
            0
        ));
        assert!(should_read_controllable_unit_kit(
            ClassKind::LaneCreep,
            Team::Radiant,
            Some(SlotId::of::<0>()),
            0
        ));
        // Enemy lane creep infested by Radiant Lifestealer has owner == None (team mismatch)
        // but controllable_mask != 0.
        assert!(should_read_controllable_unit_kit(
            ClassKind::LaneCreep,
            Team::Dire,
            None,
            1 << 2
        ));
        assert!(should_read_controllable_unit_kit(
            ClassKind::SiegeCreep,
            Team::Radiant,
            Some(SlotId::of::<3>()),
            1 << 3
        ));
    }

    #[test]
    fn multi_unit_group_cast_resolves_sibling_ability_entity_by_ability_id() {
        let mut unit_ab_map = FxHashMap::default();
        let mut unit_ab_id_map = FxHashMap::default();
        let ab_map = FxHashMap::default();
        let hightail = catalogue()
            .ability_by_key("lycan_summon_wolves_hightail")
            .expect("hightail ability");
        // Wolf A (#100) owns hightail entity #101; Wolf B (#200) owns hightail entity #201.
        unit_ab_map.insert((100, 101), (AbilitySlot::of::<0>(), false));
        unit_ab_map.insert((200, 201), (AbilitySlot::of::<0>(), false));
        unit_ab_id_map.insert((100, hightail), (AbilitySlot::of::<0>(), false));
        unit_ab_id_map.insert((200, hightail), (AbilitySlot::of::<0>(), false));

        // Multi-unit order sends actor=Wolf A (#100) with ability_id=Wolf B's entity (#201).
        assert_eq!(
            resolve_unit_ability_slot(
                SlotId::of::<0>(),
                Some(100),
                false,
                201,
                Some(hightail),
                &unit_ab_map,
                &unit_ab_id_map,
                &ab_map,
            ),
            Some((AbilitySlot::of::<0>(), false))
        );
        // Unrelated unit without that ability must NOT falsely match.
        assert_eq!(
            resolve_unit_ability_slot(
                SlotId::of::<0>(),
                Some(300),
                false,
                201,
                Some(hightail),
                &unit_ab_map,
                &unit_ab_id_map,
                &ab_map,
            ),
            None
        );
    }

    #[test]
    fn post_talent_non_networked_ability_slot_identifies_cosmetic_handles_only() {
        let slots = [
            (0usize, 100u32, Some("axe_berserkers_call")),
            (1, 101, None), // pre-talent missing entity must NOT be treated as cosmetic
            (13, 113, Some("special_bonus_unique_axe_2")),
            (14, 114, Some("special_bonus_attributes")),
            (15, 115, None), // post-talent non-networked cosmetic (High Five / Guild Banner / seasonal)
            (16, 116, None),
        ];
        assert!(is_post_talent_non_networked_ability_slot(115, slots));
        assert!(is_post_talent_non_networked_ability_slot(116, slots));
        assert!(!is_post_talent_non_networked_ability_slot(101, slots));
        assert!(!is_post_talent_non_networked_ability_slot(100, slots));
        assert!(!is_post_talent_non_networked_ability_slot(999, slots));
    }

    #[test]
    fn pings_received_during_a_freeze_do_not_become_live_pings_after_resume() {
        let mut converter = Converter::new(&ConvertOptions::default());
        converter.pings.push(PendingPing {
            player_id: 0,
            target: None,
            spot: Some(Vec2::ZERO),
            kind: PingKind::Regular,
        });
        converter.retain_pause_legal(&mut CombatLogBuffer::default());
        assert!(converter.pings.is_empty());
    }

    fn push_varint(buf: &mut Vec<u8>, mut value: u64) {
        loop {
            let byte = (value & 0x7F) as u8;
            value >>= 7;
            if value == 0 {
                buf.push(byte);
                break;
            }
            buf.push(byte | 0x80);
        }
    }

    fn encode_location_ping(
        player_id: i32,
        x: i32,
        y: i32,
        ping_type: Option<u32>,
        ping_source: Option<PingSource>,
    ) -> Vec<u8> {
        let mut inner = Vec::new();
        // field 1: x (int32), field 2: y (int32)
        push_varint(&mut inner, 1 << 3);
        push_varint(&mut inner, x as u64);
        push_varint(&mut inner, 2 << 3);
        push_varint(&mut inner, y as u64);
        if let Some(t) = ping_type {
            // field 5: type (uint32)
            push_varint(&mut inner, 5 << 3);
            push_varint(&mut inner, u64::from(t));
        }
        if let Some(src) = ping_source {
            // field 6: ping_source (enum/int32)
            push_varint(&mut inner, 6 << 3);
            push_varint(&mut inner, src.0 as u64);
        }
        let mut outer = Vec::new();
        // field 1: player_id (int32)
        push_varint(&mut outer, 1 << 3);
        push_varint(&mut outer, player_id as u64);
        // field 2: location_ping (length-delimited)
        push_varint(&mut outer, (2 << 3) | 2);
        push_varint(&mut outer, inner.len() as u64);
        outer.extend_from_slice(&inner);
        outer
    }

    #[test]
    fn ping_wheel_subtypes_map_to_distinct_ping_kinds() {
        let cases = [
            (Some(PingSource::DEFAULT), Some(0), PingKind::Regular),
            (Some(PingSource::WARNING), Some(0), PingKind::Danger),
            (Some(PingSource::WARNING), None, PingKind::Danger),
            (Some(PingSource::WARNING), Some(1), PingKind::Danger),
            (Some(PingSource::WHEEL), Some(1), PingKind::Danger),
            (Some(PingSource::WHEEL), Some(2), PingKind::OnMyWay),
            (Some(PingSource::WHEEL), Some(3), PingKind::Danger),
            (Some(PingSource::WHEEL), Some(4), PingKind::Attack),
            (Some(PingSource::DEFAULT), Some(4), PingKind::Attack),
            (Some(PingSource::WHEEL), Some(5), PingKind::EnemyVision),
            (Some(PingSource::WHEEL), Some(6), PingKind::NeedVision),
            (Some(PingSource::WHEEL), Some(7), PingKind::Gather),
            (Some(PingSource::WHEEL), Some(8), PingKind::Defend),
            (Some(PingSource::DEFAULT), Some(8), PingKind::Defend),
            (Some(PingSource::WHEEL), Some(9), PingKind::Regular),
            (Some(PingSource::WHEEL), Some(10), PingKind::Regular),
            (Some(PingSource::SYSTEM), Some(0), PingKind::Regular),
            (None, None, PingKind::Regular),
        ];
        for (source, ping_type, expected) in cases {
            let bytes = encode_location_ping(0, 0, 0, ping_type, source);
            let msg = LocationPing::decode(&bytes).expect("decode synthetic LocationPing");
            let pending =
                PendingPing::from_message(&msg, None).expect("parse synthetic PendingPing");
            assert_eq!(
                pending.kind, expected,
                "source={source:?}, type={ping_type:?}"
            );
        }
    }

    pub(in crate::convert) fn test_player_view(slot: SlotId, team: Team) -> PlayerView {
        PlayerView {
            slot,
            team,
            hero: HeroId::AXE,
            unit: None,
            level: 1,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: Ticks::ZERO,
            seen_at: Some(Tick::new(100)),
            bought_back_at: None,
            abandoned: false,
            connected: true,
            own: Some(dotaoss_proto::OwnPlayerView {
                gold: 600,
                ..Default::default()
            }),
        }
    }

    fn test_unit_view(id: EntityId, team: Team, seen_by: SeenBy) -> UnitView {
        UnitView {
            kind: UnitKind::Hero,
            team,
            hero: Some(HeroId::AXE),
            seen_by: Some(seen_by),
            ..combat_state::tests::minimal_unit(id)
        }
    }

    #[test]
    fn project_pings_filters_off_map_spots_and_handles_non_unit_targets_safely() {
        let mut converter = Converter::new(&ConvertOptions::default());
        converter.player_id_to_slot.insert(0, SlotId::of::<0>());
        // Reserve entity indices 10 (visible enemy), 11 (fogged enemy), 12 (shop non-unit).
        converter.slot_serial.resize(16, None);
        converter.slot_generation.resize(16, 0);
        for idx in [10usize, 11] {
            converter.slot_serial[idx] = Some(1);
            converter.slot_generation[idx] = 1;
        }
        let vis_id = EntityId::new(10, 1);
        let fog_id = EntityId::new(11, 1);
        let mut view = WorldView {
            tick: Tick::new(100),
            ..Default::default()
        };
        view.players
            .push(test_player_view(SlotId::of::<0>(), Team::Radiant));
        view.units.push(test_unit_view(
            vis_id,
            Team::Dire,
            SeenBy {
                radiant: true,
                dire: true,
            },
        ));
        view.units.push(test_unit_view(
            fog_id,
            Team::Dire,
            SeenBy {
                radiant: false,
                dire: true,
            },
        ));

        let vis_h = Handle::from_raw(10 | (1 << 14));
        let fog_h = Handle::from_raw(11 | (1 << 14));
        let shop_h = Handle::from_raw(12 | (1 << 14));
        let dead_ally_h = Handle::from_raw(13 | (1 << 14));
        let dead_enemy_h = Handle::from_raw(14 | (1 << 14));
        let pings = vec![
            // Valid in-bounds wheel spot ping.
            PendingPing {
                player_id: 0,
                kind: PingKind::EnemyVision,
                target: None,
                spot: Some(Vec2::from_ints(5000, 5000)),
            },
            // Off-map spot ping must be rejected (`ping_fault`).
            PendingPing {
                player_id: 0,
                kind: PingKind::Regular,
                target: None,
                spot: Some(Vec2::from_ints(-10, 5000)),
            },
            // Direct ping on visible enemy unit -> PingAt::Unit.
            PendingPing {
                player_id: 0,
                kind: PingKind::Attack,
                target: Some(vis_h),
                spot: Some(Vec2::from_ints(6000, 6000)),
            },
            // Direct ping on fogged enemy unit -> dropped, NEVER leaked via Spot.
            PendingPing {
                player_id: 0,
                kind: PingKind::Attack,
                target: Some(fog_h),
                spot: Some(Vec2::from_ints(7000, 7000)),
            },
            // Direct ping on non-unit map object (e.g. shop / rune) -> falls back to Spot.
            PendingPing {
                player_id: 0,
                kind: PingKind::Regular,
                target: Some(shop_h),
                spot: Some(Vec2::from_ints(4000, 4000)),
            },
            // A dead ally has no body in the view, and its side knows where it lies.
            PendingPing {
                player_id: 0,
                kind: PingKind::Regular,
                target: Some(dead_ally_h),
                spot: Some(Vec2::from_ints(3000, 3000)),
            },
            PendingPing {
                player_id: 0,
                kind: PingKind::Regular,
                target: Some(dead_enemy_h),
                spot: Some(Vec2::from_ints(2000, 2000)),
            },
        ];
        let heard = converter.project_pings_with_lookup(pings, &view, |h| {
            let hero = ClassKind::Hero(Some(HeroId::AXE));
            let (kind, team) = match h.index() {
                10 | 11 | 14 => (hero, Some(Team::Dire)),
                12 => (ClassKind::Ignore, None),
                13 => (hero, Some(Team::Radiant)),
                _ => return None,
            };
            Some(PingedEntity {
                index: h.index(),
                kind: Some(kind),
                team,
            })
        });
        let got: Vec<(PingKind, PingAt)> = heard
            .into_iter()
            .map(|h| match h.line.body {
                Body::Ping(p) => (p.kind, p.at),
                other => panic!("unexpected body: {other:?}"),
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    PingKind::EnemyVision,
                    PingAt::Spot(Vec2::from_ints(5000, 5000))
                ),
                (PingKind::Attack, PingAt::Unit(vis_id)),
                (PingKind::Regular, PingAt::Spot(Vec2::from_ints(4000, 4000))),
                (PingKind::Regular, PingAt::Spot(Vec2::from_ints(3000, 3000))),
            ]
        );
    }

    #[test]
    fn a_missing_call_names_the_lane_where_the_callers_side_last_saw_the_hero() {
        let mut converter = Converter::new(&ConvertOptions::default());
        converter.player_id_to_slot.insert(0, SlotId::of::<0>());
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let tower_in = |lane: u8| {
            let mut towers = map.radiant_towers.iter();
            towers
                .find(|at| (at.0, at.1) == (lane, 1))
                .expect("tower")
                .2
        };
        let mut view = WorldView {
            tick: Tick::new(100),
            ..Default::default()
        };
        view.players
            .push(test_player_view(SlotId::of::<0>(), Team::Radiant));
        let mut enemy = test_unit_view(EntityId::new(10, 1), Team::Dire, SeenBy::default());
        let hero = enemy.hero.insert(HeroId::PUDGE).to_owned();
        for (lane, radiant) in [(rules::LANE_TOP, true), (rules::LANE_BOT, false)] {
            enemy.pos = tower_in(lane);
            enemy.seen_by = Some(SeenBy {
                radiant,
                dire: true,
            });
            view.units = vec![enemy.clone()];
            converter.remember_sightings(&view);
        }
        let missing = Says::Missing {
            hero,
            returned: false,
        };
        converter.hear(Some(SaidLine {
            player_id: 0,
            says: missing.clone(),
        }));
        // Nobody sits on this player's seat.
        converter.hear(Some(SaidLine {
            player_id: 7,
            says: missing,
        }));
        let heard = converter.project_said(&view);
        assert_eq!(
            heard,
            [Heard {
                tick: Some(view.tick),
                from: Speaker::Seat(SlotId::of::<0>()),
                line: Line {
                    to: Audience::Team,
                    body: Body::Call(TeamCall::Missing {
                        lane: dotaoss_proto::LaneId::Top,
                        hero: Some(HeroId::PUDGE),
                        returned: false,
                    }),
                },
            }]
        );
        assert_eq!(converter.project_said(&view), [], "a line is told once");
    }

    #[test]
    fn a_death_stamped_one_tick_after_the_last_frame_belongs_to_the_freeze_that_follows() {
        // The frame before the freeze ran at Source tick 100 and the freeze starts at 102: the
        // death stamped 101 was written between them and no later frame would project it.
        assert!(frozen_between(101, 100, 102));
    }

    #[test]
    fn a_death_stamped_at_the_freeze_tick_belongs_to_the_freeze() {
        assert!(frozen_between(102, 100, 102));
    }

    #[test]
    fn a_death_stamped_at_or_before_the_last_frame_is_not_taken_again() {
        assert!(!frozen_between(100, 100, 102));
        assert!(!frozen_between(99, 100, 102));
    }

    #[test]
    fn a_death_stamped_after_the_freeze_began_is_left_to_the_frames_that_follow() {
        assert!(!frozen_between(103, 100, 102));
    }

    fn entry_stamped(kind: i32, tick: u32) -> CombatLogEntry<'static> {
        let mut entry = CombatLogEntry::decode(&[]).expect("empty combat log entry");
        entry.kind = Some(dotadem::combat_log::CombatLogKind::from(kind));
        entry.timestamp_raw = Some(crate::fields::tick_to_secs(tick));
        entry
    }

    #[test]
    fn a_heal_stamped_between_the_last_frame_and_the_freeze_is_staged_with_the_deaths() {
        use dotadem::kinds::combat_log as log;
        assert!(is_restoration_lost_at_freeze(
            &entry_stamped(log::HEAL, 101),
            100,
            102
        ));
        assert!(is_restoration_lost_at_freeze(
            &entry_stamped(log::HEAL, 102),
            100,
            102
        ));
    }

    #[test]
    fn a_mana_restoration_in_the_same_stretch_is_staged_too() {
        use dotadem::kinds::combat_log as log;
        assert!(is_restoration_lost_at_freeze(
            &entry_stamped(log::MANA_RESTORED, 101),
            100,
            102
        ));
    }

    #[test]
    fn a_heal_the_last_frame_projected_or_one_stamped_after_the_freeze_is_not_staged() {
        use dotadem::kinds::combat_log as log;
        assert!(!is_restoration_lost_at_freeze(
            &entry_stamped(log::HEAL, 100),
            100,
            102
        ));
        assert!(!is_restoration_lost_at_freeze(
            &entry_stamped(log::HEAL, 103),
            100,
            102
        ));
    }

    #[test]
    fn damage_in_the_stretch_is_left_to_the_death_rules_and_not_staged_as_a_restoration() {
        use dotadem::kinds::combat_log as log;
        assert!(!is_restoration_lost_at_freeze(
            &entry_stamped(log::DAMAGE, 101),
            100,
            102
        ));
    }

    #[test]
    fn pause_combat_buffer_releases_only_purchases_and_buybacks() {
        use dotadem::kinds::{combat_log as log, dota_user_messages as op};
        let mut buffer = CombatLogBuffer::new(Limits::default());
        for kind in [log::DAMAGE, log::PURCHASE, log::HEAL, log::BUYBACK] {
            buffer
                .push_net_message(op::COMBAT_LOG_DATA_HLTV, &[0x08, kind as u8])
                .unwrap();
        }
        let mut converter = Converter::new(&ConvertOptions::default());
        converter.retain_pause_legal(&mut buffer);
        assert!(buffer.is_empty());
        let kinds: Vec<_> = converter
            .pause_economy
            .iter()
            .filter_map(|entry| entry.kind.map(|kind| kind.0))
            .collect();
        assert_eq!(kinds, [log::PURCHASE, log::BUYBACK]);
    }

    #[test]
    fn even_flying_point_vision_cannot_cross_a_roshan_pit_wall() {
        let at = dotaoss_core::DOTA_BOSS_ZONES[0].corners[0];
        let outside = Vec2::from_ints(at.x.to_int(), at.y.to_int() - 1500);
        let flat = SightBlock::of_ground(&|_| 0);
        let eyes = [
            vec![PointSight {
                pos: outside,
                radius: Fixed::from_int(2000),
                tier: 0,
                flying: true,
            }],
            Vec::new(),
        ];
        assert!(!point_seen_by_geom(at, 0, &dotaoss_core::DOTA_BOSS_ZONES, &eyes, &flat).radiant);
    }

    #[test]
    fn scan_crosses_all_look_boundaries_during_a_sample_gap() {
        let mut converter = Converter::new(&ConvertOptions::default());
        converter.last_scan_clock = Some(1000);
        converter.last_emitted_tick = Some(100);
        converter.active_radars[0].push(ActiveRadar {
            at: Vec2::ZERO,
            ticks_left: rules::SCAN_DURATION_TICKS,
            next_look: rules::SCAN_LOOK_TICKS,
            found: false,
            last_sample: false,
        });
        let now = converter.advance_scans(1090, |_, _| true);
        assert_eq!(now, [true, false]);
        let radar = converter.active_radars[0][0];
        assert!(radar.found);
        assert_eq!(radar.ticks_left, 150);
        assert_eq!(converter.advance_scans(1090, |_, _| false), [false; 2]);
    }

    #[test]
    fn scan_expires_in_a_gap_longer_than_its_lifetime() {
        let mut converter = Converter::new(&ConvertOptions::default());
        converter.last_scan_clock = Some(1000);
        converter.last_emitted_tick = Some(100);
        for radars in &mut converter.active_radars {
            for age in 0..MAX_SCAN_RADARS as u32 {
                radars.push(ActiveRadar {
                    at: Vec2::from_ints(age as i32, 0),
                    ticks_left: rules::SCAN_DURATION_TICKS - age,
                    next_look: rules::SCAN_LOOK_TICKS - age,
                    found: false,
                    last_sample: false,
                });
            }
        }
        let now = converter.advance_scans(2000, |_, _| {
            panic!("an earlier look can only use the last sample")
        });
        assert_eq!(now, [false; 2]);
        for radars in &converter.active_radars {
            assert!(radars.is_empty());
        }
    }

    #[test]
    fn older_illusion_modifier_does_not_reset_the_slot_generation() {
        let mut converter = Converter::new(&ConvertOptions::default());
        let handle = Handle::new(42, 10);
        converter.slot_serial[42] = Some(handle.serial());
        assert!(converter.note_illusion_birth(handle, 102.0f32.to_bits()));
        assert!(!converter.note_illusion_birth(handle, 100.0f32.to_bits()));
        assert_eq!(converter.slot_serial[42], Some(handle.serial()));
        assert!(converter.note_illusion_birth(handle, 103.0f32.to_bits()));
        assert_eq!(converter.slot_serial[42], None);
    }

    #[test]
    fn beastmaster_summon_hero_prefixed_classes_classify_as_summons_not_heroes() {
        assert_eq!(
            classify_class_name("CDOTA_Unit_Hero_Beastmaster"),
            ClassKind::Hero(Some(HeroId::BEASTMASTER))
        );
        assert_eq!(
            classify_class_name("CDOTA_Unit_Hero_Beastmaster_Boar"),
            ClassKind::Summon
        );
        assert_eq!(
            classify_class_name("CDOTA_Unit_Hero_Beastmaster_Hawk"),
            ClassKind::Summon
        );
        assert_eq!(
            classify_class_name("CDOTA_Unit_Hero_Beastmaster_Thunderhide"),
            ClassKind::Summon
        );
        assert!(is_known_summon_class(
            "CDOTA_Unit_Hero_Beastmaster_Thunderhide"
        ));
    }

    #[test]
    fn kotl_will_o_wisp_ingis_fatuus_is_known_summon_class() {
        assert_eq!(
            classify_class_name("CDOTA_Unit_IngisFatuus"),
            ClassKind::Summon
        );
        assert_eq!(
            classify_class_name("CDOTA_Unit_IgnisFatuus"),
            ClassKind::Summon
        );
        assert!(is_known_summon_class("CDOTA_Unit_IngisFatuus"));
        assert!(is_known_summon_class("CDOTA_Unit_IgnisFatuus"));
    }

    #[test]
    fn a_summon_is_of_the_kind_the_live_server_tells() {
        for (class, npc, kind) in [
            (
                "CDOTA_Unit_Broodmother_Web",
                "npc_dota_broodmother_web",
                UnitKind::WardCombat,
            ),
            (
                "CDOTA_Unit_Earth_Spirit_Stone",
                "npc_dota_earth_spirit_stone",
                UnitKind::WardCombat,
            ),
            (
                "CDOTA_BaseNPC_Additive",
                "npc_dota_radigull_egg",
                UnitKind::WardCombat,
            ),
            (
                "CDOTA_Unit_Tidehunter_Anchor",
                "npc_dota_unit_tidehunter_anchor",
                UnitKind::WardCombat,
            ),
            (
                "CDOTA_BaseNPC_Additive",
                "npc_dota_bex_tendril",
                UnitKind::WardCombat,
            ),
            (
                "CDOTA_BaseNPC_Additive",
                "npc_dota_treant_eyes",
                UnitKind::WardCombat,
            ),
            (
                "CDOTA_Unit_Underlord_Portal",
                "npc_dota_unit_underlord_portal",
                UnitKind::TwinGate,
            ),
            (
                "CDOTA_NPC_WitchDoctor_Ward",
                "npc_dota_witch_doctor_death_ward",
                UnitKind::Summon,
            ),
            (
                "CDOTA_BaseNPC_Venomancer_PlagueWard",
                "npc_dota_venomancer_plague_ward",
                UnitKind::WardCombat,
            ),
            (
                "CDOTA_Unit_Bex_CosmicHorror",
                "npc_dota_bex_cosmic_horror",
                UnitKind::Summon,
            ),
        ] {
            assert_eq!(summoned_kind(class, Some(npc)), kind, "{npc}");
        }
        assert!(is_known_summon_class("CDOTA_Unit_Bex_CosmicHorror"));
    }

    #[test]
    fn earth_spirit_stone_broodmother_web_and_techies_sign_are_known_summons() {
        for cls in [
            "CDOTA_Unit_Earth_Spirit_Stone",
            "CDOTA_Unit_Broodmother_Web",
            "CDOTA_Unit_Elder_Titan_AncestralSpirit",
            "CDOTA_NPC_Techies_Minefield_Sign",
        ] {
            assert_eq!(
                classify_class_name(cls),
                ClassKind::Summon,
                "{cls} must classify as ClassKind::Summon"
            );
            assert!(
                is_known_summon_class(cls),
                "{cls} must be recognized as a known summon class"
            );
        }
    }

    #[test]
    fn structure_disambiguation_picks_died_tower4_over_surviving_sibling() {
        let t4_left = EntityId::new(101, 1);
        let t4_right = EntityId::new(102, 1);
        let entries = vec![
            (t4_left, UnitKind::Tower, Vec2::from_ints(1200, 1400)),
            (t4_right, UnitKind::Tower, Vec2::from_ints(1400, 1200)),
        ];
        let mut died = BTreeSet::new();
        died.insert(t4_right);
        assert_eq!(
            select_structure_entry(&entries, &died),
            Some((t4_right, UnitKind::Tower, Vec2::from_ints(1400, 1200)))
        );
        // Without a death transition (e.g. Damaged event), falls back deterministically to first.
        assert_eq!(
            select_structure_entry(&entries, &BTreeSet::new()),
            Some((t4_left, UnitKind::Tower, Vec2::from_ints(1200, 1400)))
        );
    }

    #[test]
    fn lotus_pool_tracks_scheduled_growth_and_player_plucks() {
        let schedule = rules::Schedule::of(90 * rules::TICKS_PER_SECOND);
        let pool_a = EntityId::new(1017, 1);
        let pool_b = EntityId::new(1018, 1);
        let hero_id = EntityId::new(10, 1);
        let mk_pool = |id: EntityId, pos: Vec2| UnitView {
            kind: UnitKind::LotusPool,
            team: Team::Neutral,
            pos,
            hp: 450,
            max_hp: 450,
            move_speed: Fixed::ZERO,
            attack_damage: 0,
            attack_range: Fixed::ZERO,
            collision: Fixed::from_int(80),
            bound: Fixed::from_int(80),
            seen_by: None,
            ..combat_state::tests::minimal_unit(id)
        };
        let mut units = vec![
            mk_pool(pool_a, Vec2::from_ints(1500, 12000)),
            mk_pool(pool_b, Vec2::from_ints(14500, 3500)),
        ];
        units.sort_unstable_by_key(|u| u.id);
        let mut pools = vec![
            PoolView {
                id: pool_a,
                lotuses: 0,
            },
            PoolView {
                id: pool_b,
                lotuses: 0,
            },
        ];
        let mut stock = LotusStock::default();
        let mut events = Vec::new();

        // At 3:00 post-horn, both pools grow 1 Healing Lotus.
        let t_3m = schedule.horn + dotaoss_core::POOL_GROWTH.first;
        advance_lotus_pools(
            t_3m,
            schedule,
            &mut stock,
            &mut pools,
            &units,
            &[],
            &mut events,
        );
        assert_eq!(pools[0].lotuses, 1);
        assert_eq!(pools[1].lotuses, 1);

        // Hero standing near pool_a plucks 1 lotus (`m_iLotusesTaken` delta = 1).
        events.clear();
        advance_lotus_pools(
            t_3m + 30,
            schedule,
            &mut stock,
            &mut pools,
            &units,
            &[(
                SlotId::of::<0>(),
                Some(hero_id),
                Some(Vec2::from_ints(1550, 12050)),
                1,
            )],
            &mut events,
        );
        assert_eq!(pools[0].lotuses, 0);
        assert_eq!(pools[1].lotuses, 1);
        assert!(matches!(
            events.as_slice(),
            [EventKind::LotusPlucked {
                pool,
                unit: Some(u),
                ..
            }] if *pool == pool_a && *u == hero_id
        ));
    }

    #[test]
    fn lotuses_left_in_a_pool_are_rounded_up_when_their_tier_changes() {
        let schedule = rules::Schedule::of(90 * rules::TICKS_PER_SECOND);
        let pool = EntityId::new(1017, 1);
        let changes = schedule.horn + dotaoss_core::GREATER_AFTER_HORN;
        for (held, left) in [(0, 0), (1, 1), (3, 1), (4, 1), (6, 1)] {
            let mut stock = LotusStock {
                growth_cycles: 16,
                held: FxHashMap::from_iter([(pool, held)]),
                ..LotusStock::default()
            };
            let mut pools = [PoolView {
                id: pool,
                lotuses: 0,
            }];
            let mut told = Vec::new();
            for tick in [changes - 1, changes, changes + 1] {
                pools[0].lotuses = 0;
                advance_lotus_pools(
                    tick,
                    schedule,
                    &mut stock,
                    &mut pools,
                    &[],
                    &[],
                    &mut Vec::new(),
                );
                told.push(pools[0].lotuses);
            }
            assert_eq!(told, [held, left, left]);
        }
    }

    #[test]
    fn a6_warlock_imp_classified_as_known_summon() {
        assert_eq!(
            classify_class_name("CODTA_Unit_Warlock_Imp"),
            ClassKind::Summon,
            "Valve-misspelled CODTA_Unit_Warlock_Imp must classify as ClassKind::Summon"
        );
        assert!(
            is_known_summon_class("CODTA_Unit_Warlock_Imp"),
            "CODTA_Unit_Warlock_Imp must be recognized as a known summon class"
        );
        assert_eq!(
            classify_class_name("CDOTA_BaseNPC_Additive"),
            ClassKind::Additive,
            "CDOTA_BaseNPC_Additive must classify as ClassKind::Additive"
        );
        assert!(is_combat_additive(Some("npc_dota_rattletrap_cog")));
        assert!(!is_combat_additive(Some("npc_dota_base_additive")));
        assert!(!is_combat_additive(None));
    }

    #[test]
    fn a8_pause_retains_pause_legal_orders_and_emits_enter_exit() {
        let mut dec = OrderDecoder::new();
        dec.push_synthetic(
            SlotId::of::<0>(),
            Order::Buy {
                item: ItemId::TANGO,
            },
        );
        dec.push_synthetic(
            SlotId::of::<0>(),
            Order::Learn {
                slot: AbilitySlot::of::<0>(),
            },
        );
        dec.push_synthetic(
            SlotId::of::<0>(),
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(1000, 1000)),
            },
        );
        dec.push_synthetic(
            SlotId::of::<0>(),
            Order::Attack {
                target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(2000, 2000)),
            },
        );
        dec.retain_pause_legal();
        let kept = dec.drain_tick().told;
        assert_eq!(
            kept.len(),
            2,
            "retain_pause_legal must keep Buy + Learn and drop Move + Attack: {kept:?}"
        );
        assert!(matches!(
            kept[0].order,
            dotaoss_proto::RecordedOrder::Unit {
                order: Order::Buy { .. },
                ..
            }
        ));
        assert!(matches!(
            kept[1].order,
            dotaoss_proto::RecordedOrder::Unit {
                order: Order::Learn { .. },
                ..
            }
        ));

        // Verify Converter::emit_pause_changed buffers pregame pause enter + exit in order and
        // flushes both after MatchStart (and ClientSession validates both cleanly).
        let mut conv = Converter::new(&ConvertOptions::default());
        conv.active_picks = vec![Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::AXE,
        }];
        let path =
            std::env::temp_dir().join(format!("dotaoss_test_a8_pause_{}.drp", std::process::id()));
        let mut writer = ReplayWriter::create(&path, None).expect("create replay");
        let base_view = WorldView {
            tick: Tick::new(10),
            players: vec![test_player_view(SlotId::of::<0>(), Team::Radiant)],
            ..Default::default()
        };
        conv.admit_tick(
            BufferedTick {
                tick: 10,
                #[cfg(feature = "viewer")]
                demo_tick: 10,
                #[cfg(feature = "viewer")]
                cameras: [None; MAX_SEATS],
                orders: TickOrders::default(),
                quickbuys: Vec::new(),
                side_facts: None,
                view: base_view,
                events: Vec::new(),
                heard: Vec::new(),
                leaves: Vec::new(),
            },
            &mut writer,
        );
        conv.emit_pause_changed(
            10,
            PauseView {
                paused_by: None,
                resume_countdown: Ticks::ZERO,
                unpause_lock: Ticks::ZERO,
            },
            &mut writer,
        );
        conv.emit_pause_changed(
            10,
            PauseView {
                paused_by: None,
                resume_countdown: Ticks::new(u32::from(dotaoss_proto::PAUSE_RESUME_TICKS)),
                unpause_lock: Ticks::ZERO,
            },
            &mut writer,
        );
        conv.flush_match_start(&mut writer);
        assert!(!writer.finish(), "replay must not truncate");

        let file = std::fs::File::open(&path).expect("open replay");
        let mut unpacker =
            dotaoss_replay::reader::UnpackedReplay::new(std::io::BufReader::new(file));
        let mut reader = dotaoss_proto::FrameReader::new();
        let mut chunk = [0u8; 64 * 1024];
        let mut pauses = Vec::new();
        let mut session: Option<dotaoss_client_sdk::ClientSession> = None;
        let mut join = dotaoss_replay::keyframes::JoinSkip::default();
        loop {
            while let Ok(Some(rec)) = reader.next_message::<ReplayRecord>() {
                if !join.admits(&rec) {
                    continue;
                }
                if let ReplayRecord::Msg(msg) = rec {
                    if let ServerMsg::MatchStart { ref info } = msg {
                        let statics =
                            dotaoss_client_sdk::MatchStatic::new(info).expect("match static");
                        session = Some(dotaoss_client_sdk::ClientSession::spectator(
                            statics,
                            dotaoss_client_sdk::SessionOptions::default(),
                        ));
                    } else if let ServerMsg::Spectate(ref full) = msg {
                        let pause = full.view.pause;
                        let tick = full.tick;
                        if let Some(s) = session.as_mut() {
                            s.ingest(msg, &mut ())
                                .expect("ClientSession must accept Spectate");
                            assert_eq!(s.pause(), pause);
                        }
                        if let Some(pause) = pause {
                            pauses.push((tick, pause));
                        }
                    }
                }
            }
            let limit = chunk.len().min(reader.remaining_room());
            let n = std::io::Read::read(&mut unpacker, &mut chunk[..limit]).expect("read");
            if n == 0 {
                break;
            }
            reader.push(&chunk[..n]).expect("push");
        }
        std::fs::remove_file(&path).expect("remove temp drp");
        assert_eq!(pauses.len(), 2, "must flush both pause entry and exit");
        assert_eq!(pauses[0].1.resume_countdown, Ticks::ZERO);
        assert_eq!(
            pauses[1].1.resume_countdown,
            Ticks::new(u32::from(dotaoss_proto::PAUSE_RESUME_TICKS))
        );
    }

    fn converter_with_tick_budget(max_ticks: u32) -> Converter {
        let mut conv = Converter::new(&ConvertOptions {
            max_ticks,
            ..ConvertOptions::default()
        });
        conv.active_picks = vec![Pick {
            slot: SlotId::of::<0>(),
            team: Team::Radiant,
            hero: HeroId::AXE,
        }];
        conv
    }

    fn empty_tick(tick: u32) -> BufferedTick {
        BufferedTick {
            tick,
            #[cfg(feature = "viewer")]
            demo_tick: tick,
            #[cfg(feature = "viewer")]
            cameras: [None; MAX_SEATS],
            orders: TickOrders::default(),
            quickbuys: Vec::new(),
            side_facts: None,
            view: WorldView::default(),
            events: Vec::new(),
            heard: Vec::new(),
            leaves: Vec::new(),
        }
    }

    #[test]
    fn buffered_pregame_ticks_spend_the_tick_budget_before_match_start() {
        let mut conv = converter_with_tick_budget(3);
        let mut writer = ReplayWriter::disabled();
        for tick in 0..3 {
            assert!(
                !conv.tick_budget_spent(),
                "tick {tick} is within the budget"
            );
            conv.admit_tick(empty_tick(tick), &mut writer);
        }
        assert!(
            conv.tick_budget_spent(),
            "three buffered pregame ticks spend a budget of three"
        );
        assert_eq!(
            conv.stats.snapshots_emitted, 0,
            "nothing is written before MatchStart"
        );
        conv.flush_match_start(&mut writer);
        assert_eq!(
            conv.stats.snapshots_emitted, 3,
            "the flush writes exactly the admitted ticks"
        );
    }

    #[test]
    fn discarded_pregame_ticks_give_their_budget_back() {
        let mut conv = converter_with_tick_budget(2);
        let mut writer = ReplayWriter::disabled();
        conv.admit_tick(empty_tick(0), &mut writer);
        conv.admit_tick(empty_tick(1), &mut writer);
        assert!(conv.tick_budget_spent());
        conv.reset_pregame_state();
        assert!(
            !conv.tick_budget_spent(),
            "a pregame hero swap drops the buffered ticks from the output, so from the budget"
        );
    }

    /// A particle message that draws an Ice Vortex on the ground.
    fn a_vortex_is_drawn() -> Vec<u8> {
        let path = "particles/units/heroes/hero_ancient_apparition/ancient_ice_vortex.vpcf";
        let mut create = vec![1 << 3 | 1];
        create.extend(dotadem::name_hash::resource_id(path).to_le_bytes());
        let kind = dotadem::kinds::particle_messages::CREATE as u8;
        let mut message = vec![1 << 3, kind, 2 << 3, 7, 4 << 3 | 2, create.len() as u8];
        message.extend(create);
        message
    }

    #[test]
    fn a_pregame_that_starts_anew_remembers_nothing_of_the_one_before() {
        let mut conv = converter_with_tick_budget(2);
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let schedule = rules::Schedule::of(rules::DOTA_PREGAME_TICKS);
        let due = dotaoss_core::wave_spawn_tick(1, schedule);
        let at = dotaoss_core::creep_spawn_pos(map, Team::Radiant, rules::LANE_BOT);
        let walker = EntityId::new(5, 1);

        conv.early_waves
            .observe(77, (Team::Radiant, at), due, (map, schedule));
        let drawn = a_vortex_is_drawn();
        let kind = dotadem::kinds::dota_user_messages::PARTICLE_MANAGER;
        let Ok(Message::ParticleManager(message)) = Message::decode(kind, &drawn) else {
            panic!("a particle message");
        };
        conv.ground_effects.observe(&message);
        let seat = SlotId::of::<0>();
        let mut caster = combat_state::tests::minimal_unit(walker);
        caster.abilities = vec![crate::kit::held_for_good(AbilityId::PHANTOM_STRIKE, true)];
        let mut view = WorldView {
            players: vec![test_player_view(seat, Team::Radiant)],
            units: vec![caster],
            ..WorldView::default()
        };
        conv.mana_costs.settle(&mut view);
        let strike = dotaoss_proto::SlotOrder {
            slot: seat,
            order: dotaoss_proto::RecordedOrder::unit(
                Some(walker),
                Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: dotaoss_proto::Target::Unit(walker),
                },
                dotaoss_proto::QueueMode::Now,
            ),
        };
        conv.recent_aims
            .observe_orders(due, (Some(&view), &view), &[strike]);
        assert!(conv.early_waves.pace(77, due, walker).is_some());
        assert!(!conv.ground_effects.is_empty());
        assert!(!conv.mana_costs.is_empty());
        assert!(!conv.recent_aims.is_empty());

        conv.reset_pregame_state();
        assert!(conv.early_waves.pace(77, due, walker).is_none());
        assert!(conv.ground_effects.is_empty());
        assert!(conv.mana_costs.is_empty());
        assert!(conv.recent_aims.is_empty());
    }

    #[test]
    fn ticks_written_after_match_start_spend_the_same_budget() {
        let mut conv = converter_with_tick_budget(2);
        let mut writer = ReplayWriter::disabled();
        conv.admit_tick(empty_tick(0), &mut writer);
        conv.flush_match_start(&mut writer);
        assert!(!conv.tick_budget_spent(), "one of two ticks is spent");
        conv.admit_tick(empty_tick(1), &mut writer);
        assert!(conv.tick_budget_spent());
        assert_eq!(conv.stats.snapshots_emitted, 2);
    }

    #[test]
    #[should_panic(expected = "tick 2 admitted past the 2 tick budget")]
    fn admitting_a_tick_past_the_budget_is_refused() {
        let mut conv = converter_with_tick_budget(2);
        let mut writer = ReplayWriter::disabled();
        for tick in 0..3 {
            conv.admit_tick(empty_tick(tick), &mut writer);
        }
    }

    #[test]
    fn a9_muerta_pierce_the_veil_is_not_marked_disarmed() {
        let ptv = dotaoss_proto::EffectView {
            effective_controls: 0,
            id: EffectId::PIERCE_THE_VEIL,
            key: 0,
            time: Some(dotaoss_proto::CooldownView {
                left: Ticks::new(100),
                total: Ticks::new(180),
            }),
            stacks: None,
            caster: None,
            inflictor: None,
        };
        let bits_ptv = compute_unit_status_bits(
            unit_state::ATTACK_IMMUNE,
            crate::modifiers::UnitModifierFlags::default(),
            &[ptv],
            false,
            false,
            false,
        );
        assert_eq!(
            bits_ptv & StatusFlags::DISARMED,
            0,
            "Muerta Pierce the Veil must NOT be marked DISARMED solely from ATTACK_IMMUNE"
        );
        let ghost = dotaoss_proto::EffectView {
            effective_controls: 0,
            id: EffectId::GHOST_FORM,
            key: 0,
            time: Some(dotaoss_proto::CooldownView {
                left: Ticks::new(100),
                total: Ticks::new(120),
            }),
            stacks: None,
            caster: None,
            inflictor: None,
        };
        let bits_ghost = compute_unit_status_bits(
            unit_state::ATTACK_IMMUNE,
            crate::modifiers::UnitModifierFlags::default(),
            &[ghost],
            false,
            false,
            false,
        );
        assert_ne!(
            bits_ghost & (StatusFlags::ETHEREAL | StatusFlags::DISARMED),
            0,
            "Ghost Form with ATTACK_IMMUNE sets ETHEREAL and DISARMED"
        );
        let bits_non_ethereal = compute_unit_status_bits(
            unit_state::ATTACK_IMMUNE,
            crate::modifiers::UnitModifierFlags::default(),
            &[],
            false,
            false,
            false,
        );
        assert_eq!(
            bits_non_ethereal & (StatusFlags::ETHEREAL | StatusFlags::DISARMED),
            0,
            "non-ethereal ATTACK_IMMUNE (e.g. PA Blur) must NOT set ETHEREAL or DISARMED"
        );
        let bits_ptv_disarmed = compute_unit_status_bits(
            unit_state::ATTACK_IMMUNE | unit_state::DISARMED,
            crate::modifiers::UnitModifierFlags::default(),
            &[ptv],
            false,
            false,
            false,
        );
        assert_ne!(
            bits_ptv_disarmed & StatusFlags::DISARMED,
            0,
            "explicit DISARMED still applies during Pierce the Veil"
        );
        // A11: derived_slowed propagates to StatusFlags::SLOWED even if mod_flags.has_slow is false.
        let bits_slowed = compute_unit_status_bits(
            0,
            crate::modifiers::UnitModifierFlags::default(),
            &[],
            true,
            false,
            false,
        );
        assert_ne!(bits_slowed & StatusFlags::SLOWED, 0);
    }

    #[test]
    fn a13_lotus_pool_prefers_near_empty_pool_over_far_non_empty_pool() {
        let schedule = rules::Schedule::of(90 * rules::TICKS_PER_SECOND);
        let pool_a = EntityId::new(1017, 1);
        let pool_b = EntityId::new(1018, 1);
        let hero_id = EntityId::new(10, 1);
        let mk_pool_unit = |id: EntityId, pos: Vec2| UnitView {
            kind: UnitKind::LotusPool,
            team: Team::Neutral,
            pos,
            hp: 450,
            max_hp: 450,
            move_speed: Fixed::ZERO,
            attack_damage: 0,
            attack_range: Fixed::ZERO,
            collision: Fixed::from_int(80),
            bound: Fixed::from_int(80),
            seen_by: None,
            ..combat_state::tests::minimal_unit(id)
        };
        let units = vec![
            mk_pool_unit(pool_a, Vec2::from_ints(1500, 12000)),
            mk_pool_unit(pool_b, Vec2::from_ints(14500, 3500)),
        ];
        let mut pools = vec![
            PoolView {
                id: pool_a,
                lotuses: 0,
            },
            PoolView {
                id: pool_b,
                lotuses: 1,
            },
        ];
        let mut stock = LotusStock {
            growth_cycles: 1,
            held: FxHashMap::from_iter([(pool_a, 0), (pool_b, 1)]),
            ..LotusStock::default()
        };
        let t_after_3m = schedule.horn + dotaoss_core::POOL_GROWTH.first + 30;
        let mut events = Vec::new();
        // Hero stands 500u from empty pool_a and >15,000u from non-empty pool_b.
        // With the missing `<< 32` scale shift, both pools appear `> 1600*1600` in Q32.32 so
        // `empty_penalty` falsely picks pool_b 15,000 units across the map!
        advance_lotus_pools(
            t_after_3m,
            schedule,
            &mut stock,
            &mut pools,
            &units,
            &[(
                SlotId::of::<0>(),
                Some(hero_id),
                Some(Vec2::from_ints(2000, 12000)),
                1,
            )],
            &mut events,
        );
        assert!(
            matches!(
                events.as_slice(),
                [EventKind::LotusPlucked {
                    pool,
                    unit: Some(u),
                    ..
                }] if *pool == pool_a && *u == hero_id
            ),
            "hero 500u from pool_a must pluck pool_a, not pool_b 15000u away: {events:?}"
        );
    }

    #[test]
    fn planted_tree_id_allocates_fresh_id_on_handle_serial_recycle() {
        let mut converter = Converter::new(&ConvertOptions::default());
        let first = Handle::new(77, 1);
        let recycled = Handle::new(77, 2);

        let id1 = converter.planted_tree_id(first);
        assert_eq!(converter.planted_tree_id(first), id1);
        let id2 = converter.planted_tree_id(recycled);
        assert_ne!(
            id1, id2,
            "reused entity slot with a new serial must get a fresh planted-tree id"
        );

        let live: FxHashSet<u32> = [recycled.raw()].into_iter().collect();
        converter.prune_planted_tree_ids(&live);
        let id3 = converter.planted_tree_id(first);
        assert_ne!(id3, id1);
        assert_eq!(converter.planted_tree_id(recycled), id2);
    }

    #[test]
    fn build_visible_unit_sets_omits_units_truncated_past_cap() {
        let mut live_unit_ids = FxHashMap::default();
        let mut candidates = Vec::new();
        for i in 0..4u32 {
            let h = Handle::new(10 + i, 1).raw();
            live_unit_ids.insert(10 + i, EntityId::new(10 + i, 1));
            candidates.push((10 + i, h));
        }

        let (by_idx, by_handle) = build_visible_unit_sets(candidates.clone(), &live_unit_ids, 2);
        assert_eq!(by_idx.len(), 2);
        assert_eq!(by_handle.len(), 2);
        assert!(by_idx.contains_key(&10) && by_idx.contains_key(&11));
        assert!(!by_idx.contains_key(&12) && !by_idx.contains_key(&13));
        assert!(
            by_handle.contains_key(&candidates[0].1) && by_handle.contains_key(&candidates[1].1)
        );
        assert!(
            !by_handle.contains_key(&candidates[2].1) && !by_handle.contains_key(&candidates[3].1)
        );
    }

    #[test]
    fn seat_info_hero_handle_tracks_full_handle_and_rejects_recycled_serial() {
        let orig = Handle::new(42, 5);
        let recycled = Handle::new(42, 6);
        let seat = SeatInfo {
            slot: SlotId::of::<0>(),
            player_id: 0,
            team: Team::Radiant,
            team_slot: 0,
            hero: HeroId::AXE,
            hero_handle: Some(orig),
        };
        let mut primary_by_handle = FxHashMap::default();
        primary_by_handle.insert(orig, seat);

        assert!(primary_by_handle.contains_key(&orig));
        assert!(
            !primary_by_handle.contains_key(&recycled),
            "recycled entity slot with new serial must not alias the seat hero"
        );
        // Safe layout lookup returns None on unindexed class IDs without panicking.
        let converter = Converter::new(&ConvertOptions::default());
        assert!(!converter.layouts.contains_key(&u32::MAX));
    }
}
