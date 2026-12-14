//! Streaming Source 2 `.dem` / `.dem.zst` to `DotaOSS` `.drp` converter.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use dotadem::combat_log::{CombatLogBuffer, CombatLogNames};
use dotadem::message::dota::{ChatEventType, LocationPing, PingSource};
use dotadem::{
    Classes, CombatLogEntry, DemoMessage, DemoReader, Entities, Entity, FieldPath, FrameKind,
    Handle, Limits, Message, Serializers, StringTables, TickClock, Value,
};
use dotaoss_core::{PointSight, SightBlock, UnitIdentity, rules};
use dotaoss_proto::limits::{
    HERO_ITEM_SLOTS, MAX_EVENTS_PER_BATCH, MAX_LOTUS_POOLS, MAX_NEUTRAL_ARTIFACTS,
    MAX_NEUTRAL_ENCHANTMENTS, MAX_PLANTED_TREES, MAX_SEATS, MAX_SIDE_IMAGES, MAX_SNAPSHOT_LOOT,
    MAX_SNAPSHOT_RUNES, MAX_VIEW_UNITS, STASH_SLOTS,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, AbortReason, Attribute, Attributes, BackpackView, BuybackView,
    CreepScore, CreepTier, EffectId, EntityId, EventKind, Fixed, GlyphView, HeroId, Inflictor,
    ItemId, ItemSlot, Kit, LairView, LootView, MAX_SCAN_RADARS, MatchLeave, MatchStats,
    NeutralCraftingView, NeutralEnchantmentView, NeutralId, ObjectiveKind, Order, PauseView, Pick,
    PlantedTreeView, PlayerView, PoolView, RadarView, ReplayCamera, ReplayRecord, RuneKind,
    RuneView, SeenBy, ServerMsg, SideFacts, SkippedTick, SlotId, SlotOrder, SlotStats, StatusFlags,
    StockView, TalentSlot, Talents, Team, TeleportView, TreeKind, UnitKind, UnitView, Vec2,
    WorldView,
};
use dotaoss_proto::{
    Audience, Body, Heard, Line, NeutralEquipmentView, Ping, PingAt, PingKind, Speaker,
    TimeOfDayOverride,
};
use dotaoss_replay::limits::DEFAULT_REPLAY_MAX_BYTES;
use dotaoss_replay::writer::{ReplayBuffers, ReplayWriteStats, ReplayWriter};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::catalogue::catalogue;
use crate::combat_units::{CombatUnit, CombatUnits, UnitRole};
use crate::events::{
    EventContext, RuneActivation, RunePickup, RuneReport, RuneReports, project_combat_log_batch,
};
use crate::fields::{
    PosPaths, deadline_to_ticks_left, entity_name, entity_name_in, f32_to_fixed, game_time_to_tick,
    indexed, modifier_ticks, paths, read_ability_id, read_bool, read_f32, read_i32, read_player_id,
    read_u32, resolve_horn_time, secs_to_ticks, source2_to_vec2, team_from_dota, unit_name,
    unit_name_in, unit_state,
};
use crate::highlights::{HighlightIndex, HighlightInput};
use crate::kit::{
    BackpackHistory, DerivedUnit, KitFieldCache, SourceStatFacts, StatInputs, StatModifier,
    compute_derived_stats, read_controllable_unit_kit, read_courier_kit, read_hero_kit,
    read_item_view, resolve_item_id, rune_from_dota,
};
use crate::map_data::{build_match_info, dota_map_data, trm_to_dotaoss_tree, world_tree_count};
use crate::modifiers::{ModifierTracker, attribute_terrorblade_illusion};
use crate::orders::{OrderContext, OrderDecoder, ProjectileAim};
use crate::projectiles::ProjectileTracker;
use crate::stats::{ConvertStats, VisibilityStats};
use crate::upgrade_choice::{OrbSample, ScepterChoiceWatch};
use crate::{ConvertError, ConvertOptions};

mod combat_state;
mod item_procs;
mod projection;
mod showcase;
mod source_events;
mod tether_visibility;
use combat_state::{
    AggroTracker, LifecycleAndJumpTracker, MeatHookTetherTracker, MeleeAttackTracker, RecapTracker,
    RecentCastPointTracker, clamp_event_batch,
};
use projection::{
    ActionPhaseTracker, GatheringTracker, ShrineReadinessTracker, compute_deny_eligibility,
    compute_objective_ready, derive_forced_view, derive_unit_activity, enrich_ability_cast_events,
    opposing_ability_bar, populate_control_hosts, resolve_summoned_by, resolve_unit_template,
};
use source_events::SourceEvents;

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

/// Converts a file to the same compressed DRP and metadata bytes as the disk writer.
/// The returned metadata is in memory regardless of `options.meta_path`.
pub fn convert_buffered(
    input: &Path,
    options: &ConvertOptions,
) -> Result<(ConvertStats, ReplayBuffers), ConvertError> {
    let (file, size) = open_input(input, options)?;
    let start = Instant::now();
    let (mut stats, writer) = convert_stream(file, options, &mut || {
        ReplayWriter::buffered(options.max_drp_bytes, options.trailer)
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

fn convert_stream<R: Read>(
    reader: R,
    options: &ConvertOptions,
    open_writer: &mut dyn FnMut() -> Result<ReplayWriter, ConvertError>,
) -> Result<(ConvertStats, ReplayWriter), ConvertError> {
    if let Some(receipt) = &options.dota_highlights {
        let mut input = HighlightInput::new(reader, options.max_input_bytes);
        let converted = convert_encoded(&mut input, options, open_writer)?;
        input.verify(receipt)?;
        Ok(converted)
    } else {
        convert_encoded(reader, options, open_writer)
    }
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

        // Apply frame-level string tables (`DEM_StringTables`).
        if matches!(msg, DemoMessage::StringTables(_)) {
            conv.modifiers.clear();
            tables
                .apply_frame(&msg, |table, idx| {
                    conv.modifiers.observe(table, idx);
                })
                .map_err(|e| ConvertError::Demo(e.to_string()))?;
        }

        match msg {
            DemoMessage::FileHeader(hdr) => {
                if let Some(build) = hdr.build_num {
                    conv.stats.build_num = build;
                }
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
    conv.finish_match(entities.as_ref(), &mut writer)?;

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
                eprintln!(
                    "dotaoss_dem_convert: failed to remove temporary file {}: {err}",
                    path.display()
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
        let is_thinker_base = class_name == "CDOTA_BaseNPC";
        let needs_pos = needs_unit
            || is_thinker_base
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
        } else if is_thinker_base {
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
        ) {
            indexed::<32>(entities, class_id, "m_vecAbilities", "").to_vec()
        } else {
            Vec::new()
        };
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

fn summoned_kind(class: &str, npc: Option<&str>) -> UnitKind {
    let npc = npc.unwrap_or_default();
    if matches!(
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
        let (x, y) = PosPaths::resolve(entities, spawner.class_id()).read_source2(spawner)?;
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
}

impl PlayerResourcePaths {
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
    demo_tick: u32,
    cameras: [Option<ReplayCamera>; MAX_SEATS],
    orders: Vec<SlotOrder>,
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
            .map(|(x, y)| source2_to_vec2(f64::from(x), f64::from(y)));
        Some(Self {
            player_id,
            kind,
            target,
            spot,
        })
    }
}

/// One active Scan radar tracked for `EventKind::Scan`.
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
        let damage_bonus = integer(&layout.dmg_bonus).unwrap_or(0);
        let damage_min = integer(&layout.dmg_min)
            .unwrap_or(0)
            .saturating_add(damage_bonus)
            .max(0);
        let damage_max = integer(&layout.dmg_max)
            .unwrap_or(damage_min)
            .saturating_add(damage_bonus)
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
            max_mana: max_mana as i32,
            mana: mana as i32,
            mana_fixed: f32_to_fixed(mana),
            hp_regen: float(&layout.hp_regen)
                .or_else(|| float(&layout.hp_regen_base))
                .map_or(Fixed::ZERO, f32_to_fixed),
            mana_regen: float(&layout.mana_regen)
                .or_else(|| float(&layout.mana_regen_base))
                .map_or(Fixed::ZERO, f32_to_fixed),
            move_speed: integer(&layout.move_speed).unwrap_or(0).max(0),
            damage_min,
            damage_max,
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
    unit_observations: FxHashMap<UnitKind, u64>,
    /// Handles of the unowned creeps Source has drawn at least once. Source creates a wave's
    /// lane creeps and a camp's neutrals undrawn ahead of their spawn; until it first draws one,
    /// the creep is not yet in the match, as no unit of the live server is before it spawns.
    drawn_creeps: FxHashSet<u32>,
    anonymize_names: bool,
    layouts: FxHashMap<u32, UnitClassLayout>,
    name_idx_paths: std::cell::RefCell<Vec<Option<Option<FieldPath>>>>,
    // Inactive entities can update without an event. Cache only active snapshot units.
    unit_stats: FxHashMap<u32, UnitStats>,
    kit_cache: KitFieldCache,
    gamerules: GamerulesPaths,
    radiant_data: TeamDataPaths,
    dire_data: TeamDataPaths,
    spectator_data: TeamDataPaths,
    forecast_permissions: [ForecastPermissions; 2],
    /// The names the demo gives Radiant and Dire (`CDOTATeam::m_szTeamname`), when it has them.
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
    // Remember last known hero key -> (SlotId, EntityId, Team) for combat log attribution.
    hero_key_map: FxHashMap<&'static str, (SlotId, EntityId, Team)>,
    // Remember owned summon/ward/bear NPC name -> owning hero (SlotId, EntityId, Team) for combat log.
    summon_owner_map: [FxHashMap<String, (SlotId, EntityId, Team)>; 4],
    // The units of the latest samples by NPC name, so a combat log line finds the very bear, clone,
    // illusion or ward it names instead of its owner's hero.
    combat_units: CombatUnits,
    // Remember last known neutral crafting view & craft counts per slot (7.42a Madstone/offers).
    prev_neutral_crafting: FxHashMap<SlotId, NeutralCraftingView>,
    prev_neutral_crafts: FxHashMap<SlotId, [u16; 4]>,
    // Remember last known level per hero to emit LevelUp events if combat log omits one.
    prev_hero_level: FxHashMap<SlotId, u8>,
    emitted_hero_levels: FxHashMap<EntityId, u8>,
    // Remember previous talent/attribute-bonus state `(learned, attribute_bonus, may_learn_attr)`
    // to synthesize `Order::LearnTalent` and `Order::LearnAttributeBonus` (which Source 2 7.42a
    // omits from `SpectatorUnitOrders`).
    prev_talents: FxHashMap<SlotId, (Talents, u8, bool)>,
    // Follows each Invoker's orbs until the numbered Scepter option it chose shows (the replay has
    // no order for it): see `upgrade_choice`.
    scepter_choices: FxHashMap<SlotId, ScepterChoiceWatch>,
    // Remember per-entity visible ability ID sequence for `UnitView::ability_layout_epoch`.
    prev_ability_layout: FxHashMap<u32, (Vec<AbilityId>, u32)>,
    // Remember Bottle stored rune timestamps (`item_ent_idx -> (rune_kind, stored_at_secs)`).
    bottle_rune_since: FxHashMap<u32, (RuneKind, f32)>,
    // Remember which items have passed through a hero's backpack (`(slot, item_ent_idx) -> true`).
    backpack_seen_items: BackpackHistory,
    // Remember active teleports from the previous tick to emit `EventKind::Teleported` diffs.
    prev_teleports: BTreeMap<SlotId, TeleportSample>,
    // Remember when each hero died (Source 2 GameTime_t) so `Kit::sellable_slots` marks items
    // purchased after death as refundable while dead (matching `dotaoss_server::sale_while_down`).
    hero_died_at_secs: FxHashMap<SlotId, f32>,
    source_events: SourceEvents,
    // Remember each hero's stored rune to distinguish a release from a direct pickup.
    prev_bottled_rune: FxHashMap<SlotId, Option<RuneKind>>,
    rune_pickups: Vec<RunePickup>,
    rune_reports: RuneReports,
    pings: Vec<PendingPing>,
    // Diff trackers for world events (RuneSpawned, LotusGrown/Plucked, Captured, MegaCreeps).
    prev_rune_ids: BTreeSet<EntityId>,
    prev_lotus_growth_cycles: u32,
    pool_lotus_count: FxHashMap<EntityId, u8>,
    prev_lotuses_taken: FxHashMap<SlotId, u32>,
    prev_capturable_team: FxHashMap<EntityId, Team>,
    mega_creeps_emitted: [bool; 2],
    // Track pause state (`Some(tick)` while paused) so `ServerMsg::PauseChanged` is emitted on
    // both pause entry and pause exit (matching `dotaoss_server`'s pause protocol).
    paused_at_tick: Option<u32>,
    pending_pause_by: Option<SlotId>,
    active_pause_by: Option<SlotId>,
    pause_economy: Vec<CombatLogEntry<'static>>,
    pause_boundary_events: Vec<EventKind>,
    shrine_readiness: ShrineReadinessTracker,
    gathering: GatheringTracker,
    action_phases: ActionPhaseTracker,
    aggro: AggroTracker,
    melee_attacks: MeleeAttackTracker,
    lifecycle_jumps: LifecycleAndJumpTracker,
    recaps: RecapTracker,
    recent_cast_points: RecentCastPointTracker,
    hook_tethers: MeatHookTetherTracker,
    // Live terrain + forest `SightBlock` for honest FoW on runes, loot, and projectiles.
    sight_block: SightBlock,
    prev_sight_felled: Vec<u32>,
    prev_sight_planted: Vec<Vec2>,
    // Remember previously felled trees for TreeFelled / TreeGrew diff events.
    prev_felled_trees: Vec<u32>,
    // Track per-side Scan state for on-transition `EventKind::Scan`.
    scan_touched: [bool; 2],
    prev_scan_charges: [Option<u8>; 2],
    prev_scan_next_in: [Option<u32>; 2],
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
    showcase: Option<showcase::Capture>,
    post_game_emitted: bool,
    file_info_match_id: Option<u64>,
    file_info_winner: Option<Team>,
    observed_winner: Option<Team>,
    match_started: bool,
    active_picks: Vec<Pick>,
    active_seats: Vec<SeatInfo>,
    player_id_to_slot: FxHashMap<i32, SlotId>,
    recorded_cameras: [Option<ReplayCamera>; MAX_SEATS],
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
            unit_observations: FxHashMap::default(),
            drawn_creeps: FxHashSet::default(),
            anonymize_names: options.anonymize_names,
            layouts: FxHashMap::default(),
            name_idx_paths: std::cell::RefCell::new(Vec::new()),
            unit_stats: FxHashMap::default(),
            kit_cache: KitFieldCache::default(),
            gamerules: GamerulesPaths::default(),
            radiant_data: TeamDataPaths::default(),
            dire_data: TeamDataPaths::default(),
            spectator_data: TeamDataPaths::default(),
            forecast_permissions: Default::default(),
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
            hero_key_map: FxHashMap::default(),
            summon_owner_map: std::array::from_fn(|_| FxHashMap::default()),
            combat_units: CombatUnits::default(),
            prev_neutral_crafting: FxHashMap::default(),
            prev_neutral_crafts: FxHashMap::default(),
            prev_hero_level: FxHashMap::default(),
            emitted_hero_levels: FxHashMap::default(),
            prev_talents: FxHashMap::default(),
            scepter_choices: FxHashMap::default(),
            prev_ability_layout: FxHashMap::default(),
            bottle_rune_since: FxHashMap::default(),
            backpack_seen_items: FxHashMap::default(),
            prev_teleports: BTreeMap::new(),
            hero_died_at_secs: FxHashMap::default(),
            source_events: SourceEvents::default(),
            prev_bottled_rune: FxHashMap::default(),
            rune_pickups: Vec::new(),
            rune_reports: RuneReports::default(),
            pings: Vec::new(),
            prev_rune_ids: BTreeSet::new(),
            prev_lotus_growth_cycles: 0,
            pool_lotus_count: FxHashMap::default(),
            prev_lotuses_taken: FxHashMap::default(),
            prev_capturable_team: FxHashMap::default(),
            mega_creeps_emitted: [false; 2],
            paused_at_tick: None,
            pending_pause_by: None,
            active_pause_by: None,
            pause_economy: Vec::new(),
            pause_boundary_events: Vec::new(),
            shrine_readiness: ShrineReadinessTracker::default(),
            gathering: GatheringTracker::default(),
            action_phases: ActionPhaseTracker::default(),
            aggro: AggroTracker::default(),
            melee_attacks: MeleeAttackTracker::default(),
            lifecycle_jumps: LifecycleAndJumpTracker::default(),
            recaps: RecapTracker::default(),
            recent_cast_points: RecentCastPointTracker::default(),
            hook_tethers: MeatHookTetherTracker::default(),
            sight_block: dota_map_data().initial_sight_block.clone(),
            prev_sight_felled: Vec::new(),
            prev_sight_planted: Vec::new(),
            prev_felled_trees: Vec::new(),
            scan_touched: [false; 2],
            prev_scan_charges: [None; 2],
            prev_scan_next_in: [None; 2],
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
            showcase: None,
            post_game_emitted: false,
            file_info_match_id: None,
            file_info_winner: None,
            observed_winner: None,
            match_started: false,
            active_picks: Vec::new(),
            active_seats: Vec::new(),
            player_id_to_slot: FxHashMap::default(),
            recorded_cameras: [None; MAX_SEATS],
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
            return EntityId {
                idx: entity.index(),
                generation: entity.serial().max(1),
            };
        }
        let serial = entity.serial();
        if self.slot_serial[idx] != Some(serial) {
            self.slot_serial[idx] = Some(serial);
            self.slot_generation[idx] = self.slot_generation[idx].saturating_add(1).max(1);
        }
        EntityId {
            idx: entity.index(),
            generation: self.slot_generation[idx],
        }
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
        Some(EntityId {
            idx: ent_idx,
            generation,
        })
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
                }
                tables
                    .apply_message(msg, |table, idx| {
                        if let Some((effect, modifier)) = self.modifiers.observe(table, idx) {
                            self.source_events
                                .item_procs
                                .observe_modifier(effect, modifier);
                        }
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
                                    let name_path = ents.path(ent.class_id(), "m_szTeamname").ok();
                                    self.team_names[team_bucket(team)] = name_path
                                        .and_then(|path| match ent.get(&path) {
                                            Some(Value::String(bytes)) => {
                                                std::str::from_utf8(bytes).ok().map(str::to_owned)
                                            }
                                            _ => None,
                                        })
                                        .filter(|name| !name.is_empty());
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
                self.source_events.item_procs.observe(message, |handle| {
                    let ((x, y), _) =
                        projectile_body_position(entities.as_deref()?, &self.layouts, handle)?;
                    Some(source2_to_vec2(x, y))
                });
            }
            Message::SoundEventStart(message) => {
                self.source_events
                    .item_procs
                    .observe_sound(message, |index| {
                        entities
                            .as_deref()?
                            .get(index)
                            .filter(|entity| entity.is_active())
                            .map(Entity::handle)
                    });
            }
            Message::LocationPing(ping) => {
                if self.pings.len() < MAX_EVENTS_PER_BATCH
                    && let Some(ping) = PendingPing::from_message(ping, entities.as_deref())
                {
                    self.pings.push(ping);
                }
            }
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
                    self.projectiles.on_linear(
                        lp,
                        ents.server_tick(),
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
                        | ClassKind::PointVision => false,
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
            let idx = ent_idx as usize;
            let generation = *slot_gen.get(idx)?;
            if generation == 0 || slot_serial.get(idx).copied().flatten().is_none() {
                return None;
            }
            Some(EntityId {
                idx: ent_idx,
                generation,
            })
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
                resolve_unit_ability_slot(
                    slot,
                    actor_src,
                    ent_idx,
                    ab_id,
                    unit_ab_map,
                    unit_ab_id_map,
                    ab_map,
                )
            };
        let item_slot_of_entity =
            |slot: SlotId, actor_src: Option<u32>, ent_idx: u32| -> Option<(ItemSlot, ItemId)> {
                if ord.order_type == Some(dotadem::kinds::unit_orders::SET_ITEM_COMBINE_LOCK) {
                    let carrier = entities
                        .get(actor_src.or_else(|| hero_of_slot(slot).map(|hero| hero.0))?)?;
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
                    .or_else(|| it_map.get(&(slot, ent_idx)).copied())
                {
                    return Some(hit);
                }
                // Live same-tick fallback: an item purchased or picked up on the current tick
                // is already present in the carrier's `m_hItems` before `emit_snapshot` runs.
                let carrier_idx = actor_src.or_else(|| hero_of_slot(slot).map(|hero| hero.0))?;
                let carrier = entities.get(carrier_idx)?;
                let item_ent = entities.get(ent_idx).filter(|entity| entity.is_active())?;
                let item_handle = item_ent.handle();
                let layout = self.layouts.get(&carrier.class_id())?;
                let max_slots = if layout.kind == ClassKind::Courier {
                    dotaoss_proto::COURIER_ITEM_SLOTS
                } else {
                    16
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
                Some((ItemSlot(slot_idx as u8), item_id))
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
                .and_then(|layout| layout.pos.read_vec2(ent))
                .or_else(|| PosPaths::resolve(entities, ent.class_id()).read_vec2(ent))
        };
        let planted_tree_pos = |ent_idx: u32| -> Option<Vec2> {
            let ent = entities.get(ent_idx)?;
            if !ent.is_active() {
                return None;
            }
            if let Some(layout) = layouts.get(&ent.class_id()) {
                return (layout.kind == ClassKind::TempTree)
                    .then(|| layout.pos.read_vec2(ent))
                    .flatten();
            }
            let cls = entities.classes().get(ent.class_id())?.name();
            if cls != "CDOTA_TempTree" {
                return None;
            }
            PosPaths::resolve(entities, ent.class_id()).read_vec2(ent)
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
                        let path = entities.path(ent.class_id(), "m_iTeamNum").ok()?;
                        read_i32(ent, Some(&path)).and_then(team_from_dota)
                    })
                    .is_some_and(|team| team != Team::Neutral && team != seat.team)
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
            self.source_events.clear_pending();
            self.rune_pickups.clear();
            self.pings.clear();
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            let _ = self.orders.drain_scans();
            return Ok(());
        };
        let Some(gr_ent) = entities.by_handle(gr_handle) else {
            self.source_events.clear_pending();
            self.rune_pickups.clear();
            self.pings.clear();
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            let _ = self.orders.drain_scans();
            return Ok(());
        };

        let game_state = read_i32(gr_ent, self.gamerules.game_state.as_ref()).unwrap_or(0);
        self.current_game_state = game_state;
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
            self.source_events.clear_pending();
            self.rune_pickups.clear();
            self.pings.clear();
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            let _ = self.orders.drain_scans();
            return Ok(());
        } else if !matches!(
            game_state,
            DOTA_STATE_PRE_GAME | DOTA_STATE_GAME_IN_PROGRESS
        ) {
            self.last_now_secs = Some(now_secs);
            self.last_server_tick = Some(server_tick);
            self.source_events.clear_pending();
            self.rune_pickups.clear();
            self.pings.clear();
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            let _ = self.orders.drain_scans();
            return Ok(());
        }

        // Refresh player roster from CDOTA_PlayerResource.
        let Some(seats) = self.read_roster(entities) else {
            self.source_events.clear_pending();
            self.rune_pickups.clear();
            self.pings.clear();
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            let _ = self.orders.drain_scans();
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
            dotaoss_core::default_rules(dotaoss_core::map_of(dotaoss_core::DOTA_ID)).pregame_ticks;
        let horn_time = resolve_horn_time(
            game_start_time,
            state_transition_time,
            pregame_start_time,
            game_state,
            pregame_ticks,
        );
        let raw_dotaoss_tick = game_time_to_tick(now_secs, horn_time, pregame_ticks);

        // Ensure strictly increasing tick; emit `PauseChanged` on both pause entry and unpause
        // exit (matching `dotaoss_server`'s pause protocol) while preserving pause-legal orders and
        // combat-log purchases across paused ticks.
        if paused {
            if self.paused_at_tick.is_none() {
                if game_state == DOTA_STATE_GAME_IN_PROGRESS && pause_start > 0 {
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
                        resume_countdown_ticks: 0,
                        unpause_locked_ticks: 0,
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
                    resume_countdown_ticks: dotaoss_proto::PAUSE_RESUME_TICKS,
                    unpause_locked_ticks: 0,
                },
                writer,
            );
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
        view.skipped_ticks = self.step_scans(effective_tick, gr_ent, &view, &mut events);
        let tick_orders = self.orders.drain_tick();
        self.recent_cast_points
            .observe_orders(dotaoss_tick, &view, &tick_orders);
        self.aggro.observe_orders(dotaoss_tick, &view, &tick_orders);

        // Drain combat log entries for this tick.
        let mut attack_events = Vec::new();
        if !combat_log_buf.is_empty() || !self.pause_economy.is_empty() {
            let names = CombatLogNames::new(tables);
            let mut decoded_entries: Vec<CombatLogEntry<'_>> =
                std::mem::take(&mut self.pause_economy);
            for entry in combat_log_buf.entries().flatten() {
                decoded_entries.push(entry);
            }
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
            attack_events = self.project_combat_entries(
                &decoded_entries,
                &names,
                &self.died_structures_this_tick,
                &mut events,
            );
            let hero_entity_slot: FxHashMap<EntityId, (SlotId, Team)> = self
                .active_seats
                .iter()
                .filter_map(|seat| {
                    let &eid = self.hero_entity_id.get(&seat.slot)?;
                    Some((eid, (seat.slot, seat.team)))
                })
                .collect();
            enrich_ability_cast_events(
                &view,
                &self.recent_cast_points,
                &hero_entity_slot,
                &mut events,
            );
            combat_log_buf.clear();
        }
        let serials = &self.slot_serial;
        let generations = &self.slot_generation;
        self.source_events.item_procs.project_criticals(
            &view,
            |handle| replay_entity_id(handle, serials, generations),
            &attack_events,
            &mut events,
        );
        let hook_map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let hook_map_data = dota_map_data();
        let mut tethers = std::mem::take(&mut view.tethers);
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
                    &self.sight_block,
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
        self.aggro.observe_events(dotaoss_tick, &events);
        self.melee_attacks
            .detect(&view, &last_attack_times, &self.aggro, &mut events);
        self.aggro.observe_events(dotaoss_tick, &events);
        view.aggro = self.aggro.project(dotaoss_tick, &view, &tower_targets);
        self.recaps.attach_to_players(&mut view);
        let still_alive = |id: EntityId| {
            let index = id.idx as usize;
            let Some(entity) = entities.get(id.idx) else {
                return false;
            };
            if self.slot_serial.get(index).copied().flatten() != Some(entity.serial())
                || self.slot_generation.get(index).copied() != Some(id.generation)
            {
                return false;
            }
            self.layouts.get(&entity.class_id()).is_some_and(|layout| {
                read_u32(entity, layout.life_state.as_ref()).unwrap_or_default() == 0
                    && read_i32(entity, layout.hp.as_ref()).is_none_or(|hp| hp > 0)
            })
        };
        self.lifecycle_jumps
            .step(&view, dt_secs, still_alive, &mut events);
        let serials = &self.slot_serial;
        let generations = &self.slot_generation;
        let kits = &mut self.kit_cache;
        self.source_events.item_procs.project(
            &view,
            dt_ticks,
            |handle| replay_entity_id(handle, serials, generations),
            |handle| {
                let item = entities.by_handle(handle)?;
                let paths = kits.item_paths(entities, item.class_id());
                resolve_item_id(item, paths, entities, tables)
            },
            &mut events,
        );
        for ev in &events {
            match *ev {
                EventKind::ShrineActivated { unit, .. } => {
                    self.shrine_readiness.mark_consumed(unit);
                    self.gathering.reset(unit);
                    if let Some(u) = view.units.iter_mut().find(|u| u.id == unit) {
                        u.objective_ready = Some(dotaoss_proto::ObjectiveReadiness {
                            radiant: false,
                            dire: false,
                        });
                        u.gathering = None;
                    }
                }
                EventKind::LotusPlucked { pool, .. } => {
                    self.gathering.reset(pool);
                }
                _ => {}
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

        // Update high-level event stats & Roshan lair death tracking.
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
                    }
                }
                _ => {}
            }
        }

        self.last_emitted_tick = Some(dotaoss_tick);
        self.stats.last_tick = dotaoss_tick;

        let tick = BufferedTick {
            tick: dotaoss_tick,
            demo_tick,
            cameras: crate::camera::samples(
                entities,
                &self.controller_to_player_id,
                &self.player_id_to_slot,
            ),
            orders: tick_orders,
            side_facts,
            heard: self.project_pings(entities, &view),
            view,
            events,
            leaves: new_leaves,
        };
        self.admit_tick(tick, writer);
        Ok(())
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

    fn project_pings(&mut self, entities: &Entities, view: &WorldView) -> Vec<Heard> {
        let layouts = &self.layouts;
        let lookup = |handle: Handle| -> Option<(u32, Option<ClassKind>)> {
            let entity = entities.by_handle(handle)?;
            let kind = layouts
                .get(&entity.class_id())
                .map(|layout| layout.kind)
                .or_else(|| {
                    entities
                        .class_of(entity)
                        .map(|class| classify_class_name(class.name()))
                });
            Some((entity.index(), kind))
        };
        let pings = std::mem::take(&mut self.pings);
        self.project_pings_with_lookup(pings, view, lookup)
    }

    fn project_pings_with_lookup(
        &self,
        pings: Vec<PendingPing>,
        view: &WorldView,
        lookup: impl Fn(Handle) -> Option<(u32, Option<ClassKind>)>,
    ) -> Vec<Heard> {
        pings
            .into_iter()
            .filter_map(|ping| {
                let &slot = self.player_id_to_slot.get(&ping.player_id)?;
                let team = view.player(slot)?.team;
                let at = if let Some(handle) = ping.target {
                    let (ent_idx, class_kind) = lookup(handle)?;
                    if let Some(id) = self.peek_entity_id(ent_idx)
                        && let Some(unit) = view.unit(id)
                    {
                        if unit.team != team && !unit.seen_by.is_some_and(|seen| seen.by(team)) {
                            return None;
                        }
                        PingAt::Unit(id)
                    } else if matches!(
                        class_kind,
                        Some(
                            ClassKind::Ignore
                                | ClassKind::Rune
                                | ClassKind::GroundItem
                                | ClassKind::TempTree
                                | ClassKind::Additive
                        )
                    ) {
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
        let ctx = EventContext {
            hero_slot_by_key: &hero_slot_by_key,
            summon_owner_by_name: &summon_owner_by_name,
            structure_by_name_team: &structure_by_name_team,
            roshan_entity: self.roshan_entity,
            tormentor_entity: self.tormentor_entity,
            slot_from_player_id: &slot_from_player_id,
            units: &self.combat_units,
        };
        project_combat_log_batch(entries, names, &ctx, events)
    }

    /// What a pause's first frame holds that the frozen frames would lose: combat log deaths
    /// stamped between the last frame processed and the freeze, of a unit the state shows dead now
    /// (a hero, or a building that stood until the last frame), and the restorations stamped in the
    /// same stretch, which the healing ledger counts.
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
        let mut victims = BTreeSet::new();
        let mut death_times = BTreeSet::new();
        let mut entries = Vec::new();
        let mut buildings = Vec::new();
        let mut restored = Vec::new();
        let restorations: Vec<_> = batch
            .entries()
            .flatten()
            .filter(|entry| is_restoration_lost_at_freeze(entry, previous, freeze_tick))
            .collect();
        self.project_combat_entries(&restorations, &names, &BTreeSet::new(), &mut restored);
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
            let Some(unit) = self.freeze_death_victim(&entry, &names, entities, &victims) else {
                continue;
            };
            victims.insert(unit);
            death_times.insert(crate::events::combat_time(&entry));
            if entry.is_target_building == Some(true) {
                buildings.push((entry, unit));
            } else {
                entries.push(entry);
            }
        }
        if victims.is_empty() {
            return restored;
        }
        entries.extend(batch.entries().flatten().filter(|entry| {
            entry.kind.is_some_and(|kind| kind.0 == log::GOLD)
                && entry.gold_reason == Some(12)
                && death_times.contains(&crate::events::combat_time(entry))
        }));
        let mut deaths = Vec::new();
        self.project_combat_entries(&entries, &names, &victims, &mut deaths);
        // A name can stand for several buildings (`Filler`, `Tower4`): each entry settles the
        // very building found dead for it.
        for (entry, unit) in buildings {
            let died = BTreeSet::from([unit]);
            self.project_combat_entries(&[entry], &names, &died, &mut deaths);
        }
        deaths.retain(|event| deceased_unit(event).is_some_and(|unit| victims.contains(&unit)));
        deaths.append(&mut restored);
        deaths
    }

    /// The unit a death entry of the freeze frame speaks of, when the state corroborates it: a
    /// hero not yet marked dead, or a building of that name and side alive at the last frame, both
    /// with no health and a life state other than alive now. `claimed` are the units earlier
    /// entries of the same freeze settled.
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
            let serial = self.slot_serial.get(unit.idx as usize).copied().flatten()?;
            let body = entities
                .by_handle(Handle::new(unit.idx, serial))
                .filter(|e| e.is_active())?;
            let layout = self.layouts.get(&body.class_id())?;
            let kind_matches = !hero || matches!(layout.kind, ClassKind::Hero(_));
            (kind_matches
                && read_i32(body, layout.team.as_ref()).and_then(team_from_dota) == Some(team)
                && read_u32(body, layout.life_state.as_ref())? != 0
                && read_i32(body, layout.hp.as_ref())? <= 0)
                .then_some(unit)
        };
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
        if self.match_started {
            writer.record(&ReplayRecord::Msg(ServerMsg::PauseChanged { tick, pause }));
        } else {
            self.pregame_buffer.push(PregameItem::Pause { tick, pause });
        }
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
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart { info }));
        if let Some(showcase) = self.showcase.take() {
            showcase.record(writer);
        }
        for (team, name) in self.team_names.iter().enumerate() {
            if let Some(name) = name {
                writer.record_dota_team_name(team as u8, name.clone());
            }
        }
        for pick in &self.active_picks {
            let name = if self.anonymize_names {
                match pick.team {
                    Team::Radiant => format!("Radiant {}", pick.slot.0 + 1),
                    Team::Dire => format!("Dire {}", pick.slot.0.saturating_sub(4)),
                    Team::Neutral | Team::Demo => format!("Seat {}", pick.slot.0 + 1),
                }
            } else {
                format!("Player {}", pick.slot.0 + 1)
            };
            writer.record(&ReplayRecord::SeatName {
                slot: pick.slot,
                name,
                bot: false,
            });
        }
        self.match_started = true;

        let buffered = std::mem::take(&mut self.pregame_buffer);
        for item in buffered {
            match item {
                PregameItem::Tick(tick) => self.write_tick(*tick, writer),
                PregameItem::Pause { tick, pause } => {
                    writer.record(&ReplayRecord::Msg(ServerMsg::PauseChanged { tick, pause }));
                }
            }
        }
    }

    fn write_tick(&mut self, frame: BufferedTick, writer: &mut ReplayWriter) {
        let BufferedTick {
            tick,
            demo_tick,
            cameras,
            orders,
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
        if !orders.is_empty() {
            self.stats.order_batches_emitted += 1;
            self.stats.orders_emitted += orders.len() as u64;
            writer.record(&ReplayRecord::Orders { tick, orders });
        }
        for (slot, (previous, current)) in self.recorded_cameras.iter_mut().zip(cameras).enumerate()
        {
            if let Some(view) = current
                && Some(view) != *previous
            {
                *previous = Some(view);
                writer.record(&ReplayRecord::Camera {
                    tick,
                    slot: SlotId(slot as u8),
                    view,
                });
            }
        }
        // Keep the projection facts beside the snapshot they describe.
        if let Some(facts) = side_facts
            && !facts.is_empty()
        {
            writer.record(&ReplayRecord::SideFacts(facts));
        }
        self.stats.snapshots_emitted += 1;
        writer.record(&ReplayRecord::Msg(ServerMsg::Snapshot { view }));
        self.highlights.snapshot(demo_tick, tick, writer);
        self.stats.events_emitted += events.len() as u64;
        writer.record(&ReplayRecord::Msg(ServerMsg::Events { tick, events }));
        for line in heard {
            writer.record(&ReplayRecord::Heard(line));
        }
        for slot in leaves {
            self.stats.leaves_emitted += 1;
            writer.record(&ReplayRecord::Leave { tick, slot });
        }
    }

    fn finish_match(
        &mut self,
        entities: Option<&Entities>,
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
            duration,
            slots,
            leaves: self.leaves.clone(),
        };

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
        self.prev_teleports.clear();
        self.hero_died_at_secs.clear();
        self.source_events = SourceEvents::default();
        self.prev_bottled_rune.clear();
        self.rune_pickups.clear();
        self.rune_reports = RuneReports::default();
        self.pings.clear();
        self.prev_rune_ids.clear();
        self.prev_lotus_growth_cycles = 0;
        self.pool_lotus_count.clear();
        self.prev_lotuses_taken.clear();
        self.prev_capturable_team.clear();
        self.mega_creeps_emitted = [false; 2];
        self.paused_at_tick = None;
        self.pause_economy.clear();
        self.pause_boundary_events.clear();
        self.prev_felled_trees.clear();
        self.prev_sight_felled.clear();
        self.prev_sight_planted.clear();
        self.sight_block = dota_map_data().initial_sight_block.clone();
        self.hero_entity_id.clear();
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
        self.bottle_rune_since.clear();
        self.backpack_seen_items.clear();
        self.projectiles = ProjectileTracker::new();
        self.orders.clear();
        self.bag_sale_marks.clear();
        self.scan_touched = [false; 2];
        self.prev_scan_charges = [None; 2];
        self.prev_scan_next_in = [None; 2];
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
            seats.push(SeatInfo {
                slot: SlotId(if canonical_slots { ts } else { i } as u8),
                player_id: pid,
                team: Team::Radiant,
                team_slot: ts.min(TEAM_DATA_SLOTS - 1),
                hero,
                hero_handle,
            });
        }
        let rad_len = seats.len();
        for (i, (ts, pid, hero, hero_handle)) in dire.into_iter().enumerate() {
            seats.push(SeatInfo {
                slot: SlotId(if canonical_slots {
                    TEAM_DATA_SLOTS + ts
                } else {
                    rad_len + i
                } as u8),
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
    /// state-diff `EventKind`s, and newly abandoned seats.
    fn build_tick_state(
        &mut self,
        clock: SnapshotClock,
        dt_ticks: u32,
        entities: &Entities,
        tables: &StringTables,
        gr_ent: &Entity,
    ) -> TickBuildOutput {
        let SnapshotClock {
            dotaoss_tick,
            now_secs,
            dt_secs,
            horn_time,
        } = clock;
        let mut events: Vec<EventKind> = Vec::new();
        let mut new_leaves: Vec<SlotId> = Vec::new();

        // Keep the decoder's index order while excluding classes that cannot supply view rows.
        let active_entities: Vec<&Entity> = entities
            .iter()
            .filter(|e| e.is_active())
            .filter(|entity| {
                let class_id = entity.class_id();
                let layout = self
                    .layouts
                    .entry(class_id)
                    .or_insert_with(|| UnitClassLayout::resolve(entities, class_id));
                layout.class_name == "CDOTA_BaseNPC"
                    || !matches!(layout.kind, ClassKind::Ignore | ClassKind::PlayerController)
            })
            .collect();

        // First pass: map source entity index -> stable EntityId + team for all live units so
        // modifier casters, projectiles, and visibility lookups are 100% consistent.
        let mut live_unit_ids: FxHashMap<u32, EntityId> = FxHashMap::default();
        let mut handle_to_team: FxHashMap<u32, Team> = FxHashMap::default();
        let mut alive_reveal_handles: FxHashSet<u32> = FxHashSet::default();
        let mut handle_to_eid: FxHashMap<u32, EntityId> = FxHashMap::default();
        let mut illusion_origins = FxHashMap::default();
        let mut sight_markers = Vec::new();
        let entity_names_table = tables.by_name("EntityNames");
        let unit_names_table = tables.by_name("UnitNames");
        let name_idx_paths = std::mem::take(&mut self.name_idx_paths);
        let resolve_inflictor = |raw| {
            let handle = Handle::from_raw(raw);
            if !handle.is_valid() {
                return None;
            }
            let ability = entities.by_handle(handle)?;
            let class_id = ability.class_id() as usize;
            let path = {
                let mut cache = name_idx_paths.borrow_mut();
                if class_id >= cache.len() {
                    cache.resize(class_id + 1, None);
                }
                match cache[class_id] {
                    Some(p) => p,
                    None => {
                        let p = entities
                            .path(ability.class_id(), "m_pEntity.m_nameStringTableIndex")
                            .ok();
                        cache[class_id] = Some(p);
                        p
                    }
                }
            }?;
            let key = entity_name_in(ability, Some(&path), entity_names_table)?;
            let cat = catalogue();
            cat.item_by_key(key)
                .map(Inflictor::Item)
                .or_else(|| cat.ability_by_key(key).map(Inflictor::Ability))
        };
        for &ent in &active_entities {
            let idx = ent.index();
            let (
                layout_kind,
                team_path,
                life_state_path,
                name_idx,
                unit_name_st_idx,
                is_thinker_base,
            ) = {
                let Some(layout) = self.layouts.get(&ent.class_id()) else {
                    continue;
                };
                (
                    layout.kind,
                    layout.team,
                    layout.life_state,
                    layout.name_idx,
                    layout.unit_name_st_idx,
                    layout.class_name == "CDOTA_BaseNPC",
                )
            };
            if is_thinker_base {
                // Thinker entities (`CDOTA_BaseNPC`) carry caster/aura team for true-sight
                // reveals (Dust, Zeus Cloud, Lightning Bolt) and ground zones.
                if let Some(team) = read_i32(ent, team_path.as_ref()).and_then(team_from_dota) {
                    handle_to_team.insert(ent.handle().raw(), team);
                    alive_reveal_handles.insert(ent.handle().raw());
                }
                continue;
            }
            if matches!(layout_kind, ClassKind::Ignore | ClassKind::PlayerController) {
                continue;
            }
            if matches!(layout_kind, ClassKind::Additive | ClassKind::PointVision) {
                let additive_name = (layout_kind == ClassKind::Additive)
                    .then(|| {
                        unit_name_in(
                            ent,
                            unit_name_st_idx.as_ref(),
                            name_idx.as_ref(),
                            unit_names_table,
                            entity_names_table,
                        )
                    })
                    .flatten();
                if !is_combat_additive(additive_name) {
                    let remnant = additive_name == Some(STATIC_REMNANT_MARKER);
                    let grants_sight = layout_kind == ClassKind::PointVision
                        || additive_name.is_some_and(|name| POINT_VISION_ADDITIVES.contains(&name));
                    if grants_sight
                        && read_u32(ent, life_state_path.as_ref()).unwrap_or_default() == 0
                        && let Some(side) = read_i32(ent, team_path.as_ref())
                            .and_then(team_from_dota)
                            .and_then(dotaoss_core::side_index)
                        && let Some(layout) = self.layouts.get(&ent.class_id())
                        && let Some(pos) = layout.pos.read_vec2(ent)
                    {
                        // Spell actors can grant sight and parent effects without being combat units.
                        handle_to_team.insert(ent.handle().raw(), SCAN_TEAMS[side]);
                        alive_reveal_handles.insert(ent.handle().raw());
                        let [default_day, default_night] = if remnant {
                            let data =
                                &dotaoss_core::heroes::storm_spirit::data::STORM_SPIRIT_STATIC_REMNANT_V;
                            [
                                data.static_remnant_vision_radius_day.first().int(),
                                data.static_remnant_vision_radius_night.first().int(),
                            ]
                        } else {
                            [0; 2]
                        };
                        let day = read_i32(ent, layout.day_vision.as_ref())
                            .filter(|&radius| radius > 0)
                            .unwrap_or(default_day);
                        let night = read_i32(ent, layout.night_vision.as_ref())
                            .filter(|&radius| radius > 0)
                            .unwrap_or(default_night);
                        let state = layout
                            .unit_state64
                            .as_ref()
                            .and_then(|path| ent.u64(path))
                            .unwrap_or_default();
                        let flying = remnant
                            || state & (unit_state::FLYING | unit_state::FORCED_FLYING_VISION) != 0;
                        sight_markers.push((side, pos, [day, night], flying));
                    }
                    continue;
                }
            }
            if matches!(layout_kind, ClassKind::Hero(Some(_)))
                && !self
                    .active_seats
                    .iter()
                    .any(|seat| seat.hero_handle == Some(ent.handle()))
                && let Some((created_at, origin)) =
                    self.modifiers
                        .illusion_birth(ent.handle(), now_secs, tables, resolve_inflictor)
                && self.note_illusion_birth(ent.handle(), created_at)
                && let Some(origin) = origin
            {
                illusion_origins.insert(idx, origin);
            }
            let eid = self.entity_id(ent);
            let team = read_i32(ent, team_path.as_ref())
                .and_then(team_from_dota)
                .unwrap_or(Team::Neutral);
            handle_to_team.insert(ent.handle().raw(), team);
            if read_u32(ent, life_state_path.as_ref()).unwrap_or(0) == 0 {
                alive_reveal_handles.insert(ent.handle().raw());
            }
            if !matches!(
                layout_kind,
                ClassKind::GroundItem | ClassKind::Rune | ClassKind::TempTree
            ) {
                live_unit_ids.insert(idx, eid);
                handle_to_eid.insert(ent.handle().raw(), eid);
            }
        }

        let rad_ent = self.radiant_data.handle.and_then(|h| entities.by_handle(h));
        let dire_ent = self.dire_data.handle.and_then(|h| entities.by_handle(h));
        let spec_ent = self
            .spectator_data
            .handle
            .and_then(|h| entities.by_handle(h));
        let pr_ent = self
            .player_resource
            .handle
            .and_then(|h| entities.by_handle(h));

        // Map primary hero entity handle -> SeatInfo, and courier entity handle -> SeatInfo.
        let mut primary_hero_by_handle: FxHashMap<Handle, SeatInfo> = FxHashMap::default();
        let mut courier_by_handle: FxHashMap<Handle, SeatInfo> = FxHashMap::default();
        for seat in &self.active_seats {
            if let Some(h) = seat.hero_handle {
                primary_hero_by_handle.insert(h, *seat);
            }
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, rad_ent),
                Team::Dire => (&self.dire_data, dire_ent),
                Team::Neutral | Team::Demo => (&self.radiant_data, None),
            };
            if let Some(td) = td_ent
                && let Some(ch) = td_paths.courier_handle[seat.team_slot]
                    .as_ref()
                    .and_then(|p| td.handle_at(p))
                    .filter(|h| h.is_valid())
            {
                courier_by_handle.insert(ch, *seat);
            }
        }

        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let pregame_ticks = dotaoss_core::default_rules(map).pregame_ticks;
        let schedule = rules::Schedule {
            horn: pregame_ticks,
        };
        let base_night = dotaoss_core::time_of_day(dotaoss_tick, schedule).night;
        let ns_night =
            read_bool(gr_ent, self.gamerules.is_nightstalker_night.as_ref()).unwrap_or(false);
        let temp_night =
            read_bool(gr_ent, self.gamerules.is_temporary_night.as_ref()).unwrap_or(false);
        let temp_day = read_bool(gr_ent, self.gamerules.is_temporary_day.as_ref()).unwrap_or(false);
        let time_of_day_override = if temp_day {
            Some(TimeOfDayOverride::Day)
        } else if ns_night || temp_night {
            Some(TimeOfDayOverride::Night)
        } else {
            None
        };
        let is_night =
            time_of_day_override.map_or(base_night, |phase| phase == TimeOfDayOverride::Night);
        let map_data = dota_map_data();
        let mut current_alive_structures: BTreeSet<EntityId> = BTreeSet::new();

        // Per-seat state collected while visiting heroes and couriers.
        let mut dead_hero_kits: FxHashMap<SlotId, Kit> = FxHashMap::default();
        let mut dead_hero_level: FxHashMap<SlotId, u8> = FxHashMap::default();
        let mut hero_talents: BTreeMap<SlotId, dotaoss_proto::TalentView> = BTreeMap::new();
        let mut hero_upgrades: FxHashMap<SlotId, (dotaoss_proto::HeroUpgrades, bool)> =
            FxHashMap::default();
        let mut hero_is_dead: FxHashMap<SlotId, bool> = FxHashMap::default();
        let mut seat_respawn_ticks: FxHashMap<SlotId, u32> = FxHashMap::default();
        let mut seat_current_neutral: FxHashMap<SlotId, NeutralEquipmentView> =
            FxHashMap::default();
        let mut dead_courier_info: FxHashMap<SlotId, (Vec<Option<dotaoss_proto::ItemView>>, u32)> =
            FxHashMap::default();
        let mut seat_stash: FxHashMap<SlotId, Vec<Option<dotaoss_proto::ItemView>>> =
            FxHashMap::default();
        let mut seat_backpack: FxHashMap<SlotId, BackpackView> = FxHashMap::default();
        let mut seat_respawn_penalty: FxHashMap<SlotId, u32> = FxHashMap::default();
        let mut seat_bottled_rune: FxHashMap<SlotId, Option<RuneKind>> = FxHashMap::default();

        // Reset entity->slot caches for orders (rebuilt from live & dead units below).
        self.unit_ability_entity_map.clear();
        self.unit_ability_id_map.clear();
        self.ability_entity_map.clear();
        self.unit_item_entity_map.clear();
        self.item_entity_map.clear();

        let mut units: Vec<UnitView> = Vec::new();
        let mut units_by_src_idx: FxHashMap<u32, (EntityId, (f64, f64), usize)> =
            FxHashMap::default();
        let mut loot: Vec<LootView> = Vec::new();
        let mut loot_by_src_idx: FxHashMap<u32, EntityId> = FxHashMap::default();
        let mut runes: Vec<RuneView> = Vec::new();
        let mut pools: Vec<PoolView> = Vec::new();
        let mut planted_trees: Vec<Vec2> = Vec::new();
        let mut planted_tree_states: Vec<PlantedTreeView> = Vec::new();

        // Determine which units will actually appear in `view.units` FIRST, so modifier casters
        // are guaranteed to reference only visible units in `view.units`!
        let mut candidate_units = Vec::new();
        let mut live_creeps = FxHashSet::default();
        for &ent in &active_entities {
            let idx = ent.index();
            let handle = ent.handle();
            let Some(layout) = self.layouts.get(&ent.class_id()) else {
                continue;
            };
            if !has_spawned(ent, layout, &mut self.drawn_creeps, &mut live_creeps) {
                continue;
            }
            match layout.kind {
                ClassKind::Ignore | ClassKind::PlayerController => continue,
                ClassKind::GroundItem
                | ClassKind::Rune
                | ClassKind::TempTree
                | ClassKind::PointVision => continue,
                ClassKind::Additive if !live_unit_ids.contains_key(&idx) => continue,
                _ => {}
            }
            let life_state = read_u32(ent, layout.life_state.as_ref()).unwrap_or(0);
            let effects_bits = read_u32(ent, layout.effects.as_ref()).unwrap_or(0);
            let state64 = layout
                .unit_state64
                .as_ref()
                .and_then(|p| ent.u64(p))
                .unwrap_or(0);
            let max_hp = read_i32(ent, layout.max_hp.as_ref()).unwrap_or(0);
            let is_primary_hero = primary_hero_by_handle.contains_key(&handle);
            let is_courier = courier_by_handle.contains_key(&handle);

            // Check hero / courier alive status.
            if is_primary_hero {
                let seat = primary_hero_by_handle[&handle];
                let eid = live_unit_ids[&idx];
                self.hero_entity_id.insert(seat.slot, eid);
                if let Some(def) = dotaoss_core::hero_def(seat.hero) {
                    self.hero_key_map
                        .insert(def.key, (seat.slot, eid, seat.team));
                }
                let respawn_secs = pr_ent
                    .and_then(|pr| {
                        read_i32(
                            pr,
                            self.player_resource.respawn_secs[seat.player_id].as_ref(),
                        )
                    })
                    .unwrap_or(0);
                let dead = life_state != 0 || respawn_secs > 0;
                hero_is_dead.insert(seat.slot, dead);
                if dead {
                    if let Some(level) = read_u32(ent, layout.level.as_ref())
                        .and_then(|level| u8::try_from(level).ok())
                    {
                        observe_hero_level(
                            &mut self.prev_hero_level,
                            seat.slot,
                            eid,
                            level,
                            false,
                            &mut events,
                        );
                    }
                    self.hero_died_at_secs.entry(seat.slot).or_insert(now_secs);
                    let rt = read_f32(ent, layout.respawn_time.as_ref()).unwrap_or(0.0);
                    if rt > 0.0 {
                        seat_respawn_ticks.insert(seat.slot, deadline_to_ticks_left(rt, now_secs));
                    }
                    continue;
                }
                self.hero_died_at_secs.remove(&seat.slot);
            } else if is_courier {
                let respawn_time = read_f32(ent, layout.respawn_time.as_ref()).unwrap_or(0.0);
                let respawn_ticks = deadline_to_ticks_left(respawn_time, now_secs);
                if life_state != 0 || respawn_ticks > 0 {
                    continue;
                }
            } else {
                // Keep the sheets of live actors during banishment. Hidden helpers are not
                // actor rows. Objectives and tactical summons also have zero-HP representations.
                if life_state != 0 {
                    continue;
                }
                if !matches!(
                    layout.kind,
                    ClassKind::Shrine
                        | ClassKind::LotusPool
                        | ClassKind::TwinGate
                        | ClassKind::Watcher
                        | ClassKind::Outpost
                ) && !is_exempt_tactical_summon(&layout.class_name)
                    && (max_hp <= 0
                        || (!can_hide_world_body(layout)
                            && (effects_bits & unit_state::EF_NODRAW != 0
                                || state64 & unit_state::OUT_OF_GAME != 0)))
                {
                    continue;
                }
                // Pre-allocated dormant hero dummy entities (notably Monkey King's Wukong's
                // Command soldiers before casting) stand alive with `EF_NODRAW | OUT_OF_GAME`
                // and `modifier_monkey_king_fur_army_soldier_hidden` from Level 1.
                if matches!(layout.kind, ClassKind::Hero(_))
                    && (self
                        .modifiers
                        .has_mk_hidden_soldier(idx, handle.raw(), now_secs, tables)
                        || (effects_bits & unit_state::EF_NODRAW != 0
                            && state64 & unit_state::OUT_OF_GAME != 0
                            && state64 & unit_state::INVULNERABLE != 0
                            && state64 & unit_state::UNTARGETABLE != 0
                            && !self
                                .modifiers
                                .unit_flags(idx, handle.raw(), now_secs, tables)
                                .banish_nodraw_exempt))
                {
                    continue;
                }
            }
            if let Some(source_pos) = layout.pos.read_source2(ent) {
                candidate_units.push((ent, source_pos, effects_bits, state64, max_hp));
            }
        }

        self.drawn_creeps
            .retain(|handle| live_creeps.contains(handle));

        // Truncate candidate units to `MAX_VIEW_UNITS` BEFORE building the visible unit sets so
        // modifier casters, teleports, and spirits never reference a truncated unit.
        candidate_units.truncate(MAX_VIEW_UNITS);
        let (visible_unit_set, visible_handle_set) = build_visible_unit_sets(
            candidate_units
                .iter()
                .map(|&(ent, ..)| (ent.index(), ent.handle().raw())),
            &live_unit_ids,
            MAX_VIEW_UNITS,
        );

        // Extract dead hero kits & dead courier bags for seats whose hero/courier did not stand.
        let pid_to_slot_snap = self.player_id_to_slot.clone();
        let pid_lookup = |pid: i32| pid_to_slot_snap.get(&pid).copied();

        for seat in self.active_seats.clone() {
            if hero_is_dead.get(&seat.slot).copied().unwrap_or(false)
                && let Some(h_handle) = seat.hero_handle
                && let Some(ent) = entities.by_handle(h_handle)
                && let Some(layout) = self.layouts.get(&ent.class_id())
            {
                let h_idx = ent.index();
                let ab_pts = read_i32(ent, layout.ability_points.as_ref()).unwrap_or(0);
                let hero_level = read_u32(ent, layout.level.as_ref())
                    .filter(|&l| l > 0)
                    .or_else(|| {
                        pr_ent.and_then(|pr| {
                            read_u32(pr, self.player_resource.level[seat.player_id].as_ref())
                        })
                    })
                    .unwrap_or(1)
                    .clamp(1, 30) as u8;
                dead_hero_level.insert(seat.slot, hero_level);
                let mod_flags =
                    self.modifiers
                        .unit_flags(h_idx, ent.handle().raw(), now_secs, tables);
                let s2_reincarnating =
                    read_bool(ent, layout.reincarnating.as_ref()).unwrap_or(false);
                let pen_secs = read_f32(ent, layout.respawn_penalty.as_ref()).unwrap_or(0.0);
                if pen_secs > 0.0 {
                    seat_respawn_penalty.insert(seat.slot, secs_to_ticks(pen_secs));
                }
                hero_upgrades.insert(seat.slot, (mod_flags.upgrades, mod_flags.scepter_active));
                let died_at = self.hero_died_at_secs.get(&seat.slot).copied();
                let mut kit_snap = read_hero_kit(
                    ent,
                    seat.hero,
                    seat.slot,
                    hero_level,
                    ab_pts,
                    true,
                    died_at,
                    mod_flags,
                    &layout.abilities,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.bottle_rune_since,
                    &mut self.backpack_seen_items,
                );
                self.stats.items_mapped += kit_snap.items_mapped;
                self.stats.items_unmapped += kit_snap.items_unmapped;
                self.stats.abilities_mapped += kit_snap.abilities_mapped;
                self.stats.abilities_unmapped += kit_snap.abilities_unmapped;
                if let Some(option) = observe_scepter_choice(
                    &mut self.scepter_choices,
                    (seat.slot, seat.hero),
                    (
                        read_i32(ent, layout.total_ability_points.as_ref()).unwrap_or(0),
                        ab_pts,
                    ),
                    &mut kit_snap,
                ) {
                    self.orders
                        .push_synthetic(seat.slot, scepter_choice_order(option));
                    self.stats.orders.total_messages += 1;
                    self.stats.orders.record_mapped("CHOOSE_UPGRADE_SYNTH");
                }
                for (ab_ent, ab_slot) in kit_snap.ability_entity_to_slot {
                    self.unit_ability_entity_map
                        .insert((h_idx, ab_ent), (AbilitySlot(ab_slot), false));
                    self.ability_entity_map
                        .insert((seat.slot, ab_ent), (AbilitySlot(ab_slot), false));
                }
                for (slot_idx, ab) in kit_snap.abilities.iter().enumerate() {
                    self.unit_ability_id_map
                        .entry((h_idx, ab.id))
                        .or_insert((AbilitySlot(slot_idx as u8), false));
                }
                for (it_ent, it_slot, it_id) in kit_snap.item_entity_to_slot {
                    self.unit_item_entity_map
                        .insert((h_idx, it_ent), (ItemSlot(it_slot), it_id));
                    self.item_entity_map
                        .insert((seat.slot, it_ent), (ItemSlot(it_slot), it_id));
                }
                // Preserve stash & backpack even while the hero is dead!
                seat_bottled_rune.insert(
                    seat.slot,
                    find_bottled_rune(&kit_snap.items, &kit_snap.stash),
                );
                seat_stash.insert(seat.slot, kit_snap.stash);
                if let Some(bp) = kit_snap.backpack {
                    seat_backpack.insert(seat.slot, bp);
                }
                hero_talents.insert(seat.slot, kit_snap.talents);
                if let Some(ns) = kit_snap.neutral {
                    seat_current_neutral.insert(seat.slot, ns);
                }
                dead_hero_kits.insert(
                    seat.slot,
                    Kit {
                        abilities: kit_snap.abilities,
                        items: kit_snap.items,
                        town_portal: kit_snap.town_portal,
                        sellable_slots: kit_snap.sellable_slots,
                        reincarnating: mod_flags.reincarnating || s2_reincarnating,
                        neutral: kit_snap.neutral,
                        max_hp: read_i32(ent, layout.max_hp.as_ref()).unwrap_or(0).max(0),
                        max_mana: read_f32(ent, layout.max_mana.as_ref())
                            .unwrap_or(0.0)
                            .max(0.0) as i32,
                        recap: None,
                    },
                );
            }
        }

        for (&c_handle, &seat) in &courier_by_handle {
            if visible_handle_set.contains_key(&c_handle.raw()) {
                continue;
            }
            if let Some(ent) = entities.by_handle(c_handle)
                && let Some(layout) = self.layouts.get(&ent.class_id())
            {
                let respawn_time = read_f32(ent, layout.respawn_time.as_ref()).unwrap_or(0.0);
                let respawn_ticks = deadline_to_ticks_left(respawn_time, now_secs).max(1);
                let ckit = read_courier_kit(
                    ent,
                    seat.slot,
                    &layout.abilities,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.bottle_rune_since,
                );
                self.stats.items_mapped += ckit.items_mapped;
                self.stats.items_unmapped += ckit.items_unmapped;
                self.stats.abilities_mapped += ckit.abilities_mapped;
                self.stats.abilities_unmapped += ckit.abilities_unmapped;
                dead_courier_info.insert(seat.slot, (ckit.items, respawn_ticks));
            }
        }

        let has_modifier = |entity: &Entity, name| {
            self.modifiers
                .for_entity(entity.index(), entity.handle().raw())
                .any(|modifier| {
                    self.modifiers.modifier_name(modifier, tables) == Some(name)
                        && !modifier.is_expired(now_secs)
                })
        };
        // Build `UnitView` for every live standing unit.
        let mut stat_modifiers = Vec::new();
        let mut tether_links = Vec::new();
        let mut side_images: Vec<(EntityId, EntityId)> = Vec::new();
        let mut tower_targets: FxHashMap<EntityId, EntityId> = FxHashMap::default();
        let mut last_attack_times: FxHashMap<EntityId, f32> = FxHashMap::default();
        let mut meat_hook_caught: Vec<(EntityId, EntityId)> = Vec::new();
        let mut astral_spirits = Vec::new();
        let owner_body = |entity: &Entity, layout: &UnitClassLayout| {
            [layout.owner_npc.as_ref(), layout.owner_entity.as_ref()]
                .into_iter()
                .flatten()
                .filter_map(|path| entity.handle_at(path))
                .filter_map(|owner_handle| entities.by_handle(owner_handle))
                .find(|owner| {
                    self.layouts
                        .get(&owner.class_id())
                        .is_some_and(|layout| matches!(layout.kind, ClassKind::Hero(_)))
                })
        };
        let mut geomancy_groups = FxHashMap::<SlotId, u8>::default();
        for &(meepo, (x, y), _, state, _) in &candidate_units {
            let Some(layout) = self.layouts.get(&meepo.class_id()) else {
                continue;
            };
            if layout.kind != ClassKind::Hero(Some(HeroId::MEEPO))
                || state & (unit_state::PASSIVES_DISABLED | unit_state::OUT_OF_GAME) != 0
                || !has_modifier(meepo, "modifier_meepo_geomancy")
                || has_modifier(meepo, "modifier_illusion")
                || dota_map_data().in_water(source2_to_vec2(x, y))
            {
                continue;
            }
            if let Some(slot) = self
                .resolve_unit_owner(
                    meepo,
                    layout,
                    &primary_hero_by_handle,
                    handle_to_team[&meepo.handle().raw()],
                )
                .or_else(|| {
                    primary_hero_by_handle
                        .get(&meepo.handle())
                        .map(|seat| seat.slot)
                })
            {
                let count = geomancy_groups.entry(slot).or_default();
                *count = count.saturating_add(1);
            }
        }
        let mut roshan_interrupts = None;
        for (ent, (sx, sy), effects_bits, state64, max_hp) in candidate_units {
            if units.len() >= MAX_VIEW_UNITS {
                break;
            }
            let idx = ent.index();
            let handle = ent.handle();
            let Some(layout) = self.layouts.get(&ent.class_id()) else {
                continue;
            };
            let base = *self
                .unit_stats
                .entry(idx)
                .or_insert_with(|| UnitStats::read(ent, layout));
            let pos = source2_to_vec2(sx, sy);
            let facing = layout.pos.read_facing(ent);
            let eid = visible_unit_set[&idx];
            let team = handle_to_team[&handle.raw()];
            let ent_name = entity_name_in(ent, layout.name_idx.as_ref(), entity_names_table);
            let npc_name = unit_name_in(
                ent,
                layout.unit_name_st_idx.as_ref(),
                layout.name_idx.as_ref(),
                unit_names_table,
                entity_names_table,
            );

            // Classify UnitKind + hero/neutral/owner/creep_tier.
            let mut hero_opt: Option<HeroId> = None;
            let mut neutral_opt: Option<NeutralId> = None;
            let mut owner_opt: Option<SlotId> = None;
            let mut creep_tier: Option<CreepTier> = None;
            let mut is_primary_hero = false;
            let mut is_illusion_body = false;
            let mut hero_is_clone_flag = false;
            let mut hero_is_phantom_flag = false;
            let mut hero_same_owner_pick = false;
            let mut hero_same_owner_team = false;

            let unit_kind = match layout.kind {
                ClassKind::Hero(hero_from_cls) => {
                    if let Some(&seat) = primary_hero_by_handle.get(&handle) {
                        is_primary_hero = true;
                        hero_opt = Some(seat.hero);
                        owner_opt = Some(seat.slot);
                    } else {
                        // Illusion, clone (Meepo / Tempest Double / Dazzle Soul), or cross-hero replica.
                        owner_opt =
                            self.resolve_unit_owner(ent, layout, &primary_hero_by_handle, team);
                        let actual_hero = hero_from_cls
                            .or_else(|| ent_name.and_then(|n| catalogue().hero_by_name(n)));
                        let owner_pick = owner_opt
                            .and_then(|s| self.active_picks.iter().find(|p| p.slot == s).copied());
                        hero_same_owner_team = owner_pick.is_some_and(|p| p.team == team);
                        hero_same_owner_pick = owner_pick.is_some_and(|p| {
                            p.team == team && actual_hero.is_none_or(|h| h == p.hero)
                        });
                        hero_opt = actual_hero.or_else(|| owner_pick.map(|p| p.hero));
                        hero_is_phantom_flag =
                            read_bool(ent, layout.is_phantom.as_ref()).unwrap_or(false);
                        hero_is_clone_flag =
                            read_bool(ent, layout.is_clone.as_ref()).unwrap_or(false);
                        is_illusion_body = true;
                    }
                    UnitKind::Hero
                }
                ClassKind::Courier => {
                    owner_opt = courier_by_handle.get(&handle).map(|s| s.slot).or_else(|| {
                        self.resolve_unit_owner(ent, layout, &primary_hero_by_handle, team)
                    });
                    UnitKind::Courier
                }
                ClassKind::SpiritBear => {
                    if team != Team::Neutral {
                        owner_opt =
                            self.resolve_unit_owner(ent, layout, &primary_hero_by_handle, team);
                    }
                    UnitKind::CreepHero
                }
                ClassKind::LaneCreep => {
                    if team != Team::Neutral {
                        owner_opt =
                            self.resolve_unit_owner(ent, layout, &primary_hero_by_handle, team);
                    }
                    let name = npc_name.unwrap_or("");
                    creep_tier = Some(if name.contains("upgraded_mega") {
                        CreepTier::Mega
                    } else if name.contains("upgraded") {
                        CreepTier::Super
                    } else {
                        CreepTier::Normal
                    });
                    if name.contains("flagbearer") {
                        UnitKind::CreepFlagbearer
                    } else if name.contains("ranged") || base.attack_cap.unwrap_or(1) == 2 {
                        UnitKind::CreepRanged
                    } else {
                        UnitKind::CreepMelee
                    }
                }
                ClassKind::SiegeCreep => {
                    if team != Team::Neutral {
                        owner_opt =
                            self.resolve_unit_owner(ent, layout, &primary_hero_by_handle, team);
                    }
                    creep_tier = Some(CreepTier::Normal);
                    UnitKind::CreepSiege
                }
                ClassKind::NeutralCreep => {
                    if team != Team::Neutral {
                        owner_opt =
                            self.resolve_unit_owner(ent, layout, &primary_hero_by_handle, team);
                    }
                    if let Some(name) = npc_name {
                        let base_key = name.strip_suffix("_gold").unwrap_or(name);
                        if let Some(nid) = catalogue().neutral_by_key(base_key) {
                            neutral_opt = Some(nid);
                            self.stats.neutrals_mapped += 1;
                        } else if team == Team::Neutral {
                            // Only count actual neutral-team creeps as unmapped neutrals;
                            // hero summons like Lycan wolves (`npc_dota_lycan_wolf*`) reuse
                            // `CDOTA_BaseNPC_Creep_Neutral` on Radiant/Dire.
                            self.stats.neutrals_unmapped += 1;
                        }
                    }
                    if neutral_opt.is_none() && team != Team::Neutral {
                        summoned_kind(&layout.class_name, npc_name)
                    } else {
                        UnitKind::CreepNeutral
                    }
                }
                ClassKind::WardObserver => UnitKind::Ward,
                ClassKind::WardSentry => UnitKind::WardSentry,
                ClassKind::Tower => UnitKind::Tower,
                ClassKind::Barracks => UnitKind::Barracks,
                ClassKind::Ancient => UnitKind::Ancient,
                ClassKind::Fountain => UnitKind::Fountain,
                ClassKind::Filler => UnitKind::Filler,
                ClassKind::Outpost => UnitKind::Outpost,
                ClassKind::Watcher => UnitKind::Watcher,
                ClassKind::Shrine => UnitKind::Shrine,
                ClassKind::LotusPool => UnitKind::LotusPool,
                ClassKind::TwinGate => UnitKind::TwinGate,
                ClassKind::Roshan => {
                    self.roshan_entity = Some(eid);
                    UnitKind::Roshan
                }
                ClassKind::Banner => UnitKind::Banner,
                ClassKind::Tormentor => {
                    self.tormentor_entity = Some(eid);
                    UnitKind::Tormentor
                }
                ClassKind::Summon => {
                    if team != Team::Neutral {
                        owner_opt =
                            self.resolve_unit_owner(ent, layout, &primary_hero_by_handle, team);
                    }
                    if !is_known_summon_class(&layout.class_name) {
                        *self
                            .stats
                            .unmapped_unit_classes
                            .entry(layout.class_name.clone())
                            .or_insert(0) += 1;
                    }
                    if npc_name == Some(DEFAULT_ZEALOT) {
                        creep_tier = Some(CreepTier::Normal);
                        UnitKind::CreepMelee
                    } else {
                        summoned_kind(&layout.class_name, npc_name)
                    }
                }
                ClassKind::Additive => {
                    if team != Team::Neutral {
                        owner_opt =
                            self.resolve_unit_owner(ent, layout, &primary_hero_by_handle, team);
                    }
                    summoned_kind(&layout.class_name, npc_name)
                }
                _ => continue,
            };

            // Track owned non-hero combat units (Spirit Bear, summons, wards, dominated creeps)
            // so combat-log damage/kills from their NPC template name attribute to the owning hero.
            if !is_primary_hero
                && unit_kind != UnitKind::Hero
                && let Some(owner_slot) = owner_opt
                && let Some(&hero_eid) = self.hero_entity_id.get(&owner_slot)
                && let Some(name) = npc_name
                && matches!(team, Team::Radiant | Team::Dire)
            {
                let bucket = &mut self.summon_owner_map[team_bucket(team)];
                if let Some(slot) = bucket.get_mut(name) {
                    *slot = (owner_slot, hero_eid, team);
                } else {
                    bucket.insert(name.to_owned(), (owner_slot, hero_eid, team));
                }
            }
            // Emit `EventKind::MegaCreeps` once per side when its first Mega creep spawns.
            if creep_tier == Some(CreepTier::Mega)
                && let Some(side_idx) = dotaoss_core::side_index(team)
                && !self.mega_creeps_emitted[side_idx]
                && events.len() < MAX_EVENTS_PER_BATCH
            {
                self.mega_creeps_emitted[side_idx] = true;
                events.push(EventKind::MegaCreeps { team });
            }
            // Emit `EventKind::Captured` when an Outpost or Watcher changes owning team.
            let lit_for = read_i32(ent, layout.watcher_fow_team.as_ref())
                .and_then(team_from_dota)
                .filter(|&side| side != Team::Neutral);
            if matches!(unit_kind, UnitKind::Outpost | UnitKind::Watcher) {
                let team = if unit_kind == UnitKind::Watcher {
                    lit_for.unwrap_or(Team::Neutral)
                } else {
                    team
                };
                let prev_team = self.prev_capturable_team.insert(eid, team);
                if let Some(prev) = prev_team
                    && prev != team
                    && matches!(team, Team::Radiant | Team::Dire)
                    && events.len() < MAX_EVENTS_PER_BATCH
                {
                    events.push(EventKind::Captured {
                        unit: eid,
                        team,
                        by: None,
                    });
                }
            }

            // Remember buildings by NPC template name (`npc_dota_goodguys_tower1_top`, matching
            // `CombatLogNames`) as well as `EntityNames` (`dota_goodguys_tower1_top`) so combat
            // log `StructureDestroyed` and structure `Damaged` events resolve 1:1 to exact IDs,
            // including duplicate names (`Tower4`, `Filler`).
            if dotaoss_core::kind_def(unit_kind).structure {
                current_alive_structures.insert(eid);
                let bucket = &mut self.structure_index[team_bucket(team)];
                let mut record_struct = |name: &str| {
                    if let Some(list) = bucket.get_mut(name) {
                        if let Some(existing) = list.iter_mut().find(|(id, _, _)| *id == eid) {
                            *existing = (eid, unit_kind, pos);
                        } else {
                            list.push((eid, unit_kind, pos));
                        }
                    } else {
                        bucket.insert(name.to_owned(), vec![(eid, unit_kind, pos)]);
                    }
                };
                if let Some(name) = npc_name {
                    record_struct(name);
                }
                if let Some(name) = ent_name {
                    record_struct(name);
                }
            }

            let mut mod_flags =
                self.modifiers
                    .unit_flags(idx, ent.handle().raw(), now_secs, tables);
            mod_flags.passives_disabled = state64 & unit_state::PASSIVES_DISABLED != 0;

            let level = read_u32(ent, layout.level.as_ref())
                .unwrap_or(0)
                .min(u32::from(u8::MAX)) as u8;

            // Read abilities, items, talents, cast/channel for heroes, clones, illusions,
            // couriers, Spirit Bear, summons, and dominated neutrals.
            let mut abilities = Vec::new();
            let mut items = Vec::new();
            let mut town_portal = None;
            let mut cast = None;
            let mut cast_elapsed = None;
            let mut channel = None;
            let mut active_item = None;
            let mut item_channel_elapsed = None;
            let mut hero_neutral_snap: Option<NeutralEquipmentView> = None;
            let mut hero_learned_talents: Option<Talents> = None;

            if is_primary_hero && let (Some(slot), Some(hid)) = (owner_opt, hero_opt) {
                let ab_pts = read_i32(ent, layout.ability_points.as_ref()).unwrap_or(0);
                let pen_secs = read_f32(ent, layout.respawn_penalty.as_ref()).unwrap_or(0.0);
                if pen_secs > 0.0 {
                    seat_respawn_penalty.insert(slot, secs_to_ticks(pen_secs));
                }
                hero_upgrades.insert(slot, (mod_flags.upgrades, mod_flags.scepter_active));

                // Emit LevelUp event if hero levelled up cleanly while alive.
                observe_hero_level(
                    &mut self.prev_hero_level,
                    slot,
                    eid,
                    level,
                    true,
                    &mut events,
                );

                let mut kit_snap = read_hero_kit(
                    ent,
                    hid,
                    slot,
                    level.clamp(1, 30),
                    ab_pts,
                    true,
                    None,
                    mod_flags,
                    &layout.abilities,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.bottle_rune_since,
                    &mut self.backpack_seen_items,
                );
                self.stats.items_mapped += kit_snap.items_mapped;
                self.stats.items_unmapped += kit_snap.items_unmapped;
                self.stats.abilities_mapped += kit_snap.abilities_mapped;
                self.stats.abilities_unmapped += kit_snap.abilities_unmapped;
                if let Some(option) = observe_scepter_choice(
                    &mut self.scepter_choices,
                    (slot, hid),
                    (
                        read_i32(ent, layout.total_ability_points.as_ref()).unwrap_or(0),
                        ab_pts,
                    ),
                    &mut kit_snap,
                ) {
                    self.orders
                        .push_synthetic(slot, scepter_choice_order(option));
                    self.stats.orders.total_messages += 1;
                    self.stats.orders.record_mapped("CHOOSE_UPGRADE_SYNTH");
                }
                for (ab_ent, ab_slot) in kit_snap.ability_entity_to_slot {
                    self.unit_ability_entity_map
                        .insert((idx, ab_ent), (AbilitySlot(ab_slot), false));
                    self.ability_entity_map
                        .insert((slot, ab_ent), (AbilitySlot(ab_slot), false));
                }
                for (slot_idx, ab) in kit_snap.abilities.iter().enumerate() {
                    self.unit_ability_id_map
                        .entry((idx, ab.id))
                        .or_insert((AbilitySlot(slot_idx as u8), false));
                }
                for (it_ent, it_slot, it_id) in kit_snap.item_entity_to_slot {
                    self.unit_item_entity_map
                        .insert((idx, it_ent), (ItemSlot(it_slot), it_id));
                    self.item_entity_map
                        .insert((slot, it_ent), (ItemSlot(it_slot), it_id));
                }
                abilities = kit_snap.abilities;
                items = kit_snap.items;
                seat_bottled_rune.insert(slot, find_bottled_rune(&items, &kit_snap.stash));
                seat_stash.insert(slot, kit_snap.stash);
                if let Some(bp) = kit_snap.backpack {
                    seat_backpack.insert(slot, bp);
                }
                town_portal = kit_snap.town_portal;
                cast = kit_snap.active_cast;
                cast_elapsed = kit_snap.active_cast_elapsed;
                if let Some(c) = cast
                    && let Some(ab) = c.ability
                {
                    self.orders.note_linear_cast(eid, ab);
                }
                channel = kit_snap.active_channel;
                active_item = kit_snap.active_item;
                item_channel_elapsed = kit_snap.active_item_channel_elapsed;
                hero_neutral_snap = kit_snap.neutral;
                if let Some(ns) = kit_snap.neutral {
                    seat_current_neutral.insert(slot, ns);
                }
                hero_learned_talents = Some(kit_snap.talents.learned);
                hero_talents.insert(slot, kit_snap.talents);
            } else if unit_kind == UnitKind::Hero
                && let Some(hid) = hero_opt
            {
                // Clone (Meepo / Tempest Double) or Illusion: read its snapshotted kit without
                // claiming skill-point learnability or mutating the primary hero's seat state.
                let kit_slot = owner_opt.unwrap_or(SlotId(0));
                let kit_snap = read_hero_kit(
                    ent,
                    hid,
                    kit_slot,
                    level.clamp(1, 30),
                    0,
                    false,
                    None,
                    mod_flags,
                    &layout.abilities,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.bottle_rune_since,
                    &mut self.backpack_seen_items,
                );
                self.stats.items_mapped += kit_snap.items_mapped;
                self.stats.items_unmapped += kit_snap.items_unmapped;
                self.stats.abilities_mapped += kit_snap.abilities_mapped;
                self.stats.abilities_unmapped += kit_snap.abilities_unmapped;
                for (ab_ent, ab_slot) in kit_snap.ability_entity_to_slot {
                    self.unit_ability_entity_map
                        .insert((idx, ab_ent), (AbilitySlot(ab_slot), false));
                }
                for (slot_idx, ab) in kit_snap.abilities.iter().enumerate() {
                    self.unit_ability_id_map
                        .entry((idx, ab.id))
                        .or_insert((AbilitySlot(slot_idx as u8), false));
                }
                for (it_ent, it_slot, it_id) in kit_snap.item_entity_to_slot {
                    self.unit_item_entity_map
                        .insert((idx, it_ent), (ItemSlot(it_slot), it_id));
                }
                abilities = kit_snap.abilities;
                items = kit_snap.items;
                town_portal = kit_snap.town_portal;
                cast = kit_snap.active_cast;
                cast_elapsed = kit_snap.active_cast_elapsed;
                channel = kit_snap.active_channel;
                active_item = kit_snap.active_item;
                item_channel_elapsed = kit_snap.active_item_channel_elapsed;
                hero_neutral_snap = kit_snap.neutral;
                hero_learned_talents = Some(kit_snap.talents.learned);

                let is_clone_body = (hero_is_clone_flag || mod_flags.is_clone_modifier)
                    && !hero_is_phantom_flag
                    && !mod_flags.is_illusion
                    && hero_same_owner_pick
                    && (mod_flags.is_clone_modifier
                        || abilities
                            .iter()
                            .any(|a| dotaoss_core::fields_clone_bodies(a.id)));
                is_illusion_body = !is_clone_body;
                // Cross-hero illusions on the creator's own team (Dark Seer Wall of Replica,
                // Shadow Demon Disruption, Grimstroke Dark Portrait) retain their `owner` so
                // player-perspective `OrderContext` accepts orders issued to them; only drop
                // `owner` for opposing-team or uncontrollable Reflection illusions.
                if is_illusion_body && (!hero_same_owner_team || mod_flags.reflection_illusion) {
                    owner_opt = None;
                }
            } else if unit_kind == UnitKind::Courier
                && let Some(slot) = owner_opt
            {
                let ckit = read_courier_kit(
                    ent,
                    slot,
                    &layout.abilities,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.bottle_rune_since,
                );
                self.stats.items_mapped += ckit.items_mapped;
                self.stats.items_unmapped += ckit.items_unmapped;
                self.stats.abilities_mapped += ckit.abilities_mapped;
                self.stats.abilities_unmapped += ckit.abilities_unmapped;
                for (ab_ent, ab_slot) in ckit.ability_entity_to_slot {
                    // Courier abilities in `dotaoss_core::COURIER_ABILITIES` all have `Aim::Own`.
                    self.unit_ability_entity_map
                        .insert((idx, ab_ent), (AbilitySlot(ab_slot), true));
                }
                for (slot_idx, ab) in ckit.abilities.iter().enumerate() {
                    self.unit_ability_id_map
                        .entry((idx, ab.id))
                        .or_insert((AbilitySlot(slot_idx as u8), true));
                }
                for (it_ent, it_slot, it_id) in ckit.item_entity_to_slot {
                    self.unit_item_entity_map
                        .insert((idx, it_ent), (ItemSlot(it_slot), it_id));
                }
                abilities = ckit.abilities;
                items = ckit.items;
            } else if should_read_controllable_unit_kit(
                layout.kind,
                team,
                owner_opt,
                layout
                    .controllable_by_player64
                    .as_ref()
                    .and_then(|p| ent.u64(p))
                    .unwrap_or(0),
            ) {
                let read_items = matches!(layout.kind, ClassKind::SpiritBear);
                let ukit = read_controllable_unit_kit(
                    ent,
                    owner_opt,
                    read_items,
                    &layout.abilities,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                    &mut self.bottle_rune_since,
                );
                self.stats.items_mapped += ukit.items_mapped;
                self.stats.items_unmapped += ukit.items_unmapped;
                self.stats.abilities_mapped += ukit.abilities_mapped;
                self.stats.abilities_unmapped += ukit.abilities_unmapped;
                for (ab_ent, ab_slot) in ukit.ability_entity_to_slot {
                    self.unit_ability_entity_map
                        .insert((idx, ab_ent), (AbilitySlot(ab_slot), false));
                }
                for (slot_idx, ab) in ukit.abilities.iter().enumerate() {
                    self.unit_ability_id_map
                        .entry((idx, ab.id))
                        .or_insert((AbilitySlot(slot_idx as u8), false));
                }
                for (it_ent, it_slot, it_id) in ukit.item_entity_to_slot {
                    self.unit_item_entity_map
                        .insert((idx, it_ent), (ItemSlot(it_slot), it_id));
                }
                abilities = ukit.abilities;
                items = ukit.items;
                town_portal = ukit.town_portal;
                hero_neutral_snap = ukit.neutral;
            } else if layout.kind == ClassKind::Roshan && !layout.items.is_empty() {
                // Read Roshan's carried drops (Aegis, Cheese, Refresher Shard, Aghanim's Blessing,
                // Roshan's Banner) from `m_hItems.0000..0006`.
                let mut rosh_items = vec![None; 6];
                let mut any_item = false;
                for (slot_idx, path_opt) in layout.items.iter().take(6).enumerate() {
                    let Some(path) = path_opt.as_ref() else {
                        continue;
                    };
                    let Some(handle) = ent.handle_at(path).filter(|h| h.is_valid()) else {
                        continue;
                    };
                    let Some(item_ent) = entities.by_handle(handle) else {
                        continue;
                    };
                    let item_paths = self.kit_cache.item_paths(entities, item_ent.class_id());
                    if let Some(view) = read_item_view(
                        item_ent,
                        item_paths,
                        entities,
                        tables,
                        SlotId(u8::MAX),
                        now_secs,
                        &pid_lookup,
                        &mut self.bottle_rune_since,
                    ) {
                        rosh_items[slot_idx] = Some(view);
                        self.stats.items_mapped += 1;
                        any_item = true;
                    } else {
                        self.stats.items_unmapped += 1;
                    }
                }
                if any_item {
                    items = rosh_items;
                }
            }

            // Compute honest `SeenBy` from Source 2 `m_bNPCVisibleState` + reveal modifiers!
            let seen_by = self.compute_unit_seen_by(
                idx,
                ent.handle().raw(),
                unit_kind,
                layout.kind,
                team,
                effects_bits,
                state64,
                mod_flags.truesight_immune || mod_flags.pa_blur_active,
                mod_flags.banish_nodraw_exempt,
                now_secs,
                rad_ent,
                dire_ent,
                tables,
                &handle_to_team,
                &alive_reveal_handles,
            );
            Self::record_visibility_stats(
                &mut self.stats.visibility,
                unit_kind,
                team,
                seen_by,
                is_illusion_body,
            );

            if unit_kind == UnitKind::Roshan {
                if seen_by.radiant {
                    self.roshan_alive_seen.radiant = true;
                }
                if seen_by.dire {
                    self.roshan_alive_seen.dire = true;
                }
            }

            // Only display effects may resolve casters through the visible unit set.
            let resolve_caster = |raw: u32| visible_handle_set.get(&raw).copied();
            let (mut effects, eff_mapped, eff_unmapped) = self.modifiers.project_effects(
                idx,
                ent.handle().raw(),
                now_secs,
                tables,
                resolve_caster,
                resolve_inflictor,
                is_illusion_body,
            );
            if is_illusion_body
                && (hero_opt == Some(HeroId::TERRORBLADE) || illusion_origins.contains_key(&idx))
            {
                attribute_terrorblade_illusion(
                    &mut effects,
                    illusion_origins.get(&idx).copied(),
                    resolve_caster,
                );
            }
            self.stats.effects_mapped += eff_mapped;
            self.stats.effects_unmapped += eff_unmapped;

            let max_hp = max_hp.max(1);
            let hp = base.hp.unwrap_or(max_hp).clamp(1, max_hp);
            let max_mana = base.max_mana;
            let mana = base.mana;
            let hp_regen = base.hp_regen;
            let mana_regen = base.mana_regen;
            let (dmg_min, dmg_max) = if unit_kind == UnitKind::Hero
                && base.damage_min == 0
                && base.damage_max == 0
                && let Some(hdef) = hero_opt.and_then(dotaoss_core::hero_def)
            {
                let attrs = if base.attributes == Attributes::ZERO {
                    dotaoss_core::attributes_at_level(hdef.unit, level)
                } else {
                    base.attributes
                };
                let min = dotaoss_core::white_damage_least(hdef.unit, level, attrs).max(1);
                let max = min.saturating_add(hdef.unit.damage_spread.max(0));
                (min, max)
            } else {
                (base.damage_min, base.damage_max)
            };
            let attack_damage = dmg_min + (dmg_max - dmg_min) / 2;
            let base_vision = if is_night {
                base.night_vision
            } else {
                base.day_vision
            }
            .unwrap_or_else(|| default_vision(layout.kind, is_night))
            .max(0);
            let primary = base.primary;
            let def = hero_opt
                .and_then(dotaoss_core::hero_def)
                .map(|hero| hero.unit)
                .or_else(|| {
                    neutral_opt
                        .and_then(dotaoss_core::NeutralKind::of)
                        .map(dotaoss_core::NeutralKind::def)
                })
                .or_else(|| {
                    dotaoss_core::FIXED_UNIT_DEFS
                        .iter()
                        .copied()
                        .find(|def| def.kind == unit_kind)
                });
            let body = match (unit_kind, hero_opt, layout.kind) {
                (UnitKind::Hero, Some(hero), _) => DerivedUnit::Hero(hero),
                (UnitKind::CreepHero, _, ClassKind::SpiritBear) => DerivedUnit::SpiritBear {
                    level,
                    needs_attributes: !base.agility_present,
                },
                _ => DerivedUnit::Other {
                    kind: unit_kind,
                    def,
                },
            };
            let mut astral_speed = None;
            if layout.class_name == "CDOTA_Unit_Elder_Titan_AncestralSpirit"
                && let Some(owner) = owner_body(ent, layout)
            {
                astral_speed = self
                    .modifiers
                    .for_entity(idx, ent.handle().raw())
                    .filter(|modifier| {
                        self.modifiers.modifier_name(modifier, tables)
                            == Some("modifier_elder_titan_ancestral_spirit")
                            && modifier.caster_handle == Some(owner.handle().raw())
                            && modifier.ability_handle.and_then(resolve_inflictor)
                                == Some(Inflictor::Ability(AbilityId::ANCESTRAL_SPIRIT))
                            && modifier.contributes_stats(now_secs)
                    })
                    // This Source carrier uses its move_slow field for the resolved walking pace.
                    .find_map(|modifier| {
                        modifier
                            .move_slow
                            .filter(|speed| speed.is_finite() && *speed > 0.0)
                    })
                    .map(f32_to_fixed);
                if astral_speed.is_none() {
                    astral_spirits.push((owner.handle(), units.len()));
                }
            }
            let roshan_stops = if layout.kind == ClassKind::Roshan {
                let moving = has_modifier(ent, "modifier_roshan_moving");
                let grab = self
                    .modifiers
                    .for_entity(idx, ent.handle().raw())
                    .find(|modifier| {
                        modifier.caster_handle == Some(ent.handle().raw())
                            && self.modifiers.modifier_name(modifier, tables)
                                == Some("modifier_roshan_grab_self")
                            && modifier.contributes_stats(now_secs)
                    })
                    .map(|modifier| modifier.serial_num);
                let slam = layout
                    .abilities
                    .iter()
                    .flatten()
                    .filter_map(|path| ent.handle_at(path))
                    .find(|handle| {
                        resolve_inflictor(handle.raw())
                            == Some(Inflictor::Ability(
                                dotaoss_core::NeutralAbility::RoshanSlam.id(),
                            ))
                    })
                    .and_then(|handle| entities.by_handle(handle))
                    .and_then(|ability| {
                        let path = entities.path_in(ability, "m_fCooldown").ok()?;
                        read_f32(ability, Some(&path)).map(secs_to_ticks)
                    });
                let mut state = self.roshan_movement;
                let stops = state.observe(ent.handle().raw(), moving, grab, slam);
                roshan_interrupts = Some(state);
                stops
            } else {
                None
            };
            if let DerivedUnit::SpiritBear { .. } = body {
                let bear_talents = &dotaoss_core::heroes::lone_druid::SPIRIT_BEAR_TALENTS;
                let mut learned = Talents::default();
                let modifier_abilities = self
                    .modifiers
                    .for_entity(idx, ent.handle().raw())
                    .filter(|modifier| modifier.contributes_stats(now_secs))
                    .filter_map(|modifier| modifier.ability_handle.map(Handle::from_raw));
                for handle in layout
                    .abilities
                    .iter()
                    .flatten()
                    .filter_map(|path| ent.handle_at(path))
                    .chain(modifier_abilities)
                {
                    let Some(ability) = entities.by_handle(handle) else {
                        continue;
                    };
                    let paths = self.kit_cache.ability_paths(entities, ability.class_id());
                    if read_u32(ability, paths.level.as_ref()).unwrap_or(0) > 0
                        && let Some(key) = crate::kit::resolve_ability_key(ability, paths, tables)
                        && let Some(slot) = bear_talents.iter().position(|&talent| talent == key)
                    {
                        learned = learned.with(TalentSlot(slot as u8));
                    }
                }
                hero_learned_talents = Some(learned);
            }
            let is_ranged = base.attack_cap.map_or_else(
                || def.is_some_and(|unit| unit.projectile_speed.is_some()),
                |cap| cap == 2,
            );
            stat_modifiers.clear();
            stat_modifiers.extend(
                self.modifiers
                    .for_entity_stats(idx, ent.handle().raw())
                    .filter_map(|modifier| {
                        let name = self.modifiers.modifier_name(modifier, tables)?;
                        if !modifier.contributes_stats(now_secs) {
                            return None;
                        }
                        let inflictor = modifier.ability_handle.and_then(resolve_inflictor);
                        if modifier.stats_only
                            && (name != "modifier_monkey_king_transform"
                                || inflictor != Some(Inflictor::Ability(AbilityId::MISCHIEF)))
                        {
                            return None;
                        }
                        let timing = (!modifier.aura
                            || name == "modifier_brewmaster_liquid_courage_passive")
                            .then(|| {
                                modifier_ticks(modifier.creation_time, modifier.duration, now_secs)
                            })
                            .flatten();
                        let speed_talent = match name {
                            "modifier_largo_song_speed_burst" => {
                                Some("modifier_special_bonus_unique_largo_7")
                            }
                            "modifier_wisp_tether_haste" => {
                                Some("modifier_special_bonus_unique_wisp_3")
                            }
                            _ => None,
                        };
                        let caster_level = (name == "modifier_chen_zealot_creep")
                            .then(|| {
                                let caster = entities
                                    .by_handle(Handle::from_raw(modifier.caster_handle?))?;
                                let layout = self.layouts.get(&caster.class_id())?;
                                if layout.kind != ClassKind::Hero(Some(HeroId::CHEN)) {
                                    return None;
                                }
                                u8::try_from(read_u32(caster, layout.level.as_ref())?).ok()
                            })
                            .flatten();
                        let caster_ability_rank = matches!(
                            name,
                            "modifier_visage_grave_chill_buff"
                                | "modifier_visage_grave_chill_debuff"
                                | "modifier_elder_titan_natural_order_armor"
                                | "modifier_elder_titan_natural_order_magic_resistance"
                                | "modifier_necronomicon_archer_aura"
                        )
                        .then(|| {
                            let ability =
                                entities.by_handle(Handle::from_raw(modifier.ability_handle?))?;
                            let path = entities.path(ability.class_id(), "m_iLevel").ok()?;
                            u8::try_from(read_u32(ability, Some(&path))?).ok()
                        })
                        .flatten();
                        let brew_stance = (name == "modifier_brewmaster_drunken_brawler_passive")
                            .then(|| {
                                let ability = entities
                                    .by_handle(Handle::from_raw(modifier.ability_handle?))?;
                                let path = entities.path_in(ability, "m_iBrawlActive").ok()?;
                                read_i32(ability, Some(&path))
                            })
                            .flatten();
                        let stacks = if name == "modifier_flagbearer_creep_aura_effect" {
                            modifier
                                .aura_owner_handle
                                .into_iter()
                                .chain(modifier.caster_handle)
                                .find_map(|raw| {
                                    let flagbearer = entities.by_handle(Handle::from_raw(raw))?;
                                    let layout = self.layouts.get(&flagbearer.class_id())?;
                                    if layout.kind != ClassKind::LaneCreep {
                                        return None;
                                    }
                                    let path =
                                        entities.path_in(flagbearer, "m_flCreateTime").ok()?;
                                    let created = read_f32(flagbearer, Some(&path))
                                        .filter(|&time| time > 0.0)?;
                                    let clock = dotaoss_core::FLAGBEARER_CREEP
                                        .auras
                                        .first()?
                                        .growth_clock?;
                                    let schedule = rules::Schedule::of(rules::DOTA_PREGAME_TICKS);
                                    Some(clock.count(
                                        game_time_to_tick(created, horn_time, schedule.horn),
                                        schedule,
                                    ))
                                })
                                .unwrap_or(modifier.stack_count.max(0) as u32)
                        } else {
                            modifier.stack_count.max(0) as u32
                        };
                        Some(StatModifier {
                            name,
                            caster_level,
                            caster_scepter: name == "modifier_visage_silent_as_the_grave"
                                && modifier
                                    .caster_handle
                                    .and_then(|raw| entities.by_handle(Handle::from_raw(raw)))
                                    .is_some_and(|caster| {
                                        self.modifiers
                                            .unit_flags(
                                                caster.index(),
                                                caster.handle().raw(),
                                                now_secs,
                                                tables,
                                            )
                                            .scepter_active
                                    }),
                            brew_stance,
                            caster_ability_rank,
                            caster_team_is_enemy: modifier
                                .caster_handle
                                .and_then(|caster| handle_to_team.get(&caster))
                                .is_some_and(|&caster_team| caster_team != team),
                            level: modifier.ability_level.clamp(0, i32::from(u8::MAX)) as u8,
                            stacks,
                            source_damage: modifier.damage,
                            ticks_left: timing.map(|(left, _)| left),
                            ticks_total: timing.map(|(_, total)| total),
                            inflictor,
                            self_cast: modifier.caster_handle == Some(ent.handle().raw()),
                            caster_speed_talent: speed_talent.is_some_and(|talent| {
                                modifier
                                    .caster_handle
                                    .and_then(|raw| entities.by_handle(Handle::from_raw(raw)))
                                    .is_some_and(|caster| has_modifier(caster, talent))
                            }),
                            tether_caster: (name == "modifier_wisp_tether_haste")
                                .then(|| visible_handle_set.get(&modifier.caster_handle?).copied())
                                .flatten(),
                            source_tower_tier: matches!(
                                name,
                                "modifier_tower_armor_bonus" | "modifier_tower_aura_bonus"
                            )
                            .then(|| {
                                let tower = entities
                                    .by_handle(Handle::from_raw(modifier.caster_handle?))?;
                                let layout = self.layouts.get(&tower.class_id())?;
                                let key = unit_name(
                                    tower,
                                    layout.unit_name_st_idx.as_ref(),
                                    layout.name_idx.as_ref(),
                                    tables,
                                )?;
                                let (_, suffix) = key.split_once("_tower")?;
                                let tier = suffix.chars().next()?.to_digit(10)?;
                                usize::try_from(tier.checked_sub(1)?).ok()
                            })
                            .flatten(),
                        })
                    }),
            );
            let in_water = stat_modifiers
                .iter()
                .any(|modifier| modifier.name == "modifier_path_movespeed");
            let stream_speed = if in_water {
                dotaoss_core::stream_dir(map.water_streams, pos, true).map_or(0, |stream| {
                    dotaoss_core::wandering_waters_bonus_speed(facing, stream)
                })
            } else {
                0
            };
            let crate::kit::DerivedStats {
                attributes,
                armor,
                attack_range,
                attack_speed,
                attack_speed_fraction,
                attack_time,
                attack_point,
                magic_resist,
                status_resist,
                evasion,
                move_speed,
                vision_radius,
                true_sight_radius,
                cast_rates,
                slowed: derived_slowed,
            } = compute_derived_stats(
                StatInputs {
                    body,
                    level,
                    is_ranged,
                    is_illusion: is_illusion_body,
                    is_night,
                    attributes: base.attributes,
                    base_armor_s2: base.armor,
                    base_mr_pct_s2: base.magic_resist,
                    base_ms_s2: base.move_speed,
                    base_range: base.attack_range,
                    base_vision_s2: base_vision,
                    base_true_sight: default_true_sight(layout.kind),
                    bat_s2: base.base_attack_time,
                    items: &items,
                    neutral: hero_neutral_snap,
                    talents: hero_learned_talents,
                    abilities: &abilities,
                    mod_flags,
                    stream_speed,
                    source: SourceStatFacts {
                        current_mana: base.mana_fixed,
                        debuff_immune: state64
                            & (unit_state::DEBUFF_IMMUNE | unit_state::MAGIC_IMMUNE)
                            != 0,
                        geomancy_dry_bodies: if hero_opt == Some(HeroId::MEEPO)
                            && !is_illusion_body
                            && !mod_flags.passives_disabled
                            && has_modifier(ent, "modifier_meepo_geomancy")
                        {
                            owner_opt
                                .and_then(|owner| geomancy_groups.get(&owner).copied())
                                .unwrap_or(0)
                        } else {
                            0
                        },
                        roshan_stops,
                    },
                },
                &stat_modifiers,
            );

            let move_speed = astral_speed.unwrap_or(move_speed);

            let flying_courier =
                layout.kind == ClassKind::Courier && level >= rules::COURIER_FLYING_LEVEL;
            let flying_vision = flying_courier
                || mod_flags.flying_vision
                || (state64 & (unit_state::FLYING | unit_state::FORCED_FLYING_VISION) != 0);

            let (collision, bound) = unit_hull(map, unit_kind, hero_opt, neutral_opt, team, pos);

            // Track per-entity visible ability layout epoch (increments on stolen/invoked/swapped
            // ability slots).
            let ability_layout_epoch = if abilities.is_empty() {
                0
            } else {
                let ids: Vec<AbilityId> = abilities.iter().map(|a| a.id).collect();
                match self.prev_ability_layout.get_mut(&idx) {
                    Some((prev_ids, epoch)) => {
                        if *prev_ids != ids {
                            *prev_ids = ids;
                            *epoch = epoch.saturating_add(1);
                        }
                        *epoch
                    }
                    None => {
                        self.prev_ability_layout.insert(idx, (ids, 0));
                        0
                    }
                }
            };

            // Build `StatusFlags` strictly consistent with `cast` and `channel`!
            let mut status_bits = compute_unit_status_bits(
                state64,
                mod_flags,
                &effects,
                derived_slowed,
                cast.is_some(),
                channel.is_some(),
            );
            crate::modifiers::populate_effective_controls(&mut effects, status_bits);
            let barriers = self.modifiers.project_barriers(
                idx,
                ent.handle().raw(),
                max_hp,
                now_secs,
                tables,
                resolve_inflictor,
            );

            if can_hide_world_body(layout) && effects_bits & unit_state::EF_NODRAW != 0 {
                status_bits |= StatusFlags::HIDDEN_BODY;
            }
            if creep_tier.is_some()
                && npc_name.is_some_and(|key| match team {
                    Team::Radiant => key.contains("_badguys_"),
                    Team::Dire => key.contains("_goodguys_") || key == DEFAULT_ZEALOT,
                    Team::Neutral | Team::Demo => false,
                })
            {
                status_bits |= StatusFlags::OPPOSITE_CREEP_MODEL;
            }
            if flying_vision {
                status_bits |= StatusFlags::FLYING_VISION;
            }
            if flying_courier {
                status_bits |= StatusFlags::FLYING_MOVEMENT;
            }
            let controllable_by = layout
                .controllable_by_player64
                .as_ref()
                .and_then(|path| ent.u64(path))
                .map(|raw| {
                    self.active_seats
                        .iter()
                        .filter(|seat| {
                            seat.team == team
                                && seat.player_id < 64
                                && raw & (1u64 << seat.player_id) != 0
                        })
                        .fold(0u16, |mask, seat| mask | (1u16 << seat.slot.0))
                })
                .filter(|mask| *mask != owner_opt.map_or(0, |slot| 1u16 << slot.0));

            // Only emit `hit_health` for hit-pip units (Observer/Sentry/Serpent wards, Couriers);
            // real-HP wards like Venomancer Plague Wards (450 HP) use normal HP.
            let hit_health = if (dotaoss_core::kind_def(unit_kind).hit_count.is_some()
                || unit_kind == UnitKind::WardCombat)
                && max_hp <= 48
            {
                Some(Fixed::from_int(hp))
            } else {
                None
            };

            // Lotus Pool -> also emit `PoolView` using exact `dotaoss_core` lotus rules (50:00 Greater).
            if unit_kind == UnitKind::LotusPool && pools.len() < MAX_LOTUS_POOLS {
                let lotuses =
                    Self::read_lotus_count(&mut self.kit_cache, ent, &layout.items, entities);
                let tier = dotaoss_core::grown_at(dotaoss_tick, schedule);
                let next_in = (lotuses < dotaoss_core::POOL_MAX_LOTUSES)
                    .then(|| dotaoss_core::next_growth_in(dotaoss_tick, schedule));
                pools.push(PoolView {
                    id: eid,
                    tier,
                    lotuses,
                    next_in,
                });
            }

            *self.unit_observations.entry(unit_kind).or_default() += 1;
            // A combat log line names a hero body by its hero and anything else by its NPC name.
            let combat_role = match unit_kind {
                UnitKind::Hero if is_primary_hero => Some(UnitRole::Hero),
                UnitKind::Hero if is_illusion_body => Some(UnitRole::Illusion),
                UnitKind::Hero => Some(UnitRole::Clone),
                // Every other body: lane and neutral creeps, couriers, wards and summons alike,
                // which a line tells apart from their namesakes by health and place.
                _ => Some(UnitRole::Companion),
            };
            let combat_name = if unit_kind == UnitKind::Hero {
                hero_opt.and_then(dotaoss_core::hero_def).map(|def| def.key)
            } else {
                npc_name
            };
            if let (Some(role), Some(name)) = (combat_role, combat_name) {
                let unit = CombatUnit {
                    id: eid,
                    role,
                    owner: owner_opt,
                };
                let health = base.hp.unwrap_or(max_hp);
                self.combat_units
                    .observe_at(dotaoss_tick, name, team, unit, Some((pos, health)));
            }

            let u_vec_idx = units.len();
            tether_links.extend(
                stat_modifiers
                    .iter()
                    .filter_map(|modifier| Some((modifier.tether_caster?, u_vec_idx))),
            );
            units_by_src_idx.insert(idx, (eid, (sx, sy), u_vec_idx));
            let is_illusion = dotaoss_core::disclosure::shown_illusion(&effects);
            if is_illusion_body {
                let replicated = layout
                    .replicating_hero
                    .as_ref()
                    .and_then(|p| ent.handle_at(p))
                    .filter(|h| h.is_valid())
                    .and_then(|h| entities.by_handle(h))
                    .and_then(|real_ent| self.peek_entity_id(real_ent.index()))
                    .or_else(|| {
                        hero_opt.and_then(|hid| {
                            self.active_seats
                                .iter()
                                .find(|s| s.hero == hid)
                                .and_then(|s| self.hero_entity_id.get(&s.slot).copied())
                        })
                    });
                if let Some(real_id) = replicated
                    && real_id != eid
                    && side_images.len() < MAX_SIDE_IMAGES
                {
                    side_images.push((eid, real_id));
                }
            }
            let network_activity = read_i32(ent, layout.network_activity.as_ref());
            let last_attack_time = read_f32(ent, layout.last_attack_time.as_ref());
            if let Some(lat) = last_attack_time
                && lat.is_finite()
                && lat >= 0.0
            {
                last_attack_times.insert(eid, lat);
            }
            if unit_kind == UnitKind::Tower
                && let Some(target_handle) = layout
                    .tower_attack_target
                    .as_ref()
                    .and_then(|p| ent.handle_at(p))
                    .filter(|h| h.is_valid())
                && let Some(&target_eid) = visible_handle_set.get(&target_handle.raw())
            {
                tower_targets.insert(eid, target_eid);
            }
            if let Some(caster_raw) = mod_flags.meat_hook_caster
                && let Some(&caster_eid) = visible_handle_set
                    .get(&caster_raw)
                    .or_else(|| handle_to_eid.get(&caster_raw))
            {
                meat_hook_caught.push((eid, caster_eid));
            }
            let push_inflictor = mod_flags.forced_push_ability.and_then(resolve_inflictor);
            let forced =
                derive_forced_view(status_bits, now_secs, &effects, mod_flags, push_inflictor);
            let attack_gain = dotaoss_core::attack_gain_uncapped(Fixed {
                raw: (attack_speed << Fixed::FRAC_BITS) | i32::from(attack_speed_fraction),
            });
            let action_phase = self.action_phases.derive(
                eid,
                dotaoss_tick,
                now_secs,
                cast,
                cast_elapsed,
                channel,
                item_channel_elapsed,
                network_activity,
                last_attack_time,
                attack_point,
                attack_time,
                attack_gain,
            );
            let hasted =
                mod_flags.haste_rune || move_speed >= Fixed::from_int(rules::MAX_MOVE_SPEED);
            let flies = flying_courier || state64 & unit_state::FLYING != 0;
            let activity = derive_unit_activity(
                unit_kind,
                hero_opt,
                neutral_opt,
                team,
                pos,
                move_speed,
                hasted,
                flies,
                action_phase,
                attack_speed,
            );
            let deny = compute_deny_eligibility(
                unit_kind,
                team,
                hp,
                max_hp,
                status_bits,
                &effects,
                state64 & (unit_state::UNTARGETABLE | unit_state::ATTACK_IMMUNE) != 0,
            );
            let template =
                resolve_unit_template(npc_name, unit_kind, hero_opt, neutral_opt, team, pos);
            let summon_inflictor = mod_flags.summon_ability_handle.and_then(resolve_inflictor);
            let summoned_by = resolve_summoned_by(
                unit_kind,
                &layout.class_name,
                npc_name,
                is_illusion_body,
                summon_inflictor,
            );
            units.push(UnitView {
                activity,
                objective_ready: None,
                deny,
                barriers,
                id: eid,
                kind: unit_kind,
                team,
                pos,
                facing,
                hp,
                max_hp,
                mana,
                max_mana,
                move_speed,
                attack_damage,
                attack_range,
                attack_time,
                attack_point,
                attack_speed,
                armor,
                magic_resist,
                collision,
                bound,
                vision_radius: Some(vision_radius),
                true_sight_radius: Some(true_sight_radius),
                statuses: StatusFlags { bits: status_bits },
                attributes,
                primary,
                hero: hero_opt,
                owner: owner_opt,
                level,
                abilities,
                items,
                effects,
                attack_damage_min: dmg_min,
                attack_damage_max: dmg_max,
                hp_regen,
                mana_regen,
                town_portal,
                neutral_creep: neutral_opt,
                cast,
                queue: Vec::new(),
                status_resist,
                evasion,
                seen_by: Some(seen_by),
                hit_health,
                vision_grant: lit_for.map(|side| {
                    let radius = if is_night {
                        dotaoss_core::WATCHER_NIGHT_VISION
                    } else {
                        dotaoss_core::WATCHER_DAY_VISION
                    };
                    (side, Fixed::from_int(radius))
                }),
                cast_rates,
                gathering: None,
                lit_for,
                forced,
                channel,
                creep_tier,
                action_phase,
                attack_speed_fraction,
                ability_layout_epoch,
                active_item,
                controllable_by,
                is_illusion,
                model_team_override: None,
                neutral: hero_neutral_snap,
                control_host: None,
                template,
                summoned_by,
            });
        }

        for (caster, ally_index) in tether_links {
            let Some(&(id, _, caster_index)) = units_by_src_idx.get(&caster.idx) else {
                continue;
            };
            if id != caster {
                continue;
            }
            let ally_speed = units[ally_index].move_speed;
            let base_speed = units[caster_index]
                .hero
                .and_then(dotaoss_core::hero_def)
                .map_or_else(
                    || {
                        self.unit_stats
                            .get(&caster.idx)
                            .map_or(0, |unit| unit.move_speed)
                    },
                    |hero| hero.unit.move_speed,
                );
            units[caster_index].move_speed = ally_speed.max(Fixed::from_int(base_speed));
        }

        if let Some(migration) = roshan_interrupts {
            self.roshan_movement = migration;
        }
        for (owner, spirit_index) in astral_spirits {
            if let Some(&(owner_id, _, owner_index)) = units_by_src_idx.get(&owner.index())
                && visible_handle_set.get(&owner.raw()) == Some(&owner_id)
            {
                units[spirit_index].move_speed = units[owner_index].move_speed;
            }
        }

        self.action_phases.retain_live(&units_by_src_idx);
        let shrine_ids: Vec<EntityId> = units
            .iter()
            .filter(|u| u.kind == UnitKind::Shrine)
            .map(|u| u.id)
            .collect();
        self.shrine_readiness
            .sync_clock(dotaoss_tick, schedule, &shrine_ids);
        let live_twin_gates = units
            .iter()
            .filter(|u| u.kind == UnitKind::TwinGate && u.team == Team::Neutral)
            .count();
        for unit in &mut units {
            let shrine_ready =
                unit.kind == UnitKind::Shrine && self.shrine_readiness.is_ready(unit.id);
            unit.objective_ready = compute_objective_ready(
                unit,
                dotaoss_tick,
                schedule,
                shrine_ready,
                live_twin_gates,
            );
        }
        self.gathering
            .step_and_project(&mut units, &pools, dt_ticks);
        populate_control_hosts(&mut units);
        self.combat_units.retire(dotaoss_tick);
        self.died_structures_this_tick = self
            .prev_alive_structures
            .difference(&current_alive_structures)
            .copied()
            .collect();
        self.prev_alive_structures = current_alive_structures;

        // World trees (`m_bWorldTreeState`) and planted trees (`CDOTA_TempTree`) BEFORE ground
        // items, runes, and projectiles so `self.sight_block` reflects this tick's exact forest.
        let felled_trees = self.read_felled_trees(spec_ent, rad_ent, dire_ent);
        self.stats.trees_felled_max = self.stats.trees_felled_max.max(felled_trees.len() as u32);
        self.emit_tree_diffs(&felled_trees, &mut events);

        let mut acorn_sites = None;
        let mut live_temp_tree_handles = FxHashSet::default();
        for &ent in &active_entities {
            if planted_trees.len() >= MAX_PLANTED_TREES {
                break;
            }
            let Some(layout) = self.layouts.get(&ent.class_id()) else {
                continue;
            };
            if layout.kind != ClassKind::TempTree {
                continue;
            }
            let Some(pos) = layout.pos.read_vec2(ent) else {
                continue;
            };
            let sites = acorn_sites.get_or_insert_with(|| {
                self.modifiers.acorn_sites(now_secs, tables, |handle| {
                    let thinker = entities.by_handle(handle).filter(|e| e.is_active())?;
                    self.layouts
                        .get(&thinker.class_id())?
                        .pos
                        .read_vec2(thinker)
                })
            });
            let is_acorn = sites
                .iter()
                .any(|at| pos.within(*at, Fixed::from_ratio(1, 16)));
            let handle = ent.handle();
            live_temp_tree_handles.insert(handle.raw());
            let tree_id = self.planted_tree_id(handle);
            planted_trees.push(pos);
            planted_tree_states.push(PlantedTreeView {
                id: tree_id,
                pos,
                kind: if is_acorn {
                    TreeKind::Acorn
                } else {
                    TreeKind::Ordinary
                },
            });
        }
        self.prune_planted_tree_ids(&live_temp_tree_handles);
        self.update_sight_block(&felled_trees, &planted_trees);

        let mut team_vision_sources = [Vec::new(), Vec::new()];
        for (side, pos, radius, flying) in sight_markers {
            let radius = radius[usize::from(is_night)];
            if radius > 0 {
                team_vision_sources[side].push(PointSight {
                    pos,
                    radius: Fixed::from_int(radius),
                    tier: map_data.ground_tier(pos),
                    flying,
                });
            }
        }
        for unit in &units {
            for (side, eye) in PointSight::from_unit(unit, map, map_data.ground_tier(unit.pos)) {
                if let Some(index) = SCAN_TEAMS.iter().position(|&team| team == side) {
                    team_vision_sources[index].push(eye);
                }
            }
        }
        let point_seen = |pos, forest: &SightBlock| {
            point_seen_by_geom(
                pos,
                map_data.ground_tier(pos),
                map.boss_zones,
                &team_vision_sources,
                forest,
            )
        };

        // Ground items (`CDOTA_Item_Physical`) and runes (`CDOTA_Item_Rune`).
        let mut public_ground = BTreeMap::new();
        for &ent in &active_entities {
            let idx = ent.index();
            let Some(layout) = self.layouts.get(&ent.class_id()) else {
                continue;
            };
            match layout.kind {
                ClassKind::GroundItem => {
                    if loot.len() >= MAX_SNAPSHOT_LOOT {
                        continue;
                    }
                    let Some(pos) = layout.pos.read_vec2(ent) else {
                        continue;
                    };
                    let Some(item_h) = layout
                        .phys_item_handle
                        .as_ref()
                        .and_then(|p| ent.handle_at(p))
                        .filter(|h| h.is_valid())
                    else {
                        continue;
                    };
                    let Some(item_ent) = entities.by_handle(item_h) else {
                        continue;
                    };
                    let ip = self.kit_cache.item_paths(entities, item_ent.class_id());
                    let Some(item_id) = resolve_item_id(item_ent, ip, entities, tables) else {
                        continue;
                    };
                    if dotaoss_core::item_def(item_id).is_some_and(|d| d.public_loot) {
                        public_ground.insert(item_h, item_id);
                    }
                    let charges = read_i32(item_ent, ip.current_charges.as_ref())
                        .filter(|&c| c > 0)
                        .map(|c| c.min(i32::from(u8::MAX)) as u8);
                    let level = read_u32(item_ent, ip.level.as_ref())
                        .unwrap_or(1)
                        .clamp(1, u32::from(u8::MAX)) as u8;
                    let eid = self.entity_id(ent);
                    let seen = point_seen(pos, &self.sight_block);
                    loot_by_src_idx.insert(idx, eid);
                    loot.push(LootView {
                        id: eid,
                        pos,
                        item: item_id,
                        charges,
                        seen_by: Some(seen),
                        level,
                    });
                }
                ClassKind::Rune => {
                    if runes.len() >= MAX_SNAPSHOT_RUNES {
                        continue;
                    }
                    let Some(pos) = layout.pos.read_vec2(ent) else {
                        continue;
                    };
                    let Some(rune_kind) =
                        read_i32(ent, layout.rune_type.as_ref()).and_then(rune_from_dota)
                    else {
                        continue;
                    };
                    let eid = self.entity_id(ent);
                    let seen = point_seen(pos, &self.sight_block);
                    let gold = (rune_kind == RuneKind::Bounty)
                        .then(|| dotaoss_core::bounty_rune_gold(dotaoss_tick, schedule));
                    let expires_at = dotaoss_core::rune_expires_at(
                        nearest_rune_spot_kind(map, pos),
                        dotaoss_tick,
                        schedule,
                        true,
                    );
                    runes.push(RuneView {
                        id: eid,
                        pos,
                        kind: rune_kind,
                        gold,
                        seen_by: Some(seen),
                        expires_at,
                    });
                }
                _ => {}
            }
        }

        // Sort all `EntityId`-keyed collections strictly ascending!
        units.sort_unstable_by_key(|u| u.id);
        units.dedup_by_key(|u| u.id);
        // Rebuild `units_by_src_idx` indices after sorting `units` so projectiles resolve accurately!
        let eid_to_u_idx: FxHashMap<EntityId, usize> =
            units.iter().enumerate().map(|(i, u)| (u.id, i)).collect();
        for (eid, _, u_idx) in units_by_src_idx.values_mut() {
            if let Some(&new_i) = eid_to_u_idx.get(eid) {
                *u_idx = new_i;
            }
        }
        self.refresh_bag_sale_marks(entities, &units, &units_by_src_idx);

        loot.sort_unstable_by_key(|l| l.id);
        loot.dedup_by_key(|l| l.id);
        runes.sort_unstable_by_key(|r| r.id);
        runes.dedup_by_key(|r| r.id);
        pools.sort_unstable_by_key(|p| p.id);
        pools.dedup_by_key(|p| p.id);

        // Projectiles with terrain/tree SightBlock visibility.
        let scene = crate::projectiles::ProjectileScene {
            units_by_src_idx: &units_by_src_idx,
            units: &units,
            loot_by_src_idx: &loot_by_src_idx,
            is_active: &|handle| entities.by_handle(handle).is_some_and(Entity::is_active),
        };
        let projectile_seen = |pos| point_seen(pos, &self.sight_block);
        let projectiles = self.projectiles.step_and_project(
            entities.server_tick(),
            now_secs,
            dt_secs,
            &scene,
            &projectile_seen,
        );
        self.projectiles
            .drain_events(&scene, &projectile_seen, &mut events);
        self.stats.projectiles_emitted += projectiles.len() as u64;
        self.stats.runes_emitted += runes.len() as u64;
        self.stats.loot_emitted += loot.len() as u64;

        // Active teleports (`modifier_teleporting`) + `EventKind::Teleported` diffs.
        let teleports = self.build_teleports(
            now_secs,
            entities,
            tables,
            &primary_hero_by_handle,
            &visible_handle_set,
            &units,
        );
        self.diff_teleports(&teleports, &units, &mut events);

        // Emit `EventKind::RuneSpawned` for newly appeared ground runes.
        let mut cur_rune_ids = BTreeSet::new();
        for r in &runes {
            cur_rune_ids.insert(r.id);
            if !self.prev_rune_ids.contains(&r.id) && events.len() < MAX_EVENTS_PER_BATCH {
                events.push(EventKind::RuneSpawned {
                    kind: r.kind,
                    at: r.pos,
                });
            }
        }
        self.prev_rune_ids = cur_rune_ids;

        // Track Lotus Pool growth (`dotaoss_core::POOL_GROWTH` schedule) and plucks
        // (`DataTeamPlayer_t::m_iLotusesTaken`), updating `PoolView::{lotuses, next_in}` and
        // emitting `EventKind::LotusGrown` / `EventKind::LotusPlucked`.
        self.step_lotus_pools(
            dotaoss_tick,
            schedule,
            &mut pools,
            &units,
            rad_ent,
            dire_ent,
            &mut events,
        );

        // Synthesize `Order::LearnTalent` & `Order::LearnAttributeBonus` on entity transitions.
        self.synthesize_talent_orders(&hero_talents);

        // Track Dota 7.42a Neutral Crafting & Madstone offers (`EventKind::NeutralCrafting` +
        // synthesized `Order::CraftNeutral`).
        self.step_neutral_crafting(
            dotaoss_tick,
            schedule,
            rad_ent,
            dire_ent,
            &seat_current_neutral,
            &mut events,
        );

        self.diff_public_ground(dotaoss_tick, public_ground, entities, &mut events);

        self.prev_bottled_rune = seat_bottled_rune;

        // Build `PlayerView` for every seat in `active_seats` (sorted strictly by SlotId).
        let mut players: Vec<PlayerView> = Vec::with_capacity(self.active_seats.len());
        let mut slot_stats: Vec<SlotStats> = Vec::with_capacity(self.active_seats.len());
        for seat in self.active_seats.clone() {
            let pid = seat.player_id;
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, rad_ent),
                Team::Dire => (&self.dire_data, dire_ent),
                Team::Neutral | Team::Demo => (&self.radiant_data, None),
            };
            let ts = seat.team_slot;

            // Detect player abandon -> emit `ReplayRecord::Leave`.
            if let Some(pr) = pr_ent
                && read_i32(pr, self.player_resource.connection_state[pid].as_ref())
                    == Some(DOTA_CONNECTION_ABANDONED)
                && self.abandoned_slots.insert(seat.slot)
            {
                new_leaves.push(seat.slot);
                self.leaves.push(MatchLeave {
                    slot: seat.slot,
                    tick: dotaoss_tick,
                });
            }

            let (kills, deaths, assists, pr_level, respawn_secs, last_bb_time) =
                pr_ent.map_or((0, 0, 0, 1, 0, 0.0), |pr| {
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
                        read_u32(pr, self.player_resource.level[pid].as_ref())
                            .unwrap_or(1)
                            .clamp(1, 30) as u8,
                        read_i32(pr, self.player_resource.respawn_secs[pid].as_ref())
                            .unwrap_or(0)
                            .max(0) as u32,
                        read_f32(pr, self.player_resource.last_buyback_time[pid].as_ref())
                            .unwrap_or(0.0),
                    )
                });

            let (
                gold,
                unreliable_gold,
                xp,
                last_hits,
                denies,
                net_worth_earned,
                current_net_worth,
                bb_cd_time,
                hero_damage,
                structure_damage,
            ) = td_ent.map_or((0, 0, 0, 0, 0, 0, 0, 0.0, 0, 0), |td| {
                let rel = read_i32(td, td_paths.reliable_gold[ts].as_ref()).unwrap_or(0);
                let unrel = read_i32(td, td_paths.unreliable_gold[ts].as_ref()).unwrap_or(0);
                let total_gold = read_i32(td, td_paths.total_earned_gold[ts].as_ref()).unwrap_or(0);
                let lost = read_i32(td, td_paths.gold_lost_to_death[ts].as_ref()).unwrap_or(0);
                let xp = read_i32(td, td_paths.total_earned_xp[ts].as_ref())
                    .unwrap_or(0)
                    .max(0);
                let nw = read_i32(td, td_paths.net_worth[ts].as_ref())
                    .unwrap_or(0)
                    .max(0);
                let lh = read_u32(td, td_paths.last_hits[ts].as_ref())
                    .unwrap_or(0)
                    .min(u32::from(u16::MAX)) as u16;
                let dn = read_u32(td, td_paths.denies[ts].as_ref())
                    .unwrap_or(0)
                    .min(u32::from(u16::MAX)) as u16;
                let bb_cd = read_f32(td, td_paths.buyback_cd[ts].as_ref()).unwrap_or(0.0);
                let hdmg = read_f32(td, td_paths.hero_damage[ts].as_ref())
                    .map_or(0, |v| v.max(0.0) as i32);
                let tdmg = read_f32(td, td_paths.tower_damage[ts].as_ref())
                    .map_or(0, |v| v.max(0.0) as i32);
                (
                    rel.saturating_add(unrel).max(0),
                    unrel.max(0),
                    xp,
                    lh,
                    dn,
                    total_gold.saturating_sub(lost).max(0),
                    nw,
                    bb_cd,
                    hdmg,
                    tdmg,
                )
            });

            // Enforce exact dead/alive unit consistency with `view.units`!
            let unit_eid = self.hero_entity_id.get(&seat.slot).copied();
            let stands_in_view = unit_eid.is_some_and(|id| eid_to_u_idx.contains_key(&id));
            let respawn_left = if stands_in_view {
                0
            } else if hero_is_dead.get(&seat.slot).copied().unwrap_or(false) {
                seat_respawn_ticks
                    .get(&seat.slot)
                    .copied()
                    .filter(|&t| t > 0)
                    .unwrap_or_else(|| respawn_secs.saturating_mul(30))
                    .max(1)
            } else {
                0
            };
            let kit = if respawn_left > 0 {
                dead_hero_kits.remove(&seat.slot).or_else(|| {
                    Some(Kit {
                        abilities: Vec::new(),
                        items: vec![None; HERO_ITEM_SLOTS],
                        town_portal: None,
                        sellable_slots: 0,
                        reincarnating: false,
                        neutral: None,
                        max_hp: 0,
                        max_mana: 0,
                        recap: None,
                    })
                })
            } else {
                None
            };
            let stash = seat_stash
                .remove(&seat.slot)
                .unwrap_or_else(|| vec![None; STASH_SLOTS]);
            let (mut upgrades, scepter_active) =
                hero_upgrades.get(&seat.slot).copied().unwrap_or_default();
            if let Some(watch) = self.scepter_choices.get(&seat.slot) {
                upgrades.scepter_option = watch.option();
            }
            let bb_ready_left = deadline_to_ticks_left(bb_cd_time, now_secs);
            let bb_ready_at = if bb_ready_left > 0 {
                dotaoss_tick.saturating_add(bb_ready_left)
            } else {
                0
            };
            let bought_back_at = (last_bb_time > 0.0).then_some(
                dotaoss_tick.saturating_sub(deadline_to_ticks_left(now_secs, last_bb_time)),
            );
            let bb_cost = dotaoss_core::buyback_cost(current_net_worth);

            let (courier_bag, courier_respawn_left) = match dead_courier_info.remove(&seat.slot) {
                Some((bag, ticks)) => (Some(bag), Some(ticks.max(1))),
                None => (None, None),
            };
            let backpack = seat_backpack.remove(&seat.slot);
            let respawn_penalty = seat_respawn_penalty.get(&seat.slot).copied().unwrap_or(0);

            // Keep `PlayerView::level` consistent with the hero entity's authoritative
            // `m_iCurrentLevel` (Source 2 `CDOTA_PlayerResource.m_iLevel` can lag by 1+ ticks).
            let level = unit_eid
                .and_then(|id| eid_to_u_idx.get(&id))
                .map(|&u_idx| units[u_idx].level)
                .or_else(|| dead_hero_level.get(&seat.slot).copied())
                .unwrap_or(pr_level);

            players.push(PlayerView {
                slot: seat.slot,
                team: seat.team,
                hero: seat.hero,
                unit: unit_eid,
                level,
                xp,
                gold: Some(gold),
                stash: Some(stash),
                kit,
                kills,
                deaths,
                assists,
                respawn_left,
                creep_score: Some(CreepScore { last_hits, denies }),
                seen_at: Some(dotaoss_tick),
                backpack,
                bought_back_at,
                buyback: Some(BuybackView {
                    cost: bb_cost,
                    ready_at: bb_ready_at,
                    respawn_penalty,
                }),
                upgrades: Some(upgrades),
                scepter_active: Some(scepter_active),
                current_net_worth: Some(current_net_worth),
                courier_bag,
                courier_respawn_left,
                reliable_gold: td_ent
                    .and_then(|td| read_i32(td, td_paths.reliable_gold[ts].as_ref())),
                abandoned: self.abandoned_slots.contains(&seat.slot),
                death_cost: Some(
                    (current_net_worth / rules::DEATH_GOLD_LOSS_SHARE).min(unreliable_gold),
                ),
                death_time: Some(dotaoss_core::respawn_wait(level, respawn_penalty, false)),
            });

            slot_stats.push(SlotStats {
                slot: seat.slot,
                kills,
                deaths,
                assists,
                last_hits,
                denies,
                net_worth: net_worth_earned,
                hero_damage,
                structure_damage,
                current_net_worth,
            });
        }
        players.sort_unstable_by_key(|p| p.slot);
        slot_stats.sort_unstable_by_key(|s| s.slot);
        self.last_slot_stats = slot_stats;

        // Glyphs (sorted by Team: Radiant then Dire).
        let glyphs = self.read_glyphs(gr_ent, now_secs);

        // Shop stock (sorted strictly by `(team, item)` with no duplicates).
        let stock = self.read_stock(gr_ent, now_secs);

        // Talents sorted by SlotId.
        let talents: Vec<dotaoss_proto::TalentView> = hero_talents.into_values().collect();

        // Roshan LairView (index 0 on DOTA map).
        let lairs = vec![LairView {
            lair: 0,
            fell_at: self.roshan_fell_at.filter(|&t| t <= dotaoss_tick),
            alive_known_by: self.roshan_alive_seen,
            falls: if self.roshan_fell_at.is_some() {
                self.roshan_falls
            } else {
                0
            },
            predicted_respawn_at: None,
        }];

        // Match `dotaoss_server`: `WorldView::clock` only encodes permanent cheat shifts (`-day` /
        // `-night`), never temporary night/day overrides (Luna Eclipse, Night Stalker Dark
        // Ascension, Phoenix Supernova), which are already represented via active modifiers and
        // `is_night`-adjusted hero vision.
        let clock = None;

        let pos_of_entity = |ent_idx: u32| -> Option<(f64, f64)> {
            let ent = entities.get(ent_idx)?;
            if !ent.is_active() {
                return None;
            }
            if let Some(layout) = self.layouts.get(&ent.class_id()) {
                return layout.pos.read_source2(ent);
            }
            PosPaths::resolve(entities, ent.class_id()).read_source2(ent)
        };
        let team_of_handle = |raw: u32| handle_to_team.get(&raw).copied();
        let relocate_warnings =
            self.modifiers
                .active_relocate_warnings(now_secs, tables, pos_of_entity);
        let ground_zones = self.modifiers.active_ground_zones(
            now_secs,
            tables,
            |parent, thinker_only| {
                let ent = entities.by_handle(parent).filter(|e| e.is_active())?;
                if thinker_only && entities.class_of(ent)?.name() != "CDOTA_BaseNPC" {
                    return None;
                }
                pos_of_entity(ent.index())
            },
            team_of_handle,
        );

        let mut view = WorldView {
            tick: dotaoss_tick,
            viewer: None,
            units,
            projectiles,
            players,
            felled_trees,
            planted_trees,
            loot,
            aggro: Vec::new(),
            order_delays: Vec::new(),
            skipped_ticks: Vec::new(),
            stock,
            talents,
            teleports,
            glyphs,
            clock,
            runes,
            pools,
            lairs,
            tethers: Vec::new(),
            cheats: None,
            predicted_power_rune: None,
            relocate_warnings,
            ground_zones,
            pause: None,
            planted_tree_states,
            time_of_day_override,
        };
        self.project_forecasts(entities, now_secs, &mut view);

        side_images.sort_unstable();
        side_images.dedup_by_key(|(illusion, _)| *illusion);
        let side_facts = SideFacts {
            tick: dotaoss_tick,
            images: side_images,
            enemy_bars: view
                .units
                .iter()
                .filter_map(|unit| opposing_ability_bar(unit).map(|bar| (unit.id, bar)))
                .collect(),
        };
        let side_facts = (!side_facts.is_empty()).then_some(side_facts);
        self.name_idx_paths = name_idx_paths;
        TickBuildOutput {
            view,
            events,
            leaves: new_leaves,
            side_facts,
            tower_targets,
            last_attack_times,
            meat_hook_caught,
            team_vision_sources,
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
                    .then(|| paths.roshan_forecast(data, now_secs, view.tick))
                    .flatten(),
            )
        });
        // The full view holds one forecast. Every team that the projector can tell
        // must have the same forecast in its own Source data.
        let rune = common_forecast(forecasts.clone().map(|(rune, _)| rune));
        let respawn = if can_tell_team {
            common_forecast(forecasts.map(|(_, roshan)| roshan))
        } else {
            let paths = &self.spectator_data;
            paths
                .handle
                .and_then(|handle| entities.by_handle(handle))
                .and_then(|data| paths.roshan_forecast(data, now_secs, view.tick))
        };
        view.predicted_power_rune = rune;
        if let Some(lair) = view.lairs.first_mut() {
            lair.predicted_respawn_at = respawn;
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

    fn update_sight_block(&mut self, felled: &[u32], planted: &[Vec2]) {
        if self.prev_sight_felled == felled && self.prev_sight_planted == planted {
            return;
        }
        let data = dota_map_data();
        // Symmetric diff of sorted `prev_sight_felled` and `felled`.
        let mut changed_rooted: Vec<Vec2> = Vec::new();
        let (mut i, mut j) = (0usize, 0usize);
        let prev = &self.prev_sight_felled;
        while i < prev.len() || j < felled.len() {
            match (prev.get(i), felled.get(j)) {
                (Some(&p), Some(&c)) if p == c => {
                    i += 1;
                    j += 1;
                }
                (Some(&p), Some(&c)) if p < c => {
                    if let Some(&at) = data.trees.get(p as usize) {
                        changed_rooted.push(at);
                    }
                    i += 1;
                }
                (Some(&p), None) => {
                    if let Some(&at) = data.trees.get(p as usize) {
                        changed_rooted.push(at);
                    }
                    i += 1;
                }
                (_, Some(&c)) => {
                    if let Some(&at) = data.trees.get(c as usize) {
                        changed_rooted.push(at);
                    }
                    j += 1;
                }
                (None, None) => break,
            }
        }

        let mut changed_planted: Vec<Vec2> = Vec::new();
        for &p in &self.prev_sight_planted {
            if !planted.contains(&p) {
                changed_planted.push(p);
            }
        }
        for &p in planted {
            if !self.prev_sight_planted.contains(&p) {
                changed_planted.push(p);
            }
        }

        let reach = Fixed::from_int(dotaoss_core::TREE_SIGHT_SHARE_REACH);
        let near_any_change = |at: Vec2| -> bool {
            changed_rooted
                .iter()
                .chain(changed_planted.iter())
                .any(|&c| {
                    (i64::from(at.x.raw) - i64::from(c.x.raw)).abs() <= i64::from(reach.raw)
                        && (i64::from(at.y.raw) - i64::from(c.y.raw)).abs() <= i64::from(reach.raw)
                })
        };

        // Mark currently felled static trees so only standing neighbors are re-raised.
        let mut down = vec![false; data.trees.len()];
        for &idx in felled {
            if let Some(slot) = down.get_mut(idx as usize) {
                *slot = true;
            }
        }
        let nearby_standing = data
            .trees
            .iter()
            .zip(&down)
            .filter(|&(&at, &is_down)| !is_down && near_any_change(at))
            .map(|(&at, _)| at);

        self.sight_block.relay_trees(
            &data.base_sight_terrain,
            &|at| data.ground_tier(at),
            (&changed_rooted, &changed_planted),
            nearby_standing,
            planted.iter().copied(),
        );
        self.prev_sight_felled = felled.to_vec();
        self.prev_sight_planted = planted.to_vec();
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
        let active = self.modifiers.active_teleports(now_secs, tables);
        if active.is_empty() {
            return Vec::new();
        }
        let mut by_slot: BTreeMap<SlotId, TeleportView> = BTreeMap::new();
        for tp in active {
            let parent_handle = Handle::from_raw(tp.parent_handle);
            let Some(&seat) = primary_hero_by_handle.get(&parent_handle) else {
                continue;
            };
            if entities
                .by_handle(parent_handle)
                .is_none_or(|e| !e.is_active())
            {
                continue;
            }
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
            // structure or allied unit to the teleport destination.
            let building = tp
                .custom_entity_handle
                .and_then(|h| visible_handle_set.get(&h).copied())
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
            by_slot.insert(
                seat.slot,
                TeleportView {
                    slot: seat.slot,
                    team: seat.team,
                    building,
                    destination: dest,
                    ticks_left,
                    ticks_total,
                },
            );
        }
        by_slot.into_values().collect()
    }

    fn diff_teleports(
        &mut self,
        current: &[TeleportView],
        units: &[UnitView],
        events: &mut Vec<EventKind>,
    ) {
        let hero = |slot| {
            let id = *self.hero_entity_id.get(&slot)?;
            let index = units.binary_search_by_key(&id, |u| u.id).ok()?;
            Some((id, units[index].pos))
        };
        let next: BTreeMap<_, _> = current
            .iter()
            .map(|view| {
                let origin = self
                    .prev_teleports
                    .get(&view.slot)
                    .filter(|prev| {
                        prev.view.destination == view.destination
                            && prev.view.ticks_total == view.ticks_total
                            && prev.view.ticks_left >= view.ticks_left
                    })
                    .and_then(|prev| prev.origin)
                    .filter(|(id, _)| self.hero_entity_id.get(&view.slot) == Some(id))
                    .or_else(|| hero(view.slot));
                (
                    view.slot,
                    TeleportSample {
                        view: *view,
                        origin,
                    },
                )
            })
            .collect();
        for (&slot, prev) in &self.prev_teleports {
            if next.contains_key(&slot) || events.len() >= MAX_EVENTS_PER_BATCH {
                continue;
            }
            let landed =
                prev.origin
                    .zip(hero(slot))
                    .is_some_and(|((before_id, before), (id, pos))| {
                        before_id == id
                            && !pos.within(before, Fixed::from_int(32))
                            && pos.within(prev.view.destination, Fixed::from_int(800))
                    });
            events.push(EventKind::Teleported { slot, landed });
        }
        self.prev_teleports = next;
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
                for idx in 0..TalentSlot::COUNT {
                    let ts = TalentSlot(idx);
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
        let mut plucks: Vec<(SlotId, Option<EntityId>, Option<Vec2>, u32)> = Vec::new();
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
                let hero_eid = self.hero_entity_id.get(&seat.slot).copied();
                let hero_pos = hero_eid.and_then(|eid| {
                    units
                        .binary_search_by_key(&eid, |u| u.id)
                        .ok()
                        .map(|i| units[i].pos)
                });
                plucks.push((seat.slot, hero_eid, hero_pos, cur - prev));
            }
        }
        advance_lotus_pools(
            dotaoss_tick,
            schedule,
            &mut self.prev_lotus_growth_cycles,
            &mut self.pool_lotus_count,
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
        for (&(actor_index, item_index), &(slot, _)) in &self.unit_item_entity_map {
            if usize::from(slot.0) >= dotaoss_core::BAG_SLOTS {
                continue;
            }
            let Some((_, _, unit_index)) = unit_indices.get(&actor_index) else {
                continue;
            };
            let unit = &units[*unit_index];
            let Some(item) = unit.items.get(usize::from(slot.0)).copied().flatten() else {
                continue;
            };
            let Some(marked) = item.selling else { continue };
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
        view: &WorldView,
        events: &mut Vec<EventKind>,
    ) -> Vec<SkippedTick> {
        let now_secs = crate::fields::tick_to_secs(clock);
        let map = dotaoss_core::map_of(dotaoss_core::DOTA_ID);
        let scan_radius = rules::units(rules::SCAN_RADIUS);
        let in_roshan_pit = |p: Vec2| -> bool { map.boss_zones.iter().any(|z| z.contains(p)) };
        // Dota 2 Scan detects only real enemy heroes outside the Roshan pit (never illusions).
        let enemy_hero_within = |side_team: Team, at: Vec2| -> bool {
            view.units.iter().any(|u| {
                u.kind == UnitKind::Hero
                    && u.team != side_team
                    && u.team != Team::Neutral
                    && (u.statuses.bits & StatusFlags::INVULNERABLE == 0)
                    && !u.effects.iter().any(|e| e.id == EffectId::ILLUSION)
                    && !in_roshan_pit(u.pos)
                    && u.pos.within(at, scan_radius + u.bound)
            })
        };

        let (mut side_changed, updates) = self.advance_scans(clock, view.tick, enemy_hero_within);
        for (side, radars) in self.active_radars.iter_mut().enumerate() {
            let team = SCAN_TEAMS[side];
            for radar in radars {
                radar.last_sample = enemy_hero_within(team, radar.at);
            }
        }

        // Read current charges per side before accepting new `RADAR` orders.
        let mut cur_charges = [0u8; 2];
        let mut cur_next_in = [None; 2];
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
        }

        // Ingest newly issued `RADAR` (Scan) orders on this tick (only when a charge was available
        // or consumed, preventing ghost radars from spam clicks on cooldown).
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
            let prev_ch = self.prev_scan_charges[side_idx];
            let charge_available =
                cur_charges[side_idx] > 0 || prev_ch.is_some_and(|p| p > cur_charges[side_idx]);
            if !charge_available {
                continue;
            }
            self.scan_touched[side_idx] = true;
            let radars = &mut self.active_radars[side_idx];
            if radars.len() < MAX_SCAN_RADARS {
                let found = enemy_hero_within(team, at);
                radars.push(ActiveRadar {
                    at,
                    ticks_left: rules::SCAN_DURATION_TICKS,
                    next_look: rules::SCAN_LOOK_TICKS,
                    found,
                    last_sample: found,
                });
                side_changed[side_idx] = true;
            }
        }

        // Emit `EventKind::Scan` ONLY on state transitions (new radar, radar found/expiry, charge
        // count change, cooldown start/finish, or periodic refresh while a radar is active).
        // `dotaoss_client::session::scan::ScanFacts` caches the latest event and advances
        // recharge timers against the game clock automatically.
        for (side_idx, changed) in side_changed.into_iter().enumerate() {
            let charges = cur_charges[side_idx];
            let next_charge_in = cur_next_in[side_idx];
            let charges_changed = self.prev_scan_charges[side_idx] != Some(charges);
            let cd_transition =
                self.prev_scan_next_in[side_idx].is_some() != next_charge_in.is_some();

            self.prev_scan_charges[side_idx] = Some(charges);
            self.prev_scan_next_in[side_idx] = next_charge_in;

            if !self.scan_touched[side_idx] || events.len() >= MAX_EVENTS_PER_BATCH {
                continue;
            }
            if changed || charges_changed || cd_transition {
                events.push(self.scan_event(side_idx, charges, next_charge_in));
            }
        }
        updates
    }

    fn advance_scans(
        &mut self,
        clock: u32,
        replay_tick: u32,
        sees_enemy: impl Fn(Team, Vec2) -> bool,
    ) -> ([bool; 2], Vec<SkippedTick>) {
        let previous_clock = self.last_scan_clock.unwrap_or(clock);
        self.last_scan_clock = Some(clock.max(previous_clock));
        let elapsed = clock.saturating_sub(previous_clock);
        let mut remaining = elapsed;
        let mut changed_now = [false; 2];
        let mut updates = Vec::new();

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
            let tick = replay_tick.saturating_sub(remaining);
            if remaining == 0 || self.last_emitted_tick.is_some_and(|last| tick <= last) {
                for side in 0..SCAN_TEAMS.len() {
                    changed_now[side] |= changed[side];
                }
            } else {
                let events: Vec<_> = (0..SCAN_TEAMS.len())
                    .filter(|&side| changed[side])
                    .map(|side| {
                        self.scan_event(
                            side,
                            self.prev_scan_charges[side].unwrap_or(0),
                            self.prev_scan_next_in[side]
                                .map(|left| left.saturating_sub(elapsed - remaining)),
                        )
                    })
                    .collect();
                if !events.is_empty() {
                    updates.push(SkippedTick { tick, events });
                }
            }
        }
        (changed_now, updates)
    }

    fn scan_event(&self, side: usize, charges: u8, next_charge_in: Option<u32>) -> EventKind {
        EventKind::Scan {
            team: SCAN_TEAMS[side],
            charges,
            next_charge_in,
            radars: self.active_radars[side]
                .iter()
                .map(|radar| RadarView {
                    at: radar.at,
                    ticks_left: radar.ticks_left,
                    found: radar.found,
                })
                .collect(),
        }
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
        let hidden = !banish_nodraw_exempt
            && (effects_bits & unit_state::EF_NODRAW != 0
                || state64 & unit_state::OUT_OF_GAME != 0);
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

    fn read_felled_trees(
        &self,
        spec_ent: Option<&Entity>,
        rad_ent: Option<&Entity>,
        dire_ent: Option<&Entity>,
    ) -> Vec<u32> {
        let (paths, ent) = if let Some(e) = spec_ent
            && !self.spectator_data.world_tree_words.is_empty()
        {
            (&self.spectator_data, e)
        } else if let Some(e) = rad_ent {
            (&self.radiant_data, e)
        } else if let Some(e) = dire_ent {
            (&self.dire_data, e)
        } else {
            return Vec::new();
        };

        let mut felled = Vec::new();
        let total = world_tree_count();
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
                    && let Some(dotaoss_idx) = trm_to_dotaoss_tree(trm_id)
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
        let trees = &crate::map_data::dota_map_data().trees;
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
                active_for,
                ready_after: Some(ready_after),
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
                    max,
                    restock_left,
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
    /// `CDOTA_DataRadiant` / `CDOTA_DataDire`, emitting `EventKind::NeutralCrafting` on change
    /// and synthesizing `Order::CraftNeutral` whenever `m_vecTimesCrafted[t]` increments.
    fn step_neutral_crafting(
        &mut self,
        dotaoss_tick: u32,
        schedule: rules::Schedule,
        rad_ent: Option<&Entity>,
        dire_ent: Option<&Entity>,
        seat_current_neutral: &FxHashMap<SlotId, NeutralEquipmentView>,
        events: &mut Vec<EventKind>,
    ) {
        let cat = catalogue();
        let game_secs = dotaoss_core::neutral_game_seconds(dotaoss_tick, schedule);
        let seats = self.active_seats.clone();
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
                        .and_then(|eq| tier_artifacts.iter().position(|&a| a == eq.artifact))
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
                    self.orders.push_synthetic(
                        seat.slot,
                        Order::CraftNeutral {
                            artifact: artifact_idx,
                            enchantment: enchantment_idx,
                        },
                    );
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
            let view = NeutralCraftingView {
                slot: seat.slot,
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
            };

            let prev_view = self.prev_neutral_crafting.get(&seat.slot);
            let meaningful =
                madstone > 0 || crafted_tier > 0 || offer_tier.is_some() || prev_view.is_some();
            if meaningful && prev_view != Some(&view) && events.len() < MAX_EVENTS_PER_BATCH {
                self.prev_neutral_crafting.insert(seat.slot, view.clone());
                events.push(EventKind::NeutralCrafting(Box::new(view)));
            }
        }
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
fn dist_sq_vec2(a: Vec2, b: Vec2) -> u128 {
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
    items.iter().chain(stash).flatten().find_map(|item| {
        (item.id == ItemId::BOTTLE)
            .then_some(item.rune)?
            .map(|r| r.kind)
    })
}

#[allow(clippy::too_many_arguments)]
fn advance_lotus_pools(
    dotaoss_tick: u32,
    schedule: rules::Schedule,
    prev_growth_cycles: &mut u32,
    pool_counts: &mut FxHashMap<EntityId, u8>,
    pools: &mut [PoolView],
    units: &[UnitView],
    plucks: &[(SlotId, Option<EntityId>, Option<Vec2>, u32)],
    events: &mut Vec<EventKind>,
) {
    let tier = dotaoss_core::grown_at(dotaoss_tick, schedule);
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
            for _ in 0..added {
                if events.len() < MAX_EVENTS_PER_BATCH {
                    events.push(EventKind::LotusGrown {
                        pool: pool.id,
                        tier,
                    });
                }
            }
        }
    }
    for &(_slot, hero_eid, hero_pos, delta) in plucks {
        let target_pool = if let Some(hp) = hero_pos {
            pools
                .iter()
                .filter_map(|p| {
                    let ppos = units
                        .binary_search_by_key(&p.id, |u| u.id)
                        .ok()
                        .map(|i| units[i].pos)?;
                    let dist = dist_sq_vec2(hp, ppos);
                    let empty_penalty = if pool_counts.get(&p.id).copied().unwrap_or(0) == 0 {
                        1u8
                    } else {
                        0u8
                    };
                    // `dist_sq_vec2` returns Q32.32 (`world_units^2 << 32`).
                    Some((
                        p.id,
                        (dist > ((1600u128 * 1600) << 32), empty_penalty, dist),
                    ))
                })
                .min_by_key(|&(_, key)| key)
                .map(|(id, _)| id)
        } else {
            pools
                .iter()
                .max_by_key(|p| pool_counts.get(&p.id).copied().unwrap_or(0))
                .map(|p| p.id)
        };
        if let Some(pid) = target_pool {
            let entry = pool_counts.entry(pid).or_insert(0);
            let count = delta.min(u32::from(dotaoss_core::POOL_MAX_LOTUSES)) as u8;
            *entry = entry.saturating_sub(count);
            for _ in 0..count {
                if events.len() < MAX_EVENTS_PER_BATCH {
                    events.push(EventKind::LotusPlucked {
                        pool: pid,
                        unit: hero_eid,
                        tier,
                    });
                }
            }
        }
    }
    for pool in pools.iter_mut() {
        let lotuses = pool_counts.get(&pool.id).copied().unwrap_or(0);
        pool.lotuses = lotuses;
        pool.next_in = (lotuses < dotaoss_core::POOL_MAX_LOTUSES)
            .then(|| dotaoss_core::next_growth_in(dotaoss_tick, schedule));
    }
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
    let gained = level > *previous;
    *previous = (*previous).max(level);
    if standing && gained && level >= 2 && events.len() < MAX_EVENTS_PER_BATCH {
        events.push(EventKind::LevelUp { unit, level });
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
    (serial == handle.serial()).then(|| EntityId {
        idx: handle.index(),
        generation: generations[index],
    })
}

fn projectile_body_position(
    entities: &Entities,
    layouts: &FxHashMap<u32, UnitClassLayout>,
    handle: Handle,
) -> Option<((f64, f64), Team)> {
    let entity = entities
        .by_handle(handle)
        .filter(|entity| entity.is_active())?;
    let (pos, team) = if let Some(layout) = layouts.get(&entity.class_id()) {
        (
            layout.pos.read_source2(entity)?,
            read_i32(entity, layout.team.as_ref()),
        )
    } else {
        let pos = PosPaths::resolve(entities, entity.class_id()).read_source2(entity)?;
        let team_path = entities.path(entity.class_id(), "m_iTeamNum").ok();
        (pos, read_i32(entity, team_path.as_ref()))
    };
    Some((pos, team.and_then(team_from_dota).unwrap_or(Team::Neutral)))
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
        .then_some(EntityId { idx, generation })
    };
    move |source, linear, target| {
        let aim = if linear {
            ProjectileAim::Linear
        } else {
            ProjectileAim::Tracking(identify(target?)?)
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

fn unit_hull(
    map: &dotaoss_core::MapDef,
    kind: UnitKind,
    hero: Option<HeroId>,
    neutral: Option<NeutralId>,
    team: Team,
    pos: Vec2,
) -> (Fixed, Fixed) {
    if let Some(def) = dotaoss_core::unit_definition(
        map,
        UnitIdentity {
            kind,
            hero,
            neutral,
            team,
            pos,
        },
    ) {
        return (Fixed::from_int(def.collision), Fixed::from_int(def.bound));
    }
    match kind {
        UnitKind::LotusPool => (
            Fixed::from_int(dotaoss_core::LOTUS_POOL.collision),
            Fixed::from_int(dotaoss_core::LOTUS_POOL.bound),
        ),
        UnitKind::Hero => (Fixed::from_int(24), Fixed::from_int(24)),
        UnitKind::Tower => (Fixed::from_int(144), Fixed::from_int(144)),
        UnitKind::Ancient => (Fixed::from_int(160), Fixed::from_int(160)),
        UnitKind::Barracks => (Fixed::from_int(128), Fixed::from_int(128)),
        UnitKind::Fountain => (Fixed::from_int(160), Fixed::from_int(160)),
        UnitKind::CreepMelee
        | UnitKind::CreepRanged
        | UnitKind::CreepFlagbearer
        | UnitKind::CreepSiege
        | UnitKind::CreepNeutral => (Fixed::from_int(16), Fixed::from_int(16)),
        UnitKind::Ward | UnitKind::WardSentry | UnitKind::WardCombat => {
            (Fixed::from_int(8), Fixed::from_int(8))
        }
        UnitKind::Courier => (Fixed::from_int(16), Fixed::from_int(16)),
        UnitKind::Roshan => (Fixed::from_int(24), Fixed::from_int(24)),
        _ => (Fixed::from_int(24), Fixed::from_int(24)),
    }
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
        (unit_state::MUTED | unit_state::HEXED, StatusFlags::MUTED),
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
    if state64 & unit_state::SILENCED != 0 || state64 & unit_state::HEXED != 0 {
        status_bits |= StatusFlags::SILENCED;
    }
    if state64 & unit_state::ROOTED != 0 {
        status_bits |= StatusFlags::ROOTED;
    }
    // Source 2 sets `ATTACK_IMMUNE` for many non-ethereal states (PA Blur, Shadow Realm,
    // Guardian Angel, Cold Embrace, Watchers, Outposts, Fountain Spawn Invulnerability).
    // Only set `StatusFlags::ETHEREAL` (and ethereal disarm) when an actual ethereal modifier
    // is active alongside `ATTACK_IMMUNE`.
    let has_ethereal_effect = mod_flags.is_ethereal
        || effects.iter().any(|e| {
            matches!(
                e.id,
                EffectId::GHOST_FORM
                    | EffectId::NECROPHOS_GHOST_SHROUD
                    | EffectId::PUGNA_DECREPIFY
                    | EffectId::PUGNA_DECREPIFY_ALLY
                    | EffectId::PIERCE_THE_VEIL
                    | EffectId::SPECTRAL_SLUG_ETHEREAL
                    | EffectId::NECROPHOS_DEATH_SEEKER_HIDE
            )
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
    if state64 & (unit_state::DISARMED | unit_state::HEXED) != 0
        || (is_ethereal && !attack_immune_can_attack)
    {
        status_bits |= StatusFlags::DISARMED;
    }
    if state64 & unit_state::INVISIBLE != 0 {
        status_bits |= StatusFlags::INVISIBLE;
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
    if mod_flags.song_sleep && (status_bits & StatusFlags::INVULNERABLE != 0) {
        status_bits |= StatusFlags::SONG_SLEEP_ONLY;
    }
    if mod_flags.has_slow || derived_slowed {
        status_bits |= StatusFlags::SLOWED;
    }
    if mod_flags.has_dot {
        status_bits |= StatusFlags::DOT;
    }
    if has_cast {
        status_bits |= StatusFlags::CASTING;
    }
    if has_channel {
        status_bits |= StatusFlags::CHANNELLING;
    }
    status_bits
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
    watch.show_raised_maximum(&mut kit.abilities);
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

fn scepter_choice_order(option: u8) -> Order {
    Order::ChooseUpgrade {
        upgrade: dotaoss_proto::UpgradeKind::Scepter,
        option,
    }
}

fn should_read_controllable_unit_kit(
    kind: ClassKind,
    team: Team,
    owner: Option<SlotId>,
    controllable_mask: u64,
) -> bool {
    match kind {
        ClassKind::SpiritBear => true,
        ClassKind::Summon | ClassKind::NeutralCreep => team != Team::Neutral,
        ClassKind::LaneCreep | ClassKind::SiegeCreep => owner.is_some() || controllable_mask != 0,
        _ => false,
    }
}

fn resolve_unit_ability_slot(
    slot: SlotId,
    actor_src: Option<u32>,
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
                    .and_then(|parent| unit_ab_id_map.get(&(actor, parent)).copied())
            })
        })
        .or_else(|| ab_map.get(&(slot, ent_idx)).copied())
}

/// Returns `true` when `target_ent_idx` is a non-networked handle in a hero's `m_vecAbilities`
/// strictly after its talent / `special_bonus_*` slots (e.g. Dota Plus High Five, Guild Banner,
/// and seasonal consumables that Source 2 omits from spectator entity updates).
fn is_post_talent_non_networked_ability_slot<'a>(
    target_ent_idx: u32,
    slots: impl IntoIterator<Item = (usize, u32, Option<&'a str>)>,
) -> bool {
    let mut last_talent_slot: Option<usize> = None;
    let mut target_slot: Option<usize> = None;
    for (slot_idx, handle_idx, key) in slots {
        if key.is_some_and(|k| k.starts_with("special_bonus_")) {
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
        let slot = SlotId(0);
        let mut talents = dotaoss_proto::TalentView {
            slot,
            learned: Talents::default(),
            attribute_bonus: 0,
            may_learn: Some(Talents::default()),
            may_learn_attribute_bonus: Some(true),
        };
        converter.synthesize_talent_orders(&BTreeMap::from([(slot, talents)]));
        talents.learned = talents.learned.with(TalentSlot(0));
        talents.attribute_bonus = 2;
        talents.may_learn_attribute_bonus = Some(false);
        converter.synthesize_talent_orders(&BTreeMap::from([(slot, talents)]));
        let orders: Vec<_> = converter
            .orders
            .drain_tick()
            .into_iter()
            .map(|o| o.order)
            .collect();
        assert_eq!(
            orders,
            [
                Order::LearnTalent {
                    talent: TalentSlot(0)
                },
                Order::LearnAttributeBonus,
                Order::LearnAttributeBonus,
            ]
        );
        // An automatic attribute-bonus grant without an available skill point must not synthesize
        // an illegal `Order::LearnAttributeBonus`.
        talents.attribute_bonus = 3;
        converter.synthesize_talent_orders(&BTreeMap::from([(slot, talents)]));
        assert!(converter.orders.drain_tick().is_empty());
    }

    #[test]
    fn a_level_gained_while_dead_is_not_emitted_on_respawn() {
        let mut levels = FxHashMap::default();
        let slot = SlotId(0);
        let hero = EntityId {
            idx: 10,
            generation: 1,
        };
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
            Some(SlotId(0)),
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
            Some(SlotId(3)),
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
        unit_ab_map.insert((100, 101), (AbilitySlot(0), false));
        unit_ab_map.insert((200, 201), (AbilitySlot(0), false));
        unit_ab_id_map.insert((100, hightail), (AbilitySlot(0), false));
        unit_ab_id_map.insert((200, hightail), (AbilitySlot(0), false));

        // Multi-unit order sends actor=Wolf A (#100) with ability_id=Wolf B's entity (#201).
        assert_eq!(
            resolve_unit_ability_slot(
                SlotId(0),
                Some(100),
                201,
                Some(hightail),
                &unit_ab_map,
                &unit_ab_id_map,
                &ab_map,
            ),
            Some((AbilitySlot(0), false))
        );
        // Unrelated unit without that ability must NOT falsely match.
        assert_eq!(
            resolve_unit_ability_slot(
                SlotId(0),
                Some(300),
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

    fn test_player_view(slot: SlotId, team: Team) -> PlayerView {
        PlayerView {
            slot,
            team,
            hero: HeroId::AXE,
            unit: None,
            level: 1,
            xp: 0,
            gold: Some(600),
            stash: None,
            kit: None,
            kills: 0,
            deaths: 0,
            assists: 0,
            respawn_left: 0,
            creep_score: None,
            seen_at: Some(100),
            backpack: None,
            bought_back_at: None,
            buyback: None,
            upgrades: None,
            scepter_active: None,
            current_net_worth: None,
            courier_bag: None,
            courier_respawn_left: None,
            reliable_gold: None,
            abandoned: false,
            death_cost: None,
            death_time: None,
        }
    }

    fn test_unit_view(id: EntityId, team: Team, seen_by: SeenBy) -> UnitView {
        UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id,
            kind: UnitKind::Hero,
            team,
            pos: Vec2::from_ints(5000, 5000),
            facing: dotaoss_proto::Angle::default(),
            hp: 500,
            max_hp: 500,
            mana: 0,
            max_mana: 0,
            move_speed: Fixed::from_int(300),
            attack_damage: 50,
            attack_damage_min: 50,
            attack_damage_max: 50,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::from_int(150),
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(24),
            bound: Fixed::from_int(24),
            vision_radius: Some(Fixed::from_int(800)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: Some(HeroId::AXE),
            owner: None,
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            seen_by: Some(seen_by),
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            channel: None,
            creep_tier: None,
            action_phase: None,
            ability_layout_epoch: 0,
            active_item: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        }
    }

    #[test]
    fn project_pings_filters_off_map_spots_and_handles_non_unit_targets_safely() {
        let mut converter = Converter::new(&ConvertOptions::default());
        converter.player_id_to_slot.insert(0, SlotId(0));
        // Reserve entity indices 10 (visible enemy), 11 (fogged enemy), 12 (shop non-unit).
        converter.slot_serial.resize(16, None);
        converter.slot_generation.resize(16, 0);
        for idx in [10usize, 11] {
            converter.slot_serial[idx] = Some(1);
            converter.slot_generation[idx] = 1;
        }
        let vis_id = EntityId {
            idx: 10,
            generation: 1,
        };
        let fog_id = EntityId {
            idx: 11,
            generation: 1,
        };
        let mut view = WorldView {
            tick: 100,
            ..Default::default()
        };
        view.players
            .push(test_player_view(SlotId(0), Team::Radiant));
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
        ];
        let heard = converter.project_pings_with_lookup(pings, &view, |h| match h.index() {
            10 => Some((10, Some(ClassKind::Hero(Some(HeroId::AXE))))),
            11 => Some((11, Some(ClassKind::Hero(Some(HeroId::AXE))))),
            12 => Some((12, Some(ClassKind::Ignore))),
            _ => None,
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
            ]
        );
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
        let (now, between) = converter.advance_scans(1090, 190, |_, _| true);
        assert_eq!(now, [true, false]);
        assert_eq!(
            between.iter().map(|step| step.tick).collect::<Vec<_>>(),
            [130, 160]
        );
        for step in between {
            let [EventKind::Scan { radars, .. }] = &step.events[..] else {
                panic!("missing look")
            };
            assert!(!radars[0].found);
            assert_eq!(radars[0].ticks_left, 340 - step.tick);
        }
        let radar = converter.active_radars[0][0];
        assert!(radar.found);
        assert_eq!(radar.ticks_left, 150);
        assert_eq!(
            converter.advance_scans(1090, 191, |_, _| false).0,
            [false; 2]
        );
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
        let (now, between) = converter.advance_scans(2000, 1100, |_, _| {
            panic!("an earlier look can only use the last sample")
        });
        assert_eq!(now, [false; 2]);
        assert_eq!(between.last().map(|step| step.tick), Some(340));
        assert!(between.len() <= dotaoss_proto::MAX_SKIPPED_TICKS);
        for (team, radars) in SCAN_TEAMS.into_iter().zip(&converter.active_radars) {
            assert!(radars.is_empty());
            for age in 0..MAX_SCAN_RADARS as u32 {
                let at = Vec2::from_ints(age as i32, 0);
                let first_missing = between
                    .iter()
                    .find(|step| {
                        step.events.iter().any(|event| {
                            matches!(event, EventKind::Scan { team: side, radars, .. }
                                if *side == team && radars.iter().all(|radar| radar.at != at))
                        })
                    })
                    .map(|step| step.tick);
                assert_eq!(first_missing, Some(340 - age));
            }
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
        let t4_left = EntityId {
            idx: 101,
            generation: 1,
        };
        let t4_right = EntityId {
            idx: 102,
            generation: 1,
        };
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
        let pool_a = EntityId {
            idx: 1017,
            generation: 1,
        };
        let pool_b = EntityId {
            idx: 1018,
            generation: 1,
        };
        let hero_id = EntityId {
            idx: 10,
            generation: 1,
        };
        let mut units = vec![
            UnitView {
                activity: Default::default(),
                objective_ready: None,
                deny: None,
                barriers: Vec::new(),
                id: pool_a,
                kind: UnitKind::LotusPool,
                team: Team::Neutral,
                pos: Vec2::from_ints(1500, 12000),
                facing: dotaoss_proto::Angle::default(),
                hp: 450,
                max_hp: 450,
                mana: 0,
                max_mana: 0,
                move_speed: Fixed::ZERO,
                attack_damage: 0,
                attack_damage_min: 0,
                attack_damage_max: 0,
                hp_regen: Fixed::ZERO,
                mana_regen: Fixed::ZERO,
                attack_range: Fixed::ZERO,
                attack_time: 1700,
                attack_point: 300,
                attack_speed: 100,
                attack_speed_fraction: 0,
                armor: Fixed::ZERO,
                magic_resist: Fixed::ZERO,
                status_resist: Fixed::ZERO,
                evasion: Fixed::ZERO,
                collision: Fixed::from_int(80),
                bound: Fixed::from_int(80),
                vision_radius: Some(Fixed::from_int(500)),
                true_sight_radius: Some(Fixed::ZERO),
                statuses: StatusFlags::default(),
                attributes: Attributes::ZERO,
                primary: None,
                hero: None,
                owner: None,
                level: 1,
                abilities: Vec::new(),
                items: Vec::new(),
                effects: Vec::new(),
                town_portal: None,
                neutral_creep: None,
                cast: None,
                queue: Vec::new(),
                seen_by: None,
                hit_health: None,
                vision_grant: None,
                cast_rates: None,
                gathering: None,
                lit_for: None,
                forced: None,
                channel: None,
                creep_tier: None,
                action_phase: None,
                ability_layout_epoch: 0,
                active_item: None,
                controllable_by: None,
                is_illusion: false,
                model_team_override: None,
                neutral: None,
                control_host: None,
                template: None,
                summoned_by: None,
            },
            UnitView {
                activity: Default::default(),
                objective_ready: None,
                deny: None,
                barriers: Vec::new(),
                id: pool_b,
                kind: UnitKind::LotusPool,
                team: Team::Neutral,
                pos: Vec2::from_ints(14500, 3500),
                facing: dotaoss_proto::Angle::default(),
                hp: 450,
                max_hp: 450,
                mana: 0,
                max_mana: 0,
                move_speed: Fixed::ZERO,
                attack_damage: 0,
                attack_damage_min: 0,
                attack_damage_max: 0,
                hp_regen: Fixed::ZERO,
                mana_regen: Fixed::ZERO,
                attack_range: Fixed::ZERO,
                attack_time: 1700,
                attack_point: 300,
                attack_speed: 100,
                attack_speed_fraction: 0,
                armor: Fixed::ZERO,
                magic_resist: Fixed::ZERO,
                status_resist: Fixed::ZERO,
                evasion: Fixed::ZERO,
                collision: Fixed::from_int(80),
                bound: Fixed::from_int(80),
                vision_radius: Some(Fixed::from_int(500)),
                true_sight_radius: Some(Fixed::ZERO),
                statuses: StatusFlags::default(),
                attributes: Attributes::ZERO,
                primary: None,
                hero: None,
                owner: None,
                level: 1,
                abilities: Vec::new(),
                items: Vec::new(),
                effects: Vec::new(),
                town_portal: None,
                neutral_creep: None,
                cast: None,
                queue: Vec::new(),
                seen_by: None,
                hit_health: None,
                vision_grant: None,
                cast_rates: None,
                gathering: None,
                lit_for: None,
                forced: None,
                channel: None,
                creep_tier: None,
                action_phase: None,
                ability_layout_epoch: 0,
                active_item: None,
                controllable_by: None,
                is_illusion: false,
                model_team_override: None,
                neutral: None,
                control_host: None,
                template: None,
                summoned_by: None,
            },
        ];
        units.sort_unstable_by_key(|u| u.id);
        let mut pools = vec![
            PoolView {
                id: pool_a,
                tier: dotaoss_proto::LotusTier::Healing,
                lotuses: 0,
                next_in: None,
            },
            PoolView {
                id: pool_b,
                tier: dotaoss_proto::LotusTier::Healing,
                lotuses: 0,
                next_in: None,
            },
        ];
        let mut prev_cycles = 0u32;
        let mut counts = FxHashMap::default();
        let mut events = Vec::new();

        // At 3:00 post-horn, both pools grow 1 Healing Lotus.
        let t_3m = schedule.horn + dotaoss_core::POOL_GROWTH.first;
        advance_lotus_pools(
            t_3m,
            schedule,
            &mut prev_cycles,
            &mut counts,
            &mut pools,
            &units,
            &[],
            &mut events,
        );
        assert_eq!(pools[0].lotuses, 1);
        assert_eq!(pools[1].lotuses, 1);
        assert_eq!(
            events
                .iter()
                .filter(|e| matches!(e, EventKind::LotusGrown { .. }))
                .count(),
            2
        );

        // Hero standing near pool_a plucks 1 lotus (`m_iLotusesTaken` delta = 1).
        events.clear();
        advance_lotus_pools(
            t_3m + 30,
            schedule,
            &mut prev_cycles,
            &mut counts,
            &mut pools,
            &units,
            &[(
                SlotId(0),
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
            SlotId(0),
            Order::Buy {
                item: ItemId::TANGO,
            },
        );
        dec.push_synthetic(
            SlotId(0),
            Order::Learn {
                slot: AbilitySlot(0),
            },
        );
        dec.push_synthetic(
            SlotId(0),
            Order::Move {
                target: dotaoss_proto::Target::Pos(Vec2::from_ints(1000, 1000)),
            },
        );
        dec.push_synthetic(
            SlotId(0),
            Order::Attack {
                target: dotaoss_proto::Target::Pos(Vec2::from_ints(2000, 2000)),
            },
        );
        dec.retain_pause_legal();
        let kept = dec.drain_tick();
        assert_eq!(
            kept.len(),
            2,
            "retain_pause_legal must keep Buy + Learn and drop Move + Attack: {kept:?}"
        );
        assert!(matches!(kept[0].order, Order::Buy { .. }));
        assert!(matches!(kept[1].order, Order::Learn { .. }));

        // Verify Converter::emit_pause_changed buffers pregame pause enter + exit in order and
        // flushes both after MatchStart (and ClientSession validates both cleanly).
        let mut conv = Converter::new(&ConvertOptions::default());
        conv.active_picks = vec![Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::AXE,
        }];
        let path =
            std::env::temp_dir().join(format!("dotaoss_test_a8_pause_{}.drp", std::process::id()));
        let mut writer = ReplayWriter::create(&path, None).expect("create replay");
        conv.emit_pause_changed(
            10,
            PauseView {
                paused_by: None,
                resume_countdown_ticks: 0,
                unpause_locked_ticks: 0,
            },
            &mut writer,
        );
        conv.emit_pause_changed(
            10,
            PauseView {
                paused_by: None,
                resume_countdown_ticks: dotaoss_proto::PAUSE_RESUME_TICKS,
                unpause_locked_ticks: 0,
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
        let mut session: Option<dotaoss_client::ClientSession> = None;
        let mut join = dotaoss_replay::keyframes::JoinSkip::default();
        loop {
            while let Ok(Some(rec)) = reader.next_message::<ReplayRecord>() {
                if !join.admits(&rec) {
                    continue;
                }
                if let ReplayRecord::Msg(msg) = rec {
                    if let ServerMsg::MatchStart { ref info } = msg {
                        let statics = dotaoss_client::MatchStatic::new(info).expect("match static");
                        session = Some(dotaoss_client::ClientSession::spectator(
                            statics,
                            dotaoss_client::SessionOptions::default(),
                        ));
                    } else if let ServerMsg::PauseChanged { tick, pause } = msg {
                        pauses.push((tick, pause));
                        if let Some(s) = session.as_mut() {
                            s.ingest(msg, &mut ())
                                .expect("ClientSession must accept PauseChanged");
                            assert_eq!(s.pause(), Some(pause));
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
        assert_eq!(pauses[0].1.resume_countdown_ticks, 0);
        assert_eq!(
            pauses[1].1.resume_countdown_ticks,
            dotaoss_proto::PAUSE_RESUME_TICKS
        );
    }

    fn converter_with_tick_budget(max_ticks: u32) -> Converter {
        let mut conv = Converter::new(&ConvertOptions {
            max_ticks,
            ..ConvertOptions::default()
        });
        conv.active_picks = vec![Pick {
            slot: SlotId(0),
            team: Team::Radiant,
            hero: HeroId::AXE,
        }];
        conv
    }

    fn empty_tick(tick: u32) -> BufferedTick {
        BufferedTick {
            tick,
            demo_tick: tick,
            cameras: [None; MAX_SEATS],
            orders: Vec::new(),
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
            ticks_left: Some(100),
            ticks_total: Some(180),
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
            ticks_left: Some(100),
            ticks_total: Some(120),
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
        let pool_a = EntityId {
            idx: 1017,
            generation: 1,
        };
        let pool_b = EntityId {
            idx: 1018,
            generation: 1,
        };
        let hero_id = EntityId {
            idx: 10,
            generation: 1,
        };
        let mk_pool_unit = |id: EntityId, pos: Vec2| UnitView {
            activity: Default::default(),
            objective_ready: None,
            deny: None,
            barriers: Vec::new(),
            id,
            kind: UnitKind::LotusPool,
            team: Team::Neutral,
            pos,
            facing: dotaoss_proto::Angle::default(),
            hp: 450,
            max_hp: 450,
            mana: 0,
            max_mana: 0,
            move_speed: Fixed::ZERO,
            attack_damage: 0,
            attack_damage_min: 0,
            attack_damage_max: 0,
            hp_regen: Fixed::ZERO,
            mana_regen: Fixed::ZERO,
            attack_range: Fixed::ZERO,
            attack_time: 1700,
            attack_point: 300,
            attack_speed: 100,
            attack_speed_fraction: 0,
            armor: Fixed::ZERO,
            magic_resist: Fixed::ZERO,
            status_resist: Fixed::ZERO,
            evasion: Fixed::ZERO,
            collision: Fixed::from_int(80),
            bound: Fixed::from_int(80),
            vision_radius: Some(Fixed::from_int(500)),
            true_sight_radius: Some(Fixed::ZERO),
            statuses: StatusFlags::default(),
            attributes: Attributes::ZERO,
            primary: None,
            hero: None,
            owner: None,
            level: 1,
            abilities: Vec::new(),
            items: Vec::new(),
            effects: Vec::new(),
            channel: None,
            town_portal: None,
            neutral_creep: None,
            cast: None,
            queue: Vec::new(),
            seen_by: None,
            hit_health: None,
            vision_grant: None,
            cast_rates: None,
            gathering: None,
            lit_for: None,
            forced: None,
            ability_layout_epoch: 0,
            active_item: None,
            creep_tier: None,
            action_phase: None,
            controllable_by: None,
            is_illusion: false,
            model_team_override: None,
            neutral: None,
            control_host: None,
            template: None,
            summoned_by: None,
        };
        let units = vec![
            mk_pool_unit(pool_a, Vec2::from_ints(1500, 12000)),
            mk_pool_unit(pool_b, Vec2::from_ints(14500, 3500)),
        ];
        let mut pools = vec![
            PoolView {
                id: pool_a,
                tier: dotaoss_proto::LotusTier::Healing,
                lotuses: 0,
                next_in: None,
            },
            PoolView {
                id: pool_b,
                tier: dotaoss_proto::LotusTier::Healing,
                lotuses: 1,
                next_in: None,
            },
        ];
        let mut counts = FxHashMap::default();
        counts.insert(pool_a, 0);
        counts.insert(pool_b, 1);
        let mut prev_cycles = 1;
        let t_after_3m = schedule.horn + dotaoss_core::POOL_GROWTH.first + 30;
        let mut events = Vec::new();
        // Hero stands 500u from empty pool_a and >15,000u from non-empty pool_b.
        // With the missing `<< 32` scale shift, both pools appear `> 1600*1600` in Q32.32 so
        // `empty_penalty` falsely picks pool_b 15,000 units across the map!
        advance_lotus_pools(
            t_after_3m,
            schedule,
            &mut prev_cycles,
            &mut counts,
            &mut pools,
            &units,
            &[(
                SlotId(0),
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
            live_unit_ids.insert(
                10 + i,
                EntityId {
                    idx: 10 + i,
                    generation: 1,
                },
            );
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
            slot: SlotId(0),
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
