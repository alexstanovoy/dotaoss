//! Streaming Source 2 `.dem` / `.dem.zst` to `bota` `.brp` converter.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::Instant;

use bota_proto::limits::{
    HERO_ITEM_SLOTS, MAX_EVENTS_PER_BATCH, MAX_LOTUS_POOLS, MAX_PLANTED_TREES, MAX_SNAPSHOT_LOOT,
    MAX_SNAPSHOT_RUNES, MAX_VIEW_UNITS, STASH_SLOTS,
};
use bota_proto::{
    AbilitySlot, AbortReason, Attribute, Attributes, BuybackView, CreepScore, CreepTier, EntityId,
    EventKind, Fixed, GlyphView, HeroId, Inflictor, ItemId, ItemSlot, Kit, LairView, LootView,
    LotusTier, MatchLeave, MatchStats, NeutralId, ObjectiveKind, Pick, PlantedTreeView, PlayerView,
    PoolView, ReplayRecord, RuneView, SeenBy, ServerMsg, SlotId, SlotOrder, SlotStats, StatusFlags,
    StockView, Team, TreeKind, UnitKind, UnitView, Vec2, WorldView,
};
use bota_replay::limits::DEFAULT_REPLAY_MAX_BYTES;
use bota_replay::writer::ReplayWriter;
use dotadem::combat_log::{CombatLogBuffer, CombatLogNames};
use dotadem::{
    Classes, CombatLogEntry, DemoMessage, DemoReader, Entities, Entity, FieldPath, FrameKind,
    Handle, Limits, Message, Serializers, StringTables, TickClock,
};
use rustc_hash::FxHashMap;

use crate::catalogue::catalogue;
use crate::events::{EventContext, project_combat_log_entry};
use crate::fields::{
    PosPaths, attack_timings_ms, deadline_to_ticks_left, entity_name, f32_to_fixed,
    game_time_to_tick, indexed, paths, pct_to_fixed, read_bool, read_f32, read_i32, read_player_id,
    read_u32, team_from_dota, unit_name, unit_state,
};
use crate::kit::{
    KitFieldCache, NeutralSlotSnapshot, read_courier_items, read_hero_kit, resolve_item_id,
    rune_from_dota,
};
use crate::map_data::{build_match_info, trm_to_bota_tree, world_tree_count};
use crate::modifiers::ModifierTracker;
use crate::orders::{OrderContext, OrderDecoder};
use crate::projectiles::ProjectileTracker;
use crate::stats::ConvertStats;
use crate::{ConvertError, ConvertOptions};

const ZSTD_MAGIC: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
const MAX_ZSTD_WINDOW_LOG: u32 = 27;
const MAX_PREGAME_BUFFER_TICKS: usize = 3_600;
const MAX_ENTITY_SLOTS: usize = 16_384;
const VISIBILITY_WORDS: usize = 256;
const WORLD_TREE_WORDS: usize = 64;
const MAX_STOCK_SLOTS: usize = 32;
const MAX_PLAYER_RESOURCE_SLOTS: usize = 24;
const TEAM_DATA_SLOTS: usize = 5;

const DOTA_STATE_PRE_GAME: i32 = 4;
const DOTA_STATE_GAME_IN_PROGRESS: i32 = 5;
const DOTA_STATE_POST_GAME: i32 = 6;
const DOTA_CONNECTION_ABANDONED: i32 = 4;

/// Converts a `.dem` or `.dem.zst` file on disk into a `.brp` file.
pub fn convert_file(
    input: &Path,
    output: &Path,
    options: &ConvertOptions,
) -> Result<ConvertStats, ConvertError> {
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
    let mut stats = convert_reader(BufReader::new(file), output, options)?;
    stats.input_bytes = meta.len();
    Ok(stats)
}

/// Converts a `.dem` or `.dem.zst` byte stream into a `.brp` file on disk.
pub fn convert_reader<R: Read>(
    mut reader: R,
    output: &Path,
    options: &ConvertOptions,
) -> Result<ConvertStats, ConvertError> {
    let start = Instant::now();
    let mut head = [0u8; 4];
    let n = read_up_to(&mut reader, &mut head).map_err(|e| ConvertError::Io {
        path: "<reader>".into(),
        source: e,
    })?;
    if n < 4 {
        return Err(ConvertError::TruncatedInput);
    }

    let chained = std::io::Cursor::new(head).chain(reader);
    let mut stats = if head == ZSTD_MAGIC {
        let mut dec = zstd::stream::read::Decoder::new(chained).map_err(|e| {
            ConvertError::Decompress(format!("failed to initialize zstd decoder: {e}"))
        })?;
        dec.window_log_max(MAX_ZSTD_WINDOW_LOG).map_err(|e| {
            ConvertError::Decompress(format!("failed to set zstd window limit: {e}"))
        })?;
        let bounded = dec.take(options.max_unpacked_dem_bytes.saturating_add(1));
        run_conversion(BufReader::new(bounded), output, options)?
    } else {
        let bounded = chained.take(options.max_unpacked_dem_bytes.saturating_add(1));
        run_conversion(BufReader::new(bounded), output, options)?
    };
    stats.elapsed_ms = start.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    Ok(stats)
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
    output: &Path,
    options: &ConvertOptions,
) -> Result<ConvertStats, ConvertError> {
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

    let max_brp_bytes = options.max_brp_bytes.or(Some(DEFAULT_REPLAY_MAX_BYTES));
    let mut writer = ReplayWriter::open(
        Some(output),
        max_brp_bytes,
        options.meta_path.as_deref(),
        options.trailer,
    )
    .map_err(|e| ConvertError::Io {
        path: output.display().to_string(),
        source: e,
    })?;

    for frame_res in demo {
        let frame = frame_res.map_err(|e| ConvertError::Demo(e.to_string()))?;
        conv.stats.demo_frames += 1;

        let tick_info = clock
            .frame(frame.kind, frame.tick)
            .map_err(|e| ConvertError::Demo(e.to_string()))?;

        // Process ended ticks before applying the new frame.
        if let Some(ents) = entities.as_ref() {
            for ended in tick_info.ended {
                if ended.tick >= 0 {
                    conv.on_tick_end(
                        ended.tick as u32,
                        ents,
                        &tables,
                        &mut combat_log_buf,
                        &mut writer,
                    )?;
                }
            }
        }

        if frame.kind == FrameKind::Stop {
            break;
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

        if conv.stats.snapshots_emitted >= u64::from(options.max_ticks) {
            break;
        }
    }

    // Flush final tick if pending.
    if let Some(last) = clock.finish()
        && last.tick >= 0
        && let Some(ents) = entities.as_ref()
    {
        conv.on_tick_end(
            last.tick as u32,
            ents,
            &tables,
            &mut combat_log_buf,
            &mut writer,
        )?;
    }

    // Finalize buffered pregame if the replay ended before the 0:00 horn, then write MatchOver /
    // MatchAborted.
    conv.finish_match(entities.as_ref(), &mut writer)?;

    let write_stats = writer.finish_with_stats();
    conv.stats.truncated = write_stats.truncated;
    conv.stats.output_brp_bytes = write_stats.compressed_bytes;
    conv.stats.output_unpacked_bytes = write_stats.unpacked_bytes;
    Ok(conv.stats)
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
#[derive(Clone, Debug)]
struct UnitClassLayout {
    class_name: String,
    kind: ClassKind,
    pos: PosPaths,
    name_idx: Option<FieldPath>,
    unit_name_st_idx: Option<FieldPath>,
    unit_name_idx: Option<FieldPath>,
    team: Option<FieldPath>,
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
    attack_speed_pct: Option<FieldPath>,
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
    player_owner: Option<FieldPath>,
    is_phantom: Option<FieldPath>,
    is_clone: Option<FieldPath>,
    attack_cap: Option<FieldPath>,
    courier_respawn: Option<FieldPath>,
    abilities: Vec<Option<FieldPath>>,
    items: Vec<Option<FieldPath>>,
    rune_type: Option<FieldPath>,
    phys_item_handle: Option<FieldPath>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClassKind {
    Ignore,
    Hero(Option<HeroId>),
    Courier,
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
        );
        let needs_pos = needs_unit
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
            attack_speed_pct,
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
            courier_respawn,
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
                    "m_flAttackSpeedPercent",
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
            let mut arr = [None; 37];
            arr[1] = team;
            arr[2] = effects;
            arr[35] = rune_type;
            arr[36] = phys_item_handle;
            arr
        } else if kind == ClassKind::PlayerController {
            let [team, player_owner] = paths(entities, class_id, ["m_iTeamNum", "m_nPlayerID"]);
            let mut arr = [None; 37];
            arr[1] = team;
            arr[30] = player_owner;
            arr
        } else {
            [None; 37]
        };

        let abilities = if matches!(kind, ClassKind::Hero(_) | ClassKind::Courier) {
            indexed::<32>(entities, class_id, "m_vecAbilities", "").to_vec()
        } else {
            Vec::new()
        };
        let items = if matches!(
            kind,
            ClassKind::Hero(_) | ClassKind::Courier | ClassKind::LotusPool
        ) {
            indexed::<18>(entities, class_id, "m_hItems", "").to_vec()
        } else {
            Vec::new()
        };

        let [unit_name_st_idx, unit_name_idx] = if needs_unit {
            paths(
                entities,
                class_id,
                ["m_iUnitNameStringTableIndex", "m_iUnitNameIndex"],
            )
        } else {
            [None, None]
        };

        Self {
            class_name,
            kind,
            pos,
            name_idx,
            unit_name_st_idx,
            unit_name_idx,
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
            attack_speed_pct,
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
            courier_respawn,
            abilities,
            items,
            rune_type,
            phys_item_handle,
        }
    }
}

fn classify_class_name(class: &str) -> ClassKind {
    match class {
        "CDOTAPlayerController" => ClassKind::PlayerController,
        "CDOTA_Unit_Courier" => ClassKind::Courier,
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
        | "CDOTA_BaseNPC_Additive"
        | "CDOTA_Unit_Earth_Spirit_Stone" => ClassKind::Ignore,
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
        _ if class.starts_with("CDOTA_Unit_Hero_") => {
            ClassKind::Hero(catalogue().hero_by_name(class))
        }
        _ if class.starts_with("CDOTA_BaseNPC_") || class.starts_with("CDOTA_Unit_") => {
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

/// Cached paths on `CDOTAGamerulesProxy`.
#[derive(Default)]
struct GamerulesPaths {
    handle: Option<Handle>,
    game_state: Option<FieldPath>,
    game_paused: Option<FieldPath>,
    total_paused_ticks: Option<FieldPath>,
    pause_start_tick: Option<FieldPath>,
    game_start_time: Option<FieldPath>,
    game_winner: Option<FieldPath>,
    match_id64: Option<FieldPath>,
    good_glyph_cd: Option<FieldPath>,
    bad_glyph_cd: Option<FieldPath>,
    good_glyph_charges: Option<FieldPath>,
    bad_glyph_charges: Option<FieldPath>,
    good_glyph_active_end: Option<FieldPath>,
    bad_glyph_active_end: Option<FieldPath>,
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
            game_winner,
            match_id64,
            good_glyph_cd,
            bad_glyph_cd,
            good_glyph_charges,
            bad_glyph_charges,
            good_glyph_active_end,
            bad_glyph_active_end,
        ] = paths(
            entities,
            cls,
            [
                "m_pGameRules.m_nGameState",
                "m_pGameRules.m_bGamePaused",
                "m_pGameRules.m_nTotalPausedTicks",
                "m_pGameRules.m_nPauseStartTick",
                "m_pGameRules.m_flGameStartTime",
                "m_pGameRules.m_nGameWinner",
                "m_pGameRules.m_unMatchID64",
                "m_pGameRules.m_fGoodGlyphCooldown",
                "m_pGameRules.m_fBadGlyphCooldown",
                "m_pGameRules.m_iGoodGlyphCharges",
                "m_pGameRules.m_iBadGlyphCharges",
                "m_pGameRules.m_fGoodGlyphActiveEndTime",
                "m_pGameRules.m_fBadGlyphActiveEndTime",
            ],
        );
        self.game_state = game_state;
        self.game_paused = game_paused;
        self.total_paused_ticks = total_paused_ticks;
        self.pause_start_tick = pause_start_tick;
        self.game_start_time = game_start_time;
        self.game_winner = game_winner;
        self.match_id64 = match_id64;
        self.good_glyph_cd = good_glyph_cd;
        self.bad_glyph_cd = bad_glyph_cd;
        self.good_glyph_charges = good_glyph_charges;
        self.bad_glyph_charges = bad_glyph_charges;
        self.good_glyph_active_end = good_glyph_active_end;
        self.bad_glyph_active_end = bad_glyph_active_end;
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
    courier_handle: Vec<Option<FieldPath>>,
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
        if with_team_vec {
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
    hero_ent_idx: Option<u32>,
}

/// One buffered pregame tick before `MatchStart` is flushed (allows clean pregame hero-swap
/// recovery).
struct BufferedTick {
    tick: u32,
    orders: Vec<SlotOrder>,
    view: WorldView,
    events: Vec<EventKind>,
    leaves: Vec<SlotId>,
}

/// Core conversion state machine across ticks.
struct Converter {
    stats: ConvertStats,
    anonymize_names: bool,
    layouts: FxHashMap<u32, UnitClassLayout>,
    kit_cache: KitFieldCache,
    gamerules: GamerulesPaths,
    radiant_data: TeamDataPaths,
    dire_data: TeamDataPaths,
    spectator_data: TeamDataPaths,
    player_resource: PlayerResourcePaths,
    modifiers: ModifierTracker,
    projectiles: ProjectileTracker,
    orders: OrderDecoder,

    // Stable `EntityId` generation per Source 2 entity index (1..).
    slot_serial: Vec<Option<u32>>,
    slot_generation: Vec<u32>,
    // Track entity index -> (SlotId, AbilitySlot) and (SlotId, ItemSlot, ItemId) from last tick
    // so orders on the next tick resolve accurately even between updates.
    ability_entity_map: FxHashMap<(SlotId, u32), AbilitySlot>,
    item_entity_map: FxHashMap<(SlotId, u32), (ItemSlot, ItemId)>,
    // Remember structure entity info by (name, team) even after deletion so combat log deaths map.
    structure_index: FxHashMap<(String, Team), (EntityId, UnitKind, Vec2)>,
    // Remember primary hero `EntityId` once spawned so dead heroes keep their handle.
    hero_entity_id: FxHashMap<SlotId, EntityId>,
    // Remember last known hero key -> (SlotId, EntityId, Team) for combat log attribution.
    hero_key_map: FxHashMap<&'static str, (SlotId, EntityId, Team)>,
    // Remember last known neutral state per slot to emit NeutralEquipped / NeutralSlotState diffs.
    prev_neutral: FxHashMap<SlotId, NeutralSlotSnapshot>,
    // Remember last known level per hero to emit LevelUp events if combat log omits one.
    prev_hero_level: FxHashMap<SlotId, u8>,
    // Remember previously felled trees for TreeFelled / TreeGrew diff events.
    prev_felled_trees: Vec<u32>,
    // Track Roshan lair state for LairView.
    roshan_falls: u32,
    roshan_fell_at: Option<u32>,
    roshan_alive_seen: SeenBy,
    roshan_entity: Option<EntityId>,
    tormentor_entity: Option<EntityId>,
    // Track player controller entindex -> player_id.
    controller_to_player_id: FxHashMap<i32, i32>,
    // Track per-seat abandon state to emit `ReplayRecord::Leave` once.
    abandoned_slots: BTreeSet<SlotId>,
    leaves: Vec<MatchLeave>,

    // Match lifecycle state.
    file_info_match_id: Option<u64>,
    file_info_winner: Option<Team>,
    observed_winner: Option<Team>,
    match_started: bool,
    active_picks: Vec<Pick>,
    active_seats: Vec<SeatInfo>,
    player_id_to_slot: FxHashMap<i32, SlotId>,
    pregame_buffer: Vec<BufferedTick>,
    last_emitted_tick: Option<u32>,
    last_now_secs: Option<f32>,
    last_slot_stats: Vec<SlotStats>,
    pending_messages_orders: Vec<Vec<u8>>,
}

impl Converter {
    fn new(options: &ConvertOptions) -> Self {
        Self {
            stats: ConvertStats::default(),
            anonymize_names: options.anonymize_names,
            layouts: FxHashMap::default(),
            kit_cache: KitFieldCache::default(),
            gamerules: GamerulesPaths::default(),
            radiant_data: TeamDataPaths::default(),
            dire_data: TeamDataPaths::default(),
            spectator_data: TeamDataPaths::default(),
            player_resource: PlayerResourcePaths::default(),
            modifiers: ModifierTracker::new(),
            projectiles: ProjectileTracker::new(),
            orders: OrderDecoder::new(),
            slot_serial: vec![None; MAX_ENTITY_SLOTS],
            slot_generation: vec![0; MAX_ENTITY_SLOTS],
            ability_entity_map: FxHashMap::default(),
            item_entity_map: FxHashMap::default(),
            structure_index: FxHashMap::default(),
            hero_entity_id: FxHashMap::default(),
            hero_key_map: FxHashMap::default(),
            prev_neutral: FxHashMap::default(),
            prev_hero_level: FxHashMap::default(),
            prev_felled_trees: Vec::new(),
            roshan_falls: 0,
            roshan_fell_at: None,
            roshan_alive_seen: SeenBy::default(),
            roshan_entity: None,
            tormentor_entity: None,
            controller_to_player_id: FxHashMap::default(),
            abandoned_slots: BTreeSet::new(),
            leaves: Vec::new(),
            file_info_match_id: None,
            file_info_winner: None,
            observed_winner: None,
            match_started: false,
            active_picks: Vec::new(),
            active_seats: Vec::new(),
            player_id_to_slot: FxHashMap::default(),
            pregame_buffer: Vec::new(),
            last_emitted_tick: None,
            last_now_secs: None,
            last_slot_stats: Vec::new(),
            pending_messages_orders: Vec::new(),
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

    #[allow(dead_code)]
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
            let _ = combat_log_buf.push_net_message(*kind, payload);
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
                        self.modifiers.observe(table, idx);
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
                        let Some(ent) = ents.get(ev.index) else {
                            continue;
                        };
                        let cls_name = ents
                            .classes()
                            .get(ent.class_id())
                            .map(|c| c.name())
                            .unwrap_or("");
                        match cls_name {
                            "CDOTAGamerulesProxy" => self.gamerules.observe(ents, ent),
                            "CDOTA_DataRadiant" => self.radiant_data.observe(ents, ent, true),
                            "CDOTA_DataDire" => self.dire_data.observe(ents, ent, true),
                            "CDOTA_DataSpectator" => self.spectator_data.observe(ents, ent, false),
                            "CDOTA_PlayerResource" => self.player_resource.observe(ents, ent),
                            "CDOTAPlayerController" => {
                                let layout = UnitClassLayout::resolve(ents, ent.class_id());
                                if let Some(pid) = read_player_id(ent, layout.player_owner.as_ref())
                                {
                                    self.controller_to_player_id.insert(ent.index() as i32, pid);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Message::SpectatorUnitOrders(ord) => {
                if let Some(ents) = entities.as_deref() {
                    self.decode_order(ord, ents, tables);
                }
            }
            Message::TrackingProjectile(tp) => {
                if let Some(ents) = entities.as_deref() {
                    let now = self.last_now_secs.unwrap_or(0.0);
                    let unit_pos_team = |idx: u32| -> Option<((f64, f64), Team)> {
                        let ent = ents.get(idx)?;
                        let layout = self.layouts.get(&ent.class_id())?;
                        let pos = layout.pos.read_source2(ent)?;
                        let team = read_i32(ent, layout.team.as_ref())
                            .and_then(team_from_dota)
                            .unwrap_or(Team::Neutral);
                        Some((pos, team))
                    };
                    let resolve_inf = |raw_handle: u32| -> Option<Inflictor> {
                        let h = Handle::from_raw(raw_handle);
                        if !h.is_valid() {
                            return None;
                        }
                        let ent = ents.get(h.index())?;
                        let path = ents
                            .path(ent.class_id(), "m_pEntity.m_nameStringTableIndex")
                            .ok()?;
                        let key = entity_name(ent, Some(&path), tables)?;
                        let cat = catalogue();
                        cat.item_by_key(key)
                            .map(Inflictor::Item)
                            .or_else(|| cat.ability_by_key(key).map(Inflictor::Ability))
                    };
                    self.projectiles
                        .on_tracking(tp, now, &unit_pos_team, &resolve_inf);
                }
            }
            Message::DestroyTrackingProjectile { handle } => {
                self.projectiles.on_destroy_tracking(*handle);
            }
            Message::DodgeTrackingProjectiles {
                entindex,
                attacks_only,
            } => {
                self.projectiles.on_dodge(*entindex, *attacks_only);
            }
            Message::LinearProjectile(lp) => {
                if let Some(ents) = entities.as_deref() {
                    let now = self.last_now_secs.unwrap_or(0.0);
                    let unit_pos_team = |idx: u32| -> Option<((f64, f64), Team)> {
                        let ent = ents.get(idx)?;
                        let layout = self.layouts.get(&ent.class_id())?;
                        let pos = layout.pos.read_source2(ent)?;
                        let team = read_i32(ent, layout.team.as_ref())
                            .and_then(team_from_dota)
                            .unwrap_or(Team::Neutral);
                        Some((pos, team))
                    };
                    self.projectiles.on_linear(lp, now, &unit_pos_team);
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
        let controller_to_pid = &self.controller_to_player_id;
        let pid_to_slot = &self.player_id_to_slot;
        let seats = &self.active_seats;
        let ab_map = &self.ability_entity_map;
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
        let hero_of_slot = |slot: SlotId| -> Option<(u32, HeroId)> {
            seats
                .iter()
                .find(|s| s.slot == slot)
                .and_then(|s| Some((s.hero_ent_idx?, s.hero)))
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
        let ability_slot_of_entity = |slot: SlotId, ent_idx: u32| -> Option<AbilitySlot> {
            ab_map.get(&(slot, ent_idx)).copied()
        };
        let ability_key_of_entity = |ent_idx: u32| -> Option<&str> {
            let ent = entities.get(ent_idx)?;
            let path = entities
                .path(ent.class_id(), "m_pEntity.m_nameStringTableIndex")
                .ok()?;
            entity_name(ent, Some(&path), tables)
        };
        let item_slot_of_entity = |slot: SlotId, ent_idx: u32| -> Option<(ItemSlot, ItemId)> {
            it_map.get(&(slot, ent_idx)).copied()
        };

        let ctx = OrderContext {
            slot_of_controller: &slot_of_controller,
            hero_of_slot: &hero_of_slot,
            entity_id_of_index: &entity_id_of_index,
            ability_slot_of_entity: &ability_slot_of_entity,
            ability_key_of_entity: &ability_key_of_entity,
            item_slot_of_entity: &item_slot_of_entity,
        };
        self.orders.on_message(ord, &ctx, &mut self.stats.orders);
    }

    fn on_tick_end(
        &mut self,
        server_tick: u32,
        entities: &Entities,
        tables: &StringTables,
        combat_log_buf: &mut CombatLogBuffer,
        writer: &mut ReplayWriter,
    ) -> Result<(), ConvertError> {
        let Some(gr_handle) = self.gamerules.handle else {
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            return Ok(());
        };
        let Some(gr_ent) = entities.by_handle(gr_handle) else {
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            return Ok(());
        };

        let game_state = read_i32(gr_ent, self.gamerules.game_state.as_ref()).unwrap_or(0);
        let paused = read_bool(gr_ent, self.gamerules.game_paused.as_ref()).unwrap_or(false);
        let total_paused =
            read_i32(gr_ent, self.gamerules.total_paused_ticks.as_ref()).unwrap_or(0);
        let pause_start = read_i32(gr_ent, self.gamerules.pause_start_tick.as_ref()).unwrap_or(0);
        let horn_time = read_f32(gr_ent, self.gamerules.game_start_time.as_ref()).unwrap_or(0.0);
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
        let dt_secs = crate::fields::delta_secs(now_secs, self.last_now_secs);
        self.last_now_secs = Some(now_secs);

        // Wait until PRE_GAME (state 4) or GAME_IN_PROGRESS (state 5); stop emitting after
        // POST_GAME (state 6) once winner is recorded.
        if game_state < DOTA_STATE_PRE_GAME {
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            return Ok(());
        }
        if game_state >= DOTA_STATE_POST_GAME && self.match_started {
            // Drain final stats before ending.
            self.refresh_roster_and_stats(entities);
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            return Ok(());
        }

        // Refresh player roster from CDOTA_PlayerResource.
        let Some(seats) = self.read_roster(entities) else {
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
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
                self.pregame_buffer.clear();
                self.last_emitted_tick = None;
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
                    seat.hero_ent_idx = latest.hero_ent_idx;
                }
            }
        }

        let pregame_ticks =
            bota_core::default_rules(bota_core::map_of(bota_core::DOTA_ID)).pregame_ticks;
        let raw_bota_tick = game_time_to_tick(now_secs, horn_time, pregame_ticks);

        // Ensure strictly increasing tick; skip paused duplicate ticks.
        if paused {
            combat_log_buf.clear();
            let _ = self.orders.drain_tick();
            return Ok(());
        }
        let bota_tick = match self.last_emitted_tick {
            Some(prev) if raw_bota_tick <= prev => {
                // Skip duplicate sub-tick / stalled clock frame while keeping orders/combat log
                // for the next advancing tick? No, avoid losing events: if combat log or orders
                // arrived, advance by 1 only if we haven't stalled; otherwise skip cleanly.
                if combat_log_buf.is_empty() && self.pending_messages_orders.is_empty() {
                    return Ok(());
                }
                prev.saturating_add(1)
            }
            _ => raw_bota_tick,
        };

        // Ensure `MatchStart` has been flushed once `GAME_IN_PROGRESS` begins (or buffer full).
        if !self.match_started
            && (game_state >= DOTA_STATE_GAME_IN_PROGRESS
                || self.pregame_buffer.len() >= MAX_PREGAME_BUFFER_TICKS)
        {
            self.flush_match_start(writer);
        }

        // Build full `WorldView`, `events`, `orders`, and `leaves` for `bota_tick`.
        let tick_orders = self.orders.drain_tick();
        let (view, mut events, new_leaves) =
            self.build_tick_state(bota_tick, now_secs, dt_secs, entities, tables, gr_ent);

        // Drain combat log entries for this tick.
        if !combat_log_buf.is_empty() {
            let names = CombatLogNames::new(tables);
            let mut decoded_entries: Vec<CombatLogEntry<'_>> = Vec::new();
            for entry in combat_log_buf.entries().flatten() {
                decoded_entries.push(entry);
            }
            let hero_key_map = &self.hero_key_map;
            let structure_index = &self.structure_index;
            let pid_to_slot = &self.player_id_to_slot;
            let hero_slot_by_key = |key: &str| hero_key_map.get(key).copied();
            let structure_by_name_team = |name: &str, team: Team| {
                structure_index
                    .get(&(name.to_owned(), team))
                    .copied()
                    .or_else(|| {
                        // Fallback classify by combat log name prefix.
                        let kind = structure_kind_from_name(name)?;
                        // Find any matching structure of that team and kind.
                        structure_index
                            .iter()
                            .find(|((_, t), (_, k, _))| *t == team && *k == kind)
                            .map(|(_, &val)| val)
                    })
            };
            let slot_from_player_id = |pid: i32| pid_to_slot.get(&pid).copied();
            let ctx = EventContext {
                hero_slot_by_key: &hero_slot_by_key,
                structure_by_name_team: &structure_by_name_team,
                roshan_entity: self.roshan_entity,
                tormentor_entity: self.tormentor_entity,
                slot_from_player_id: &slot_from_player_id,
            };
            for entry in &decoded_entries {
                project_combat_log_entry(entry, &names, &ctx, &mut events);
            }
            combat_log_buf.clear();
        }
        events.truncate(MAX_EVENTS_PER_BATCH);

        // Update high-level event stats & Roshan lair death tracking.
        for ev in &events {
            match ev {
                EventKind::StructureDestroyed { .. } => self.stats.structures_destroyed += 1,
                EventKind::Died { credited_hero, .. } => {
                    if credited_hero.is_some() {
                        self.stats.hero_deaths += 1;
                    }
                }
                EventKind::BossFell { objective, .. } => {
                    self.stats.boss_falls += 1;
                    if *objective == ObjectiveKind::Roshan {
                        self.roshan_falls = self.roshan_falls.saturating_add(1);
                        self.roshan_fell_at = Some(bota_tick);
                        self.roshan_alive_seen = SeenBy::default();
                    }
                }
                _ => {}
            }
        }

        self.last_emitted_tick = Some(bota_tick);
        self.stats.last_tick = bota_tick;

        if self.match_started {
            self.write_tick(bota_tick, tick_orders, view, events, &new_leaves, writer);
        } else {
            self.pregame_buffer.push(BufferedTick {
                tick: bota_tick,
                orders: tick_orders,
                view,
                events,
                leaves: new_leaves,
            });
        }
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
                bota_core::hero_def(p.hero)
                    .map_or("unknown", |d| d.key)
                    .to_owned()
            })
            .collect();

        let info = build_match_info(match_id, self.active_picks.clone());
        writer.record(&ReplayRecord::Msg(ServerMsg::MatchStart { info }));
        for pick in &self.active_picks {
            let name = if self.anonymize_names {
                match pick.team {
                    Team::Radiant => format!("Radiant {}", pick.slot.0 + 1),
                    Team::Dire => format!("Dire {}", pick.slot.0.saturating_sub(4)),
                    Team::Neutral => format!("Seat {}", pick.slot.0 + 1),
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
            self.write_tick(
                item.tick,
                item.orders,
                item.view,
                item.events,
                &item.leaves,
                writer,
            );
        }
    }

    fn write_tick(
        &mut self,
        tick: u32,
        orders: Vec<SlotOrder>,
        view: WorldView,
        events: Vec<EventKind>,
        new_leaves: &[SlotId],
        writer: &mut ReplayWriter,
    ) {
        if !orders.is_empty() {
            self.stats.order_batches_emitted += 1;
            self.stats.orders_emitted += orders.len() as u64;
            writer.record(&ReplayRecord::Orders { tick, orders });
        }
        self.stats.snapshots_emitted += 1;
        writer.record(&ReplayRecord::Msg(ServerMsg::Snapshot { view }));
        self.stats.events_emitted += events.len() as u64;
        writer.record(&ReplayRecord::Msg(ServerMsg::Events { tick, events }));
        for &slot in new_leaves {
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

    fn read_roster(&self, entities: &Entities) -> Option<Vec<SeatInfo>> {
        let pr_ent = entities.by_handle(self.player_resource.handle?)?;
        let cat = catalogue();
        let mut rad: Vec<(usize, usize, HeroId, Option<u32>)> = Vec::new();
        let mut dire: Vec<(usize, usize, HeroId, Option<u32>)> = Vec::new();

        for pid in 0..MAX_PLAYER_RESOURCE_SLOTS {
            let team = read_i32(pr_ent, self.player_resource.player_team[pid].as_ref())
                .and_then(team_from_dota);
            let Some(team) = team.filter(|t| matches!(t, Team::Radiant | Team::Dire)) else {
                continue;
            };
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
            })?;
            let tslot = read_i32(pr_ent, self.player_resource.team_slot[pid].as_ref())
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(pid);
            let entry = (tslot, pid, hero_id, hero_handle.map(|h| h.index()));
            if team == Team::Radiant {
                rad.push(entry);
            } else {
                dire.push(entry);
            }
        }
        if rad.is_empty()
            || dire.is_empty()
            || rad.len() + dire.len() > bota_proto::limits::MAX_SEATS
        {
            return None;
        }
        rad.sort_unstable_by_key(|&(ts, pid, _, _)| (ts, pid));
        dire.sort_unstable_by_key(|&(ts, pid, _, _)| (ts, pid));

        let mut seats = Vec::with_capacity(rad.len() + dire.len());
        for (i, (ts, pid, hero, ent_idx)) in rad.into_iter().enumerate() {
            seats.push(SeatInfo {
                slot: SlotId(i as u8),
                player_id: pid,
                team: Team::Radiant,
                team_slot: ts.min(TEAM_DATA_SLOTS - 1),
                hero,
                hero_ent_idx: ent_idx,
            });
        }
        let rad_len = seats.len();
        for (i, (ts, pid, hero, ent_idx)) in dire.into_iter().enumerate() {
            seats.push(SeatInfo {
                slot: SlotId((rad_len + i) as u8),
                player_id: pid,
                team: Team::Dire,
                team_slot: ts.min(TEAM_DATA_SLOTS - 1),
                hero,
                hero_ent_idx: ent_idx,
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
                Team::Neutral => (&self.radiant_data, None),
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

    /// Projects the entire Source 2 entity snapshot at `bota_tick` into a validated `WorldView`,
    /// state-diff `EventKind`s, and newly abandoned seats.
    fn build_tick_state(
        &mut self,
        bota_tick: u32,
        now_secs: f32,
        dt_secs: f64,
        entities: &Entities,
        tables: &StringTables,
        gr_ent: &Entity,
    ) -> (WorldView, Vec<EventKind>, Vec<SlotId>) {
        let mut events: Vec<EventKind> = Vec::new();
        let mut new_leaves: Vec<SlotId> = Vec::new();

        // Pre-resolve layouts for all active entities so we can read immutably afterwards.
        let active_indices: Vec<u32> = entities
            .iter()
            .filter(|e| e.is_active())
            .map(|e| e.index())
            .collect();
        for &idx in &active_indices {
            if let Some(ent) = entities.get(idx) {
                let cid = ent.class_id();
                self.layouts
                    .entry(cid)
                    .or_insert_with(|| UnitClassLayout::resolve(entities, cid));
            }
        }

        // First pass: map source entity index -> stable EntityId + team for all live units so
        // modifier casters, projectiles, and visibility lookups are 100% consistent.
        let mut live_unit_ids: FxHashMap<u32, EntityId> = FxHashMap::default();
        let mut handle_to_team: FxHashMap<u32, Team> = FxHashMap::default();
        let mut handle_to_eid: FxHashMap<u32, EntityId> = FxHashMap::default();
        for &idx in &active_indices {
            let Some(ent) = entities.get(idx) else {
                continue;
            };
            let (layout_kind, team_path) = {
                let layout = &self.layouts[&ent.class_id()];
                (layout.kind, layout.team)
            };
            if matches!(layout_kind, ClassKind::Ignore | ClassKind::PlayerController) {
                continue;
            }
            let eid = self.entity_id(ent);
            let team = read_i32(ent, team_path.as_ref())
                .and_then(team_from_dota)
                .unwrap_or(Team::Neutral);
            handle_to_team.insert(ent.handle().raw(), team);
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

        // Map primary hero entity index -> SeatInfo, and courier entity index -> SeatInfo.
        let mut primary_hero_by_ent: FxHashMap<u32, SeatInfo> = FxHashMap::default();
        let mut courier_by_ent: FxHashMap<u32, SeatInfo> = FxHashMap::default();
        for seat in &self.active_seats {
            if let Some(h_idx) = seat.hero_ent_idx {
                primary_hero_by_ent.insert(h_idx, *seat);
            }
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, rad_ent),
                Team::Dire => (&self.dire_data, dire_ent),
                Team::Neutral => (&self.radiant_data, None),
            };
            if let Some(td) = td_ent
                && let Some(ch) = td_paths.courier_handle[seat.team_slot]
                    .as_ref()
                    .and_then(|p| td.handle_at(p))
                    .filter(|h| h.is_valid())
            {
                courier_by_ent.insert(ch.index(), *seat);
            }
        }

        // Per-seat state collected while visiting heroes and couriers.
        let mut dead_hero_kits: FxHashMap<SlotId, Kit> = FxHashMap::default();
        let mut hero_talents: BTreeMap<SlotId, bota_proto::TalentView> = BTreeMap::new();
        let mut hero_upgrades: FxHashMap<SlotId, (bota_proto::HeroUpgrades, bool)> =
            FxHashMap::default();
        let mut hero_is_dead: FxHashMap<SlotId, bool> = FxHashMap::default();
        let mut dead_courier_info: FxHashMap<SlotId, (Vec<Option<bota_proto::ItemView>>, u32)> =
            FxHashMap::default();

        // Reset entity->slot caches for orders (rebuilt from live heroes below).
        self.ability_entity_map.clear();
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

        // Collect team vision sources for geometric fallback on ground items & runes.
        let mut team_vision_sources: [Vec<(Vec2, i32)>; 2] = [Vec::new(), Vec::new()];

        // Determine which units will actually appear in `view.units` FIRST, so modifier casters
        // are guaranteed to reference only visible units in `view.units`!
        let mut candidate_units: Vec<u32> = Vec::new();
        for &idx in &active_indices {
            let Some(ent) = entities.get(idx) else {
                continue;
            };
            let layout = &self.layouts[&ent.class_id()];
            match layout.kind {
                ClassKind::Ignore | ClassKind::PlayerController => continue,
                ClassKind::GroundItem | ClassKind::Rune | ClassKind::TempTree => continue,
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
            let is_primary_hero = primary_hero_by_ent.contains_key(&idx);
            let is_courier = courier_by_ent.contains_key(&idx);

            // Check hero / courier alive status.
            if is_primary_hero {
                let seat = primary_hero_by_ent[&idx];
                let eid = live_unit_ids[&idx];
                self.hero_entity_id.insert(seat.slot, eid);
                if let Some(def) = bota_core::hero_def(seat.hero) {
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
                    continue;
                }
            } else if is_courier {
                let respawn_time = read_f32(ent, layout.courier_respawn.as_ref()).unwrap_or(0.0);
                let respawn_ticks = deadline_to_ticks_left(respawn_time, now_secs);
                if life_state != 0 || respawn_ticks > 0 {
                    continue;
                }
            } else {
                // Skip dead, nodraw, or out-of-game non-hero entities (and zero-HP helpers).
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
                ) && (effects_bits & unit_state::EF_NODRAW != 0
                    || state64 & unit_state::OUT_OF_GAME != 0
                    || max_hp <= 0)
                {
                    continue;
                }
            }
            if layout.pos.read_source2(ent).is_none() {
                continue;
            }
            candidate_units.push(idx);
        }

        let visible_unit_set: FxHashMap<u32, EntityId> = candidate_units
            .iter()
            .filter_map(|&idx| Some((idx, *live_unit_ids.get(&idx)?)))
            .collect();
        let visible_handle_set: FxHashMap<u32, EntityId> = candidate_units
            .iter()
            .filter_map(|&idx| {
                let ent = entities.get(idx)?;
                Some((ent.handle().raw(), *live_unit_ids.get(&idx)?))
            })
            .collect();

        // Extract dead hero kits & dead courier bags for seats whose hero/courier did not stand.
        let pid_to_slot_snap = self.player_id_to_slot.clone();
        let pid_lookup = |pid: i32| pid_to_slot_snap.get(&pid).copied();

        for seat in self.active_seats.clone() {
            if hero_is_dead.get(&seat.slot).copied().unwrap_or(false)
                && let Some(h_idx) = seat.hero_ent_idx
                && let Some(ent) = entities.get(h_idx)
            {
                let layout = self.layouts[&ent.class_id()].clone();
                let ab_pts = read_i32(ent, layout.ability_points.as_ref()).unwrap_or(0);
                let mod_flags =
                    self.modifiers
                        .unit_flags(h_idx, ent.handle().raw(), now_secs, tables);
                hero_upgrades.insert(seat.slot, (mod_flags.upgrades, mod_flags.scepter_active));
                let kit_snap = read_hero_kit(
                    ent,
                    seat.hero,
                    seat.slot,
                    ab_pts,
                    &layout.abilities,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                );
                self.stats.items_mapped += kit_snap.items_mapped;
                self.stats.items_unmapped += kit_snap.items_unmapped;
                self.stats.abilities_mapped += kit_snap.abilities_mapped;
                self.stats.abilities_unmapped += kit_snap.abilities_unmapped;
                for (ab_ent, ab_slot) in kit_snap.ability_entity_to_slot {
                    self.ability_entity_map
                        .insert((seat.slot, ab_ent), AbilitySlot(ab_slot));
                }
                for (it_ent, it_slot, it_id) in kit_snap.item_entity_to_slot {
                    self.item_entity_map
                        .insert((seat.slot, it_ent), (ItemSlot(it_slot), it_id));
                }
                hero_talents.insert(seat.slot, kit_snap.talents);
                self.emit_neutral_diffs(seat.slot, bota_tick, kit_snap.neutral, &mut events);
                dead_hero_kits.insert(
                    seat.slot,
                    Kit {
                        abilities: kit_snap.abilities,
                        items: kit_snap.items,
                        town_portal: kit_snap.town_portal,
                        sellable_slots: 0,
                        reincarnating: mod_flags.reincarnating,
                    },
                );
            }
        }

        for (&c_idx, &seat) in &courier_by_ent {
            if visible_unit_set.contains_key(&c_idx) {
                continue;
            }
            if let Some(ent) = entities.get(c_idx) {
                let layout = self.layouts[&ent.class_id()].clone();
                let respawn_time = read_f32(ent, layout.courier_respawn.as_ref()).unwrap_or(0.0);
                let respawn_ticks = deadline_to_ticks_left(respawn_time, now_secs).max(1);
                let (bag, mapped, unmapped) = read_courier_items(
                    ent,
                    seat.slot,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                );
                self.stats.items_mapped += mapped;
                self.stats.items_unmapped += unmapped;
                dead_courier_info.insert(seat.slot, (bag, respawn_ticks));
            }
        }

        // Collect stash items per seat (read from hero entity whether alive or dead).
        let mut seat_stash: FxHashMap<SlotId, Vec<Option<bota_proto::ItemView>>> =
            FxHashMap::default();

        // Build `UnitView` for every live standing unit.
        for &idx in &candidate_units {
            if units.len() >= MAX_VIEW_UNITS {
                break;
            }
            let Some(ent) = entities.get(idx) else {
                continue;
            };
            let layout = self.layouts[&ent.class_id()].clone();
            let Some((sx, sy)) = layout.pos.read_source2(ent) else {
                continue;
            };
            let pos = crate::fields::source2_to_vec2(sx, sy);
            let facing = layout.pos.read_facing(ent);
            let eid = visible_unit_set[&idx];
            let team = read_i32(ent, layout.team.as_ref())
                .and_then(team_from_dota)
                .unwrap_or(Team::Neutral);
            let ent_name = entity_name(ent, layout.name_idx.as_ref(), tables);
            let npc_name = unit_name(
                ent,
                layout.unit_name_st_idx.as_ref(),
                layout.unit_name_idx.as_ref(),
                layout.name_idx.as_ref(),
                tables,
            );

            // Classify UnitKind + hero/neutral/owner/creep_tier.
            let mut hero_opt: Option<HeroId> = None;
            let mut neutral_opt: Option<NeutralId> = None;
            let mut owner_opt: Option<SlotId> = None;
            let mut creep_tier: Option<CreepTier> = None;
            let mut is_illusion_body = false;

            let unit_kind = match layout.kind {
                ClassKind::Hero(hero_from_cls) => {
                    if let Some(&seat) = primary_hero_by_ent.get(&idx) {
                        hero_opt = Some(seat.hero);
                        owner_opt = Some(seat.slot);
                    } else {
                        // Illusion, clone, or secondary hero body (e.g. Meepo / Arc Warden).
                        let pid = read_player_id(ent, layout.player_owner.as_ref());
                        owner_opt = pid.and_then(|p| self.player_id_to_slot.get(&p).copied());
                        hero_opt = owner_opt
                            .and_then(|s| self.active_picks.iter().find(|p| p.slot == s))
                            .map(|p| p.hero)
                            .or(hero_from_cls)
                            .or_else(|| ent_name.and_then(|n| catalogue().hero_by_name(n)));
                        let phantom = read_bool(ent, layout.is_phantom.as_ref()).unwrap_or(false);
                        let clone = read_bool(ent, layout.is_clone.as_ref()).unwrap_or(false);
                        // Any hero entity with an owner that is not the seat's primary hero must
                        // be flagged as illusion to satisfy `own_hero_claims` validation!
                        is_illusion_body = phantom || !clone || owner_opt.is_some();
                    }
                    UnitKind::Hero
                }
                ClassKind::Courier => {
                    owner_opt = courier_by_ent.get(&idx).map(|s| s.slot).or_else(|| {
                        read_player_id(ent, layout.player_owner.as_ref())
                            .and_then(|p| self.player_id_to_slot.get(&p).copied())
                    });
                    UnitKind::Courier
                }
                ClassKind::LaneCreep => {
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
                    } else if name.contains("ranged")
                        || read_i32(ent, layout.attack_cap.as_ref()).unwrap_or(1) == 2
                    {
                        UnitKind::CreepRanged
                    } else {
                        UnitKind::CreepMelee
                    }
                }
                ClassKind::SiegeCreep => {
                    creep_tier = Some(CreepTier::Normal);
                    UnitKind::CreepSiege
                }
                ClassKind::NeutralCreep => {
                    if let Some(name) = npc_name {
                        let base_key = name.strip_suffix("_gold").unwrap_or(name);
                        if let Some(nid) = catalogue().neutral_by_key(base_key) {
                            neutral_opt = Some(nid);
                            self.stats.neutrals_mapped += 1;
                        } else {
                            self.stats.neutrals_unmapped += 1;
                        }
                    }
                    UnitKind::CreepNeutral
                }
                ClassKind::WardObserver | ClassKind::WardSentry => UnitKind::Ward,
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
                    // Track summons cleanly (Plague/Serpent wards as Ward, Spirit Bear / summons
                    // as CreepNeutral, recording original class stats).
                    if layout.class_name.contains("Ward") {
                        UnitKind::Ward
                    } else {
                        *self
                            .stats
                            .unmapped_unit_classes
                            .entry(layout.class_name.clone())
                            .or_insert(0) += 1;
                        UnitKind::CreepNeutral
                    }
                }
                _ => continue,
            };

            // Remember buildings by (name, team) for combat log `StructureDestroyed`.
            if bota_core::kind_def(unit_kind).structure
                && let Some(name) = ent_name
            {
                self.structure_index
                    .insert((name.to_owned(), team), (eid, unit_kind, pos));
            }

            let state64 = layout
                .unit_state64
                .as_ref()
                .and_then(|p| ent.u64(p))
                .unwrap_or(0);
            let effects_bits = read_u32(ent, layout.effects.as_ref()).unwrap_or(0);
            let mod_flags = self
                .modifiers
                .unit_flags(idx, ent.handle().raw(), now_secs, tables);
            if mod_flags.is_illusion
                && unit_kind == UnitKind::Hero
                && !primary_hero_by_ent.contains_key(&idx)
            {
                is_illusion_body = true;
            }

            // Compute honest `SeenBy` from Source 2 `m_bNPCVisibleState` + reveal modifiers!
            let seen_by = self.compute_unit_seen_by(
                idx,
                ent.handle().raw(),
                unit_kind,
                team,
                effects_bits,
                state64,
                now_secs,
                rad_ent,
                dire_ent,
                tables,
                &handle_to_team,
            );
            self.record_visibility_stats(unit_kind, team, seen_by, is_illusion_body);

            if unit_kind == UnitKind::Roshan {
                if seen_by.radiant {
                    self.roshan_alive_seen.radiant = true;
                }
                if seen_by.dire {
                    self.roshan_alive_seen.dire = true;
                }
            }

            // Read stats.
            let max_hp = read_i32(ent, layout.max_hp.as_ref()).unwrap_or(1).max(1);
            let hp = read_i32(ent, layout.hp.as_ref())
                .unwrap_or(max_hp)
                .clamp(1, max_hp);
            let max_mana = read_f32(ent, layout.max_mana.as_ref()).map_or(0, |v| v.max(0.0) as i32);
            let mana = read_f32(ent, layout.mana.as_ref())
                .map_or(0, |v| v.max(0.0) as i32)
                .clamp(0, max_mana);
            let hp_regen = read_f32(ent, layout.hp_regen.as_ref())
                .or_else(|| read_f32(ent, layout.hp_regen_base.as_ref()))
                .map_or(Fixed::ZERO, f32_to_fixed);
            let mana_regen = read_f32(ent, layout.mana_regen.as_ref())
                .or_else(|| read_f32(ent, layout.mana_regen_base.as_ref()))
                .map_or(Fixed::ZERO, f32_to_fixed);
            let move_speed = read_i32(ent, layout.move_speed.as_ref())
                .map_or(Fixed::ZERO, |v| Fixed::from_int(v.max(0)));
            let dmg_bonus = read_i32(ent, layout.dmg_bonus.as_ref()).unwrap_or(0);
            let dmg_min = read_i32(ent, layout.dmg_min.as_ref())
                .unwrap_or(0)
                .saturating_add(dmg_bonus)
                .max(0);
            let dmg_max = read_i32(ent, layout.dmg_max.as_ref())
                .unwrap_or(dmg_min)
                .saturating_add(dmg_bonus)
                .max(dmg_min);
            let attack_damage = dmg_min + (dmg_max - dmg_min) / 2;
            let attack_range = read_i32(ent, layout.attack_range.as_ref())
                .map_or(Fixed::ZERO, |v| Fixed::from_int(v.max(0)));
            let bat = read_f32(ent, layout.bat.as_ref()).unwrap_or(1.7);
            let attack_speed = read_f32(ent, layout.attack_speed_pct.as_ref())
                .map_or(100, |v| (v as i32).clamp(20, 1000));
            let base_pt = hero_opt
                .and_then(bota_core::hero_def)
                .map_or(0.35, |d| crate::fields::ms_to_secs(d.unit.attack_point));
            let (attack_time, attack_point) = attack_timings_ms(bat, attack_speed, base_pt);
            let armor = read_f32(ent, layout.armor.as_ref()).map_or(Fixed::ZERO, f32_to_fixed);
            let magic_resist =
                read_f32(ent, layout.magic_resist.as_ref()).map_or(Fixed::ZERO, pct_to_fixed);

            // Vision & true sight radii.
            let pregame =
                bota_core::default_rules(bota_core::map_of(bota_core::DOTA_ID)).pregame_ticks;
            let is_night =
                bota_core::time_of_day(bota_tick, bota_core::rules::Schedule { horn: pregame })
                    .night;
            let vision_int = if is_night {
                read_i32(ent, layout.night_vision.as_ref())
            } else {
                read_i32(ent, layout.day_vision.as_ref())
            }
            .unwrap_or_else(|| default_vision(layout.kind, is_night))
            .max(0);
            let vision_radius = Fixed::from_int(vision_int);
            let true_sight_radius = Fixed::from_int(default_true_sight(layout.kind));

            if vision_int > 0 {
                match team {
                    Team::Radiant => team_vision_sources[0].push((pos, vision_int)),
                    Team::Dire => team_vision_sources[1].push((pos, vision_int)),
                    Team::Neutral => {}
                }
            }

            let level = read_u32(ent, layout.level.as_ref())
                .unwrap_or(0)
                .min(u32::from(u8::MAX)) as u8;
            let (collision, bound) = default_hull(unit_kind, hero_opt);
            let attributes = if unit_kind == UnitKind::Hero {
                Attributes {
                    strength: read_f32(ent, layout.str_total.as_ref())
                        .map_or(Fixed::ZERO, f32_to_fixed),
                    agility: read_f32(ent, layout.agi_total.as_ref())
                        .map_or(Fixed::ZERO, f32_to_fixed),
                    intelligence: read_f32(ent, layout.int_total.as_ref())
                        .map_or(Fixed::ZERO, f32_to_fixed),
                }
            } else {
                Attributes::ZERO
            };
            let primary = if unit_kind == UnitKind::Hero {
                match read_i32(ent, layout.primary_attr.as_ref()) {
                    Some(0) => Some(Attribute::Strength),
                    Some(1) => Some(Attribute::Agility),
                    Some(2) => Some(Attribute::Intelligence),
                    _ => None, // Universal (3) -> None in bota_proto
                }
            } else {
                None
            };

            // Read abilities, items, talents, cast/channel for heroes and couriers.
            let mut abilities = Vec::new();
            let mut items = Vec::new();
            let mut town_portal = None;
            let mut cast = None;
            let mut channel = None;

            if unit_kind == UnitKind::Hero
                && !is_illusion_body
                && let (Some(slot), Some(hid)) = (owner_opt, hero_opt)
            {
                let ab_pts = read_i32(ent, layout.ability_points.as_ref()).unwrap_or(0);
                hero_upgrades.insert(slot, (mod_flags.upgrades, mod_flags.scepter_active));

                // Emit LevelUp event if hero levelled up cleanly while alive.
                let prev_lvl = self.prev_hero_level.insert(slot, level).unwrap_or(level);
                if level > prev_lvl && level >= 2 && events.len() < MAX_EVENTS_PER_BATCH {
                    events.push(EventKind::LevelUp { unit: eid, level });
                }

                let kit_snap = read_hero_kit(
                    ent,
                    hid,
                    slot,
                    ab_pts,
                    &layout.abilities,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                );
                self.stats.items_mapped += kit_snap.items_mapped;
                self.stats.items_unmapped += kit_snap.items_unmapped;
                self.stats.abilities_mapped += kit_snap.abilities_mapped;
                self.stats.abilities_unmapped += kit_snap.abilities_unmapped;
                for (ab_ent, ab_slot) in kit_snap.ability_entity_to_slot {
                    self.ability_entity_map
                        .insert((slot, ab_ent), AbilitySlot(ab_slot));
                }
                for (it_ent, it_slot, it_id) in kit_snap.item_entity_to_slot {
                    self.item_entity_map
                        .insert((slot, it_ent), (ItemSlot(it_slot), it_id));
                }
                abilities = kit_snap.abilities;
                items = kit_snap.items;
                seat_stash.insert(slot, kit_snap.stash);
                town_portal = kit_snap.town_portal;
                cast = kit_snap.active_cast;
                channel = kit_snap.active_channel;
                hero_talents.insert(slot, kit_snap.talents);
                self.emit_neutral_diffs(slot, bota_tick, kit_snap.neutral, &mut events);
            } else if unit_kind == UnitKind::Courier
                && let Some(slot) = owner_opt
            {
                let (bag, mapped, unmapped) = read_courier_items(
                    ent,
                    slot,
                    &layout.items,
                    entities,
                    tables,
                    &mut self.kit_cache,
                    now_secs,
                    &pid_lookup,
                );
                self.stats.items_mapped += mapped;
                self.stats.items_unmapped += unmapped;
                items = bag;
            }

            // Build `StatusFlags` strictly consistent with `cast` and `channel`!
            let mut status_bits = 0u16;
            if state64 & unit_state::STUNNED != 0 {
                status_bits |= StatusFlags::STUNNED;
            }
            if state64 & unit_state::SILENCED != 0 || state64 & unit_state::HEXED != 0 {
                status_bits |= StatusFlags::SILENCED;
            }
            if state64 & unit_state::ROOTED != 0 {
                status_bits |= StatusFlags::ROOTED;
            }
            if state64 & unit_state::DISARMED != 0 || state64 & unit_state::HEXED != 0 {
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
            if mod_flags.has_slow {
                status_bits |= StatusFlags::SLOWED;
            }
            if mod_flags.has_dot {
                status_bits |= StatusFlags::DOT;
            }
            if cast.is_some() {
                status_bits |= StatusFlags::CASTING;
            }
            if channel.is_some() {
                status_bits |= StatusFlags::CHANNELLING;
            }

            // Project unit `effects` (validating casters against `visible_handle_set`!).
            let resolve_caster = |raw: u32| visible_handle_set.get(&raw).copied();
            let resolve_inflictor = |raw: u32| -> Option<Inflictor> {
                let h = Handle::from_raw(raw);
                if !h.is_valid() {
                    return None;
                }
                let ab_ent = entities.get(h.index())?;
                let path = entities
                    .path(ab_ent.class_id(), "m_pEntity.m_nameStringTableIndex")
                    .ok()?;
                let key = entity_name(ab_ent, Some(&path), tables)?;
                let cat = catalogue();
                cat.item_by_key(key)
                    .map(Inflictor::Item)
                    .or_else(|| cat.ability_by_key(key).map(Inflictor::Ability))
            };
            let (effects, eff_mapped, eff_unmapped) = self.modifiers.project_effects(
                idx,
                ent.handle().raw(),
                now_secs,
                tables,
                resolve_caster,
                resolve_inflictor,
                is_illusion_body,
            );
            self.stats.effects_mapped += eff_mapped;
            self.stats.effects_unmapped += eff_unmapped;

            let hit_health = if bota_core::kind_def(unit_kind).hit_count.is_some() {
                Some(Fixed::from_int(hp))
            } else {
                None
            };

            let lit_for = if unit_kind == UnitKind::Watcher && team != Team::Neutral {
                Some(team)
            } else {
                None
            };

            // Lotus Pool -> also emit `PoolView`.
            if unit_kind == UnitKind::LotusPool && pools.len() < MAX_LOTUS_POOLS {
                let lotuses = self.read_lotus_count(ent, &layout.items, entities);
                let pregame =
                    bota_core::default_rules(bota_core::map_of(bota_core::DOTA_ID)).pregame_ticks;
                let game_secs = bota_tick.saturating_sub(pregame) / 30;
                let tier = if game_secs >= 60 * 60 {
                    LotusTier::Greater
                } else if game_secs >= 35 * 60 {
                    LotusTier::Great
                } else {
                    LotusTier::Healing
                };
                pools.push(PoolView {
                    id: eid,
                    tier,
                    lotuses,
                    next_in: None,
                });
            }

            *self
                .stats
                .unit_observations_by_kind
                .entry(format!("{unit_kind:?}"))
                .or_insert(0) += 1;

            let u_vec_idx = units.len();
            units_by_src_idx.insert(idx, (eid, (sx, sy), u_vec_idx));
            units.push(UnitView {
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
                vision_radius,
                true_sight_radius,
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
                neutral: neutral_opt,
                cast,
                queue: Vec::new(),
                status_resist: Fixed::ZERO,
                evasion: Fixed::ZERO,
                seen_by: Some(seen_by),
                hit_health,
                vision_grant: None,
                cast_rates: None,
                gathering: None,
                lit_for,
                forced: None,
                channel,
                creep_tier,
                action_phase: None,
                attack_speed_fraction: 0,
                ability_layout_epoch: 0,
                active_item: None,
            });
        }

        // Ground items (`CDOTA_Item_Physical`), runes (`CDOTA_Item_Rune`), and planted trees
        // (`CDOTA_TempTree`).
        for &idx in &active_indices {
            let Some(ent) = entities.get(idx) else {
                continue;
            };
            let layout = &self.layouts[&ent.class_id()];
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
                    let Some(item_id) = resolve_item_id(item_ent, &ip, entities, tables) else {
                        continue;
                    };
                    let charges = read_i32(item_ent, ip.current_charges.as_ref())
                        .filter(|&c| c > 0)
                        .map(|c| c.min(i32::from(u8::MAX)) as u8);
                    let level = read_u32(item_ent, ip.level.as_ref())
                        .unwrap_or(1)
                        .clamp(1, u32::from(u8::MAX)) as u8;
                    let eid = self.entity_id(ent);
                    let seen = point_seen_by(
                        pos,
                        idx,
                        rad_ent,
                        dire_ent,
                        &self.radiant_data,
                        &self.dire_data,
                        &team_vision_sources,
                    );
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
                    let seen = point_seen_by(
                        pos,
                        idx,
                        rad_ent,
                        dire_ent,
                        &self.radiant_data,
                        &self.dire_data,
                        &team_vision_sources,
                    );
                    let gold = (rune_kind == bota_proto::RuneKind::Bounty).then_some(40);
                    runes.push(RuneView {
                        id: eid,
                        pos,
                        kind: rune_kind,
                        gold,
                        seen_by: Some(seen),
                        expires_at: None,
                    });
                }
                ClassKind::TempTree => {
                    if planted_trees.len() >= MAX_PLANTED_TREES {
                        continue;
                    }
                    let Some(pos) = layout.pos.read_vec2(ent) else {
                        continue;
                    };
                    planted_trees.push(pos);
                    planted_tree_states.push(PlantedTreeView {
                        id: ent.index(),
                        pos,
                        kind: TreeKind::Ordinary,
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

        loot.sort_unstable_by_key(|l| l.id);
        loot.dedup_by_key(|l| l.id);
        runes.sort_unstable_by_key(|r| r.id);
        runes.dedup_by_key(|r| r.id);
        pools.sort_unstable_by_key(|p| p.id);
        pools.dedup_by_key(|p| p.id);

        // Projectiles.
        let projectiles = self.projectiles.step_and_project(
            now_secs,
            dt_secs,
            &units_by_src_idx,
            &units,
            &loot_by_src_idx,
        );
        self.stats.projectiles_emitted += projectiles.len() as u64;
        self.stats.runes_emitted += runes.len() as u64;
        self.stats.loot_emitted += loot.len() as u64;

        // Build `PlayerView` for every seat in `active_seats` (sorted strictly by SlotId).
        let mut players: Vec<PlayerView> = Vec::with_capacity(self.active_seats.len());
        let mut slot_stats: Vec<SlotStats> = Vec::with_capacity(self.active_seats.len());
        for seat in self.active_seats.clone() {
            let pid = seat.player_id;
            let (td_paths, td_ent) = match seat.team {
                Team::Radiant => (&self.radiant_data, rad_ent),
                Team::Dire => (&self.dire_data, dire_ent),
                Team::Neutral => (&self.radiant_data, None),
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
                    tick: bota_tick,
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
                xp,
                last_hits,
                denies,
                net_worth_earned,
                current_net_worth,
                bb_cd_time,
                hero_damage,
                structure_damage,
            ) = td_ent.map_or((0, 0, 0, 0, 0, 0, 0.0, 0, 0), |td| {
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
                respawn_secs.saturating_mul(30).max(1)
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
                    })
                })
            } else {
                None
            };
            let stash = seat_stash
                .remove(&seat.slot)
                .unwrap_or_else(|| vec![None; STASH_SLOTS]);
            let (upgrades, scepter_active) =
                hero_upgrades.get(&seat.slot).copied().unwrap_or_default();
            let bb_ready_left = deadline_to_ticks_left(bb_cd_time, now_secs);
            let bb_ready_at = if bb_ready_left > 0 {
                bota_tick.saturating_add(bb_ready_left)
            } else {
                0
            };
            let bought_back_at = (last_bb_time > 0.0).then_some(
                bota_tick.saturating_sub(deadline_to_ticks_left(now_secs, last_bb_time)),
            );
            let bb_cost = bota_core::buyback_cost(current_net_worth);

            let (courier_bag, courier_respawn_left) = match dead_courier_info.remove(&seat.slot) {
                Some((bag, ticks)) => (Some(bag), Some(ticks.max(1))),
                None => (None, None),
            };

            players.push(PlayerView {
                slot: seat.slot,
                team: seat.team,
                hero: seat.hero,
                unit: unit_eid,
                level: pr_level,
                xp,
                gold: Some(gold),
                stash: Some(stash),
                kit,
                kills,
                deaths,
                assists,
                last_hits: 0,
                denies: 0,
                respawn_left,
                creep_score: Some(CreepScore { last_hits, denies }),
                seen_at: Some(bota_tick),
                backpack: None,
                bought_back_at,
                buyback: Some(BuybackView {
                    cost: bb_cost,
                    ready_at: bb_ready_at,
                    respawn_penalty: 0,
                }),
                upgrades: Some(upgrades),
                scepter_active: Some(scepter_active),
                current_net_worth: Some(current_net_worth),
                courier_bag,
                courier_respawn_left,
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

        // World trees (`m_bWorldTreeState` from Spectator, fallback Radiant/Dire).
        let felled_trees = self.read_felled_trees(spec_ent, rad_ent, dire_ent);
        self.stats.trees_felled_max = self.stats.trees_felled_max.max(felled_trees.len() as u32);
        self.emit_tree_diffs(&felled_trees, &mut events);

        // Glyphs (sorted by Team: Radiant then Dire).
        let glyphs = self.read_glyphs(gr_ent, now_secs);

        // Shop stock (sorted strictly by `(team, item)` with no duplicates).
        let stock = self.read_stock(gr_ent, now_secs);

        // Talents sorted by SlotId.
        let talents: Vec<bota_proto::TalentView> = hero_talents.into_values().collect();

        // Roshan LairView (index 0 on DOTA map).
        let lairs = vec![LairView {
            lair: 0,
            fell_at: self.roshan_fell_at.filter(|&t| t <= bota_tick),
            alive_known_by: self.roshan_alive_seen,
            falls: if self.roshan_fell_at.is_some() {
                self.roshan_falls
            } else {
                0
            },
            predicted_respawn_at: None,
        }];

        let view = WorldView {
            tick: bota_tick,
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
            teleports: Vec::new(),
            glyphs,
            clock: None,
            runes,
            pools,
            lairs,
            tethers: Vec::new(),
            cheats: None,
            predicted_power_rune: None,
            relocate_warnings: Vec::new(),
            ground_zones: Vec::new(),
            pause: None,
            planted_tree_states,
        };

        (view, events, new_leaves)
    }

    #[allow(clippy::too_many_arguments)]
    fn compute_unit_seen_by(
        &self,
        ent_idx: u32,
        ent_handle: u32,
        kind: UnitKind,
        team: Team,
        effects_bits: u32,
        state64: u64,
        now_secs: f32,
        rad_ent: Option<&Entity>,
        dire_ent: Option<&Entity>,
        tables: &StringTables,
        handle_to_team: &FxHashMap<u32, Team>,
    ) -> SeenBy {
        if bota_core::kind_def(kind).always_seen {
            return SeenBy {
                radiant: true,
                dire: true,
            };
        }
        let hidden =
            effects_bits & unit_state::EF_NODRAW != 0 || state64 & unit_state::OUT_OF_GAME != 0;
        let invisible = state64 & unit_state::INVISIBLE != 0;
        let truesight_immune = state64 & unit_state::TRUESIGHT_IMMUNE != 0;
        let needs_reveal = invisible || kind == UnitKind::Ward;
        let team_of = |h: u32| handle_to_team.get(&h).copied();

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
        &mut self,
        kind: UnitKind,
        team: Team,
        seen: SeenBy,
        is_illusion: bool,
    ) {
        if kind == UnitKind::Hero && !is_illusion {
            match team {
                Team::Radiant => {
                    self.stats.visibility.enemy_hero_obs_total += 1;
                    if seen.dire {
                        self.stats.visibility.enemy_hero_obs_visible += 1;
                    } else {
                        self.stats.visibility.enemy_hero_obs_hidden += 1;
                    }
                }
                Team::Dire => {
                    self.stats.visibility.enemy_hero_obs_total += 1;
                    if seen.radiant {
                        self.stats.visibility.enemy_hero_obs_visible += 1;
                    } else {
                        self.stats.visibility.enemy_hero_obs_hidden += 1;
                    }
                }
                Team::Neutral => {}
            }
        } else if kind == UnitKind::Ward {
            match team {
                Team::Radiant => {
                    self.stats.visibility.enemy_ward_obs_total += 1;
                    if seen.dire {
                        self.stats.visibility.enemy_ward_obs_visible += 1;
                    }
                }
                Team::Dire => {
                    self.stats.visibility.enemy_ward_obs_total += 1;
                    if seen.radiant {
                        self.stats.visibility.enemy_ward_obs_visible += 1;
                    }
                }
                Team::Neutral => {}
            }
        } else if kind == UnitKind::CreepNeutral {
            self.stats.visibility.neutral_obs_total += 1;
            if seen.radiant {
                self.stats.visibility.neutral_obs_visible_radiant += 1;
            }
            if seen.dire {
                self.stats.visibility.neutral_obs_visible_dire += 1;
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
                    && let Some(bota_idx) = trm_to_bota_tree(trm_id)
                {
                    felled.push(bota_idx);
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
            let ready_after =
                read_f32(gr_ent, cd_path).map_or(0, |t| deadline_to_ticks_left(t, now_secs));
            let active_for =
                read_f32(gr_ent, end_path).map_or(0, |t| deadline_to_ticks_left(t, now_secs));
            let charges = read_i32(gr_ent, ch_path)
                .unwrap_or(1)
                .clamp(0, i32::from(u8::MAX)) as u8;
            GlyphView {
                team,
                ready_in: 0,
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
            let Some(valve_id) = read_u32(gr_ent, self.gamerules.stock_item_id[i].as_ref()) else {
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
        &mut self,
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
            let ip = self.kit_cache.item_paths(entities, it.class_id());
            let c = read_i32(it, ip.current_charges.as_ref())
                .unwrap_or(1)
                .clamp(0, i32::from(u8::MAX)) as u8;
            count = count.saturating_add(c);
        }
        count
    }

    fn emit_neutral_diffs(
        &mut self,
        slot: SlotId,
        tick: u32,
        current: Option<NeutralSlotSnapshot>,
        events: &mut Vec<EventKind>,
    ) {
        let Some(cur) = current else {
            return;
        };
        let prev = self.prev_neutral.insert(slot, cur);
        let equip_changed = prev.is_none_or(|p| {
            p.artifact != cur.artifact
                || p.enchantment != cur.enchantment
                || p.enchantment_level != cur.enchantment_level
                || p.tier != cur.tier
        });
        if equip_changed && events.len() < MAX_EVENTS_PER_BATCH {
            events.push(EventKind::NeutralEquipped {
                slot,
                artifact: cur.artifact,
                enchantment: cur.enchantment,
                enchantment_level: cur.enchantment_level,
                tier: cur.tier,
            });
        }
        let state_changed = prev.is_none_or(|p| {
            (p.cooldown_left == 0) != (cur.cooldown_left == 0)
                || p.active != cur.active
                || p.mana_cost != cur.mana_cost
        });
        if state_changed && events.len() < MAX_EVENTS_PER_BATCH {
            let ready_at = if cur.cooldown_left > 0 {
                tick.saturating_add(cur.cooldown_left)
            } else {
                0
            };
            events.push(EventKind::NeutralSlotState {
                slot,
                ready_at,
                active: cur.active,
                mana_cost: cur.mana_cost,
            });
        }
    }
}

fn point_seen_by(
    pos: Vec2,
    ent_idx: u32,
    rad_ent: Option<&Entity>,
    dire_ent: Option<&Entity>,
    rad_paths: &TeamDataPaths,
    dire_paths: &TeamDataPaths,
    vision_sources: &[Vec<(Vec2, i32)>; 2],
) -> SeenBy {
    let seen_team = |side: usize, td_paths: &TeamDataPaths, td_ent: Option<&Entity>| -> bool {
        if td_ent.is_some_and(|e| td_paths.is_visible(e, ent_idx)) {
            return true;
        }
        vision_sources[side]
            .iter()
            .any(|&(origin, radius)| pos.within(origin, Fixed::from_int(radius)))
    };
    SeenBy {
        radiant: seen_team(0, rad_paths, rad_ent),
        dire: seen_team(1, dire_paths, dire_ent),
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
        ClassKind::Watcher => 800,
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

fn default_hull(kind: UnitKind, hero: Option<HeroId>) -> (Fixed, Fixed) {
    if kind == UnitKind::Hero
        && let Some(def) = hero.and_then(bota_core::hero_def)
    {
        return (
            Fixed::from_int(def.unit.collision),
            Fixed::from_int(def.unit.bound),
        );
    }
    match kind {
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
        UnitKind::Ward => (Fixed::from_int(8), Fixed::from_int(8)),
        UnitKind::Courier => (Fixed::from_int(16), Fixed::from_int(16)),
        UnitKind::Roshan => (Fixed::from_int(24), Fixed::from_int(24)),
        _ => (Fixed::from_int(24), Fixed::from_int(24)),
    }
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
