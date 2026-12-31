//! Minimal-size, full-coverage determinism pins for `dotaoss_world`.
//!
//! Dynamically covers with zero gaps across short deterministic partial matches:
//! - 128/128 heroes (`dotaoss_core::HEROES`): spawned, genuinely moved, genuinely cast abilities, and engaged in combat,
//! - 100% of `dotaoss_core::ITEMS` (pairwise disjoint sets whose union equals the full item registry):
//!   - 100% of `sold_items()` genuinely purchased via `Order::Buy`,
//!   - 100% of valid active items (`ItemDef.aim.is_some()` across sold, neutral artifacts, and gameplay items) genuinely activated,
//!   - 100% of `NEUTRAL_CRAFTING` artifacts and enchantments genuinely crafted via `Order::CraftNeutral`,
//!   - 100% of gameplay/objective unbuyable items genuinely obtained via their real mechanics,
//!   - explicitly guarded legacy unbuyable items + retired IDs accounted without leakage,
//! - 28/28 map objectives & core match mechanics genuinely activated with post-condition assertions.
//!
//! Supports the `DWTAPE01` per-tick `(world_hash, orders_hash)` tape format, exact-tick divergence
//! reporting (`DOTAOSS_COVERAGE_TAPE_DIR`, `DOTAOSS_COVERAGE_DUMP_TAPE_DIR`, `DOTAOSS_COVERAGE_PIN`,
//! `DOTAOSS_COVERAGE_DUMP_TICK`, `DOTAOSS_COVERAGE_STOP_AFTER_DUMP`), and fail-closed one-shot
//! recording (`DOTAOSS_COVERAGE_RECORD_PIN=1` + `DOTAOSS_COVERAGE_RECORD_TOKEN`).

#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use dotaoss_core::admission::Verdict;
use dotaoss_core::{
    Catalogue, DOTA_ID, DOTA_LOTUS_POOLS, DOTA_OUTPOSTS, DOTA_SECRET_SHOPS, DOTA_SHRINES,
    DOTA_TWIN_GATES, DOTA_WATCHERS, HERO_COUNT, HEROES, ITEM_COUNT, ITEMS, NEUTRAL_CRAFTING,
    ROSHAN_DAY_PIT, ROSHAN_DROPS, UseSpec, hero_def, item_by_key, item_def, map_of,
    neutral_artifact_tier, purchase_parts, rules, rules_for, sold_items,
};
use dotaoss_proto::{
    AbilityId, AbilitySlot, ActionPhase, Aim, Attribute, Cheat, EffectId, EntityId, EventKind,
    Fixed, HeroId, ItemId, ItemSlot, Order, OutgoingOrder, Pick, PlayerView, RulePreset, RuneKind,
    SideFacts, SlotId, TalentSlot, Target, Team, TickMode, UnitKind, UnitView, Vec2, WorldView,
    encode_frame_to_vec,
};
use dotaoss_world::chat::SeatChat;
use dotaoss_world::{
    DraftSetup, Match, MatchCommand, MatchSecrets, MatchSetup, Sandbox, Side, SideRecord,
};
use serde::{Deserialize, Serialize};

const PIN_SCHEMA_VERSION: u32 = 1;
const CHECKPOINT_INTERVAL: u32 = 100;
const HERO_HASH_BUCKETS: usize = 16;
const HERO_SLICE_MAX_TICKS: u32 = 3000;
const OBJECTIVES_MAX_TICKS: u32 = 5500;
const BASE_HERO_SLICE_SEED: u64 = 0x0000_C0DE_0001_0000;
const BASE_KIT_SLICE_SEED: u64 = 0x0000_C0DE_0002_0000;
const OBJECTIVES_SEED: u64 = 0x0000_C0DE_0001_9999;

/// Alphabetical hero kit buckets (`kit01`..`kit10`) matching `tools/recut/` (`crates/kits/dotaoss_kit01..10`).
const KIT_BUCKETS: [(&str, &str, &str); 10] = [
    ("kit01", "abaddon", "bounty_hunter"),
    ("kit02", "brewmaster", "dazzle"),
    ("kit03", "death_prophet", "furion"),
    ("kit04", "grimstroke", "kunkka"),
    ("kit05", "largo", "mars"),
    ("kit06", "medusa", "oracle"),
    ("kit07", "pangolier", "ringmaster"),
    ("kit08", "rubick", "spirit_breaker"),
    ("kit09", "storm_spirit", "ursa"),
    ("kit10", "vengefulspirit", "zeus"),
];

fn hero_module_name(hero_key: &str) -> &str {
    match hero_key {
        "npc_dota_hero_necrolyte" => "necrophos",
        "npc_dota_hero_queenofpain" => "queen_of_pain",
        "npc_dota_hero_nevermore" => "shadow_fiend",
        "npc_dota_hero_skeleton_king" => "wraith_king",
        "npc_dota_hero_zuus" => "zeus",
        other => other.strip_prefix("npc_dota_hero_").unwrap_or(other),
    }
}

fn kit_name_for_hero_key(hero_key: &str) -> Option<&'static str> {
    let module = hero_module_name(hero_key);
    KIT_BUCKETS
        .iter()
        .find(|&&(_, first, last)| module >= first && module <= last)
        .map(|&(name, _, _)| name)
}

const TAPE_MAGIC: &[u8; 8] = b"DWTAPE01";
const TAPE_VERSION: u32 = 1;
const TAPE_HEADER_LEN: usize = 40;
const TAPE_ENTRY_LEN: usize = 16;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

/// Unbuyable, non-neutral, non-retired legacy items that have no natural drop or craft path
/// in 7.42a (`ROSHAN_DROPS` removed Aghanim's Blessing in 7.38; Overlord/Javelin/Stout Shield
/// are unobtainable). Guarded dynamically in `validate_legacy_unbuyables()` so if any item
/// gains a real acquisition path in a future patch the test fails loudly.
const LEGACY_UNBUYABLE_KEYS: &[&str] = &[
    "item_aghanims_shard_roshan",
    "item_helm_of_the_overlord",
    "item_javelin",
    "item_recipe_helm_of_the_overlord",
    "item_stout_shield",
    "item_ultimate_scepter_roshan",
];

/// Active items (`ItemDef.aim.is_some()`) excluded from required genuine activation.
/// Must stay empty unless an item genuinely cannot be activated via `Order::Use` in standard rules.
const ACTIVE_USE_EXCLUSIONS: &[(&str, &str)] = &[];

// ---------------------------------------------------------------------------
// Hashing, formatting, atomic I/O, one-shot record token, and DWTAPE01
// ---------------------------------------------------------------------------

fn fnv_update(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash ^= u64::from(b);
        *hash = hash.wrapping_mul(FNV_PRIME);
    }
}

fn fnv_key(key: &str) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_update(&mut h, key.as_bytes());
    h
}

fn fmt_hex_u64(v: u64) -> String {
    format!("0x{v:016x}")
}

fn fmt_rust_hex_u64(v: u64) -> String {
    format!(
        "0x{:04x}_{:04x}_{:04x}_{:04x}",
        (v >> 48) & 0xffff,
        (v >> 32) & 0xffff,
        (v >> 16) & 0xffff,
        v & 0xffff
    )
}

fn parse_hex_u64(raw: &str) -> Result<u64, String> {
    let hex = raw
        .strip_prefix("0x")
        .ok_or_else(|| format!("expected 0x-prefixed u64 hex, got {raw:?}"))?;
    if hex.len() != 16 {
        return Err(format!("expected 16 hex digits, got {raw:?}"));
    }
    u64::from_str_radix(hex, 16).map_err(|e| format!("invalid hex u64 {raw:?}: {e}"))
}

fn consume_record_token(path: Option<&Path>) -> Result<(), String> {
    let p = path.ok_or_else(|| {
        "DOTAOSS_COVERAGE_RECORD_PIN=1 requires a one-shot DOTAOSS_COVERAGE_RECORD_TOKEN file"
            .to_owned()
    })?;
    if !p.is_file() {
        return Err(format!(
            "DOTAOSS_COVERAGE_RECORD_TOKEN does not exist or is not a file: {}",
            p.display()
        ));
    }
    fs::remove_file(p).map_err(|e| format!("failed consuming record token {}: {e}", p.display()))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
    fs::write(&tmp, bytes).map_err(|e| format!("write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        drop(fs::remove_file(&tmp));
        format!("rename {} -> {}: {e}", tmp.display(), path.display())
    })
}

fn hash_picks(name: &str, seed: u64, picks: &[Pick]) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_update(&mut h, b"coverage-pin-picks-v1");
    fnv_update(&mut h, name.as_bytes());
    fnv_update(&mut h, &seed.to_le_bytes());
    for p in picks {
        let tb = match p.team {
            Team::Radiant => 0u8,
            Team::Dire => 1,
            Team::Neutral => 2,
            Team::Demo => 3,
        };
        fnv_update(&mut h, &[p.slot.index(), tb]);
        fnv_update(&mut h, &p.hero.0.to_le_bytes());
    }
    h
}

fn fold_order(hash: &mut u64, tick: u32, seat: SlotId, order: &OutgoingOrder) {
    fnv_update(hash, &tick.to_le_bytes());
    fnv_update(hash, &[seat.index()]);
    let encoded = encode_frame_to_vec(&order.clone().message()).expect("encode OutgoingOrder");
    fnv_update(hash, &(encoded.len() as u32).to_le_bytes());
    fnv_update(hash, &encoded);
}

/// Folds the observable spectator `WorldView` and `SideFacts` (illusion owners & enemy ability
/// bars) at `tick` into the behavioral view fingerprint. Completely independent of internal
/// `World::hash()` / ECS storage layout.
fn fold_view_hash(hash: &mut u64, tick: u32, view: &WorldView, side_facts: &SideFacts) {
    fnv_update(hash, &tick.to_le_bytes());
    let encoded = encode_frame_to_vec(view).expect("encode WorldView");
    fnv_update(hash, &(encoded.len() as u32).to_le_bytes());
    fnv_update(hash, &encoded);
    let encoded_facts = encode_frame_to_vec(side_facts).expect("encode SideFacts");
    fnv_update(hash, &(encoded_facts.len() as u32).to_le_bytes());
    fnv_update(hash, &encoded_facts);
}

/// Folds the observable tick events at `tick` into the behavioral events fingerprint.
/// Completely independent of internal `World::hash()` / ECS storage layout.
fn fold_events_hash(hash: &mut u64, tick: u32, events: &[EventKind]) {
    fnv_update(hash, &tick.to_le_bytes());
    let encoded = encode_frame_to_vec(events).expect("encode EventKind slice");
    fnv_update(hash, &(encoded.len() as u32).to_le_bytes());
    fnv_update(hash, &encoded);
}

fn aggregate_behavioral_hash(outcomes: &[PinRunOutcome]) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_update(&mut h, b"coverage-behavioral-agg-v1");
    for o in outcomes {
        fnv_update(&mut h, o.name.as_bytes());
        fnv_update(&mut h, &[0]);
        fnv_update(&mut h, &o.final_view_hash.to_le_bytes());
        fnv_update(&mut h, &o.final_events_hash.to_le_bytes());
    }
    h
}

fn aggregate_kit_pins_hash(outcomes: &[PinRunOutcome]) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_update(&mut h, b"coverage-kit-pins-agg-v1");
    for o in outcomes {
        fnv_update(&mut h, o.name.as_bytes());
        fnv_update(&mut h, &[0]);
        fnv_update(&mut h, &o.final_tick.to_le_bytes());
        fnv_update(&mut h, &o.final_world_hash.to_le_bytes());
        fnv_update(&mut h, &o.final_orders_hash.to_le_bytes());
        fnv_update(&mut h, &o.final_view_hash.to_le_bytes());
        fnv_update(&mut h, &o.final_events_hash.to_le_bytes());
    }
    h
}

fn format_behavioral_pin_entry(name: &str, view_hash: u64, events_hash: u64) -> String {
    let vh = fmt_rust_hex_u64(view_hash);
    let eh = fmt_rust_hex_u64(events_hash);
    let single = format!("    ({name:?}, {vh}, {eh}),");
    if single.len() <= 64 {
        single
    } else {
        format!("    (\n        {name:?},\n        {vh},\n        {eh},\n    ),")
    }
}

fn aggregate_pins_hash(pins: &[PinManifestEntry]) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_update(&mut h, b"coverage-pins-agg-v1");
    for p in pins {
        fnv_update(&mut h, p.name.as_bytes());
        fnv_update(&mut h, &[0]);
        fnv_update(&mut h, &p.final_tick.to_le_bytes());
        fnv_update(&mut h, p.final_world_hash.as_bytes());
        fnv_update(&mut h, p.final_orders_hash.as_bytes());
    }
    h
}

#[derive(Debug)]
struct Tape {
    final_world_hash: u64,
    final_orders_hash: u64,
    entries: Vec<(u64, u64)>,
}

fn write_tape(path: &Path, entries: &[(u64, u64)]) -> Result<(), String> {
    let (fw, fo) = entries.last().copied().unwrap_or((0, 0));
    let mut body = Vec::with_capacity(entries.len() * TAPE_ENTRY_LEN);
    for &(w, o) in entries {
        body.extend_from_slice(&w.to_le_bytes());
        body.extend_from_slice(&o.to_le_bytes());
    }
    let mut cs = FNV_OFFSET;
    fnv_update(&mut cs, &body);
    let mut raw = Vec::with_capacity(TAPE_HEADER_LEN + body.len());
    raw.extend_from_slice(TAPE_MAGIC);
    raw.extend_from_slice(&TAPE_VERSION.to_le_bytes());
    raw.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    raw.extend_from_slice(&fw.to_le_bytes());
    raw.extend_from_slice(&fo.to_le_bytes());
    raw.extend_from_slice(&cs.to_le_bytes());
    raw.extend_from_slice(&body);
    write_atomic(path, &raw)
}

fn read_tape(path: &Path) -> Result<Tape, String> {
    let raw = fs::read(path).map_err(|e| format!("read tape {}: {e}", path.display()))?;
    if raw.len() < TAPE_HEADER_LEN || &raw[0..8] != TAPE_MAGIC {
        return Err(format!(
            "corrupt tape {}: invalid magic/header",
            path.display()
        ));
    }
    let u32_at = |i: usize| u32::from_le_bytes(raw[i..i + 4].try_into().expect("u32"));
    let u64_at = |i: usize| u64::from_le_bytes(raw[i..i + 8].try_into().expect("u64"));
    if u32_at(8) != TAPE_VERSION {
        return Err(format!(
            "unsupported tape version {} in {}",
            u32_at(8),
            path.display()
        ));
    }
    let (count, fw, fo, cs) = (u32_at(12) as usize, u64_at(16), u64_at(24), u64_at(32));
    let body = &raw[TAPE_HEADER_LEN..];
    if body.len() != count * TAPE_ENTRY_LEN {
        return Err(format!(
            "corrupt tape {}: body length mismatch",
            path.display()
        ));
    }
    let mut actual_cs = FNV_OFFSET;
    fnv_update(&mut actual_cs, body);
    if actual_cs != cs {
        return Err(format!(
            "corrupt tape {}: checksum mismatch ({} != {})",
            path.display(),
            fmt_hex_u64(cs),
            fmt_hex_u64(actual_cs)
        ));
    }
    let (chunks, _) = body.as_chunks::<TAPE_ENTRY_LEN>();
    let entries: Vec<(u64, u64)> = chunks
        .iter()
        .map(|c| {
            (
                u64::from_le_bytes(c[0..8].try_into().expect("u64")),
                u64::from_le_bytes(c[8..16].try_into().expect("u64")),
            )
        })
        .collect();
    if entries.last().is_some_and(|&(lw, lo)| lw != fw || lo != fo) {
        return Err(format!(
            "corrupt tape {}: header disagrees with final entry",
            path.display()
        ));
    }
    Ok(Tape {
        final_world_hash: fw,
        final_orders_hash: fo,
        entries,
    })
}

fn validate_tape_against_pin(pin: &PinManifestEntry, tape: &Tape) -> Result<(), String> {
    if tape.entries.len() != pin.final_tick as usize + 1 {
        return Err(format!(
            "tape length {} != {} for pin {}",
            tape.entries.len(),
            pin.final_tick as usize + 1,
            pin.name
        ));
    }
    if tape.final_world_hash != parse_hex_u64(&pin.final_world_hash)?
        || tape.final_orders_hash != parse_hex_u64(&pin.final_orders_hash)?
    {
        return Err(format!(
            "tape header disagrees with committed pin {}",
            pin.name
        ));
    }
    for cp in &pin.checkpoints {
        let Some(&(gw, go)) = tape.entries.get(cp.tick as usize) else {
            return Err(format!(
                "checkpoint {} exceeds tape length for {}",
                cp.tick, pin.name
            ));
        };
        if gw != parse_hex_u64(&cp.world_hash)? || go != parse_hex_u64(&cp.orders_hash)? {
            return Err(format!(
                "tape disagrees with pin {} at checkpoint {}",
                pin.name, cp.tick
            ));
        }
    }
    Ok(())
}

fn first_divergent_ticks(exp: &[(u64, u64)], act: &[(u64, u64)]) -> (Option<usize>, Option<usize>) {
    let common = exp.len().min(act.len());
    let (mut tw, mut to) = (None, None);
    for t in 0..common {
        if tw.is_none() && exp[t].0 != act[t].0 {
            tw = Some(t);
        }
        if to.is_none() && exp[t].1 != act[t].1 {
            to = Some(t);
        }
        if tw.is_some() && to.is_some() {
            break;
        }
    }
    if exp.len() != act.len() {
        (tw.or(Some(common)), to.or(Some(common)))
    } else {
        (tw, to)
    }
}

// ---------------------------------------------------------------------------
// Pin manifest JSON schema (deny_unknown_fields + verified aggregate coverage)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PinCheckpoint {
    tick: u32,
    world_hash: String,
    orders_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PinManifestEntry {
    name: String,
    seed: u64,
    heroes: Vec<String>,
    max_ticks: u32,
    final_tick: u32,
    final_world_hash: String,
    final_orders_hash: String,
    total_orders: u64,
    checkpoint_interval: u32,
    checkpoints: Vec<PinCheckpoint>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AggregateCoverage {
    heroes_count: usize,
    heroes_cast_count: usize,
    items_bought_count: usize,
    items_used_count: usize,
    neutral_artifacts_count: usize,
    neutral_enchantments_count: usize,
    objective_and_gameplay_items_count: usize,
    legacy_unbuyable_items_count: usize,
    retired_items_count: usize,
    total_registry_items: usize,
    objectives_count: usize,
    heroes: Vec<String>,
    items_bought: Vec<String>,
    items_used: Vec<String>,
    neutral_artifacts: Vec<String>,
    neutral_enchantments: Vec<String>,
    objective_and_gameplay_items: Vec<String>,
    legacy_unbuyable_items: Vec<String>,
    retired_items: Vec<String>,
    objectives: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CoveragePinDocument {
    schema_version: u32,
    checkpoint_interval: u32,
    coverage: AggregateCoverage,
    pins: Vec<PinManifestEntry>,
}

fn parse_manifest_json(raw: &str) -> Result<CoveragePinDocument, String> {
    let doc: CoveragePinDocument =
        serde_json::from_str(raw).map_err(|e| format!("invalid coverage pin JSON: {e}"))?;
    if doc.schema_version != PIN_SCHEMA_VERSION {
        return Err(format!(
            "unsupported coverage pin schema_version {}: expected {PIN_SCHEMA_VERSION}",
            doc.schema_version
        ));
    }
    if doc.checkpoint_interval == 0 || doc.pins.is_empty() {
        return Err("coverage pin manifest must have non-zero interval and >= 1 pin".to_owned());
    }
    let mut seen_names = BTreeSet::new();
    for pin in &doc.pins {
        if !seen_names.insert(pin.name.as_str()) {
            return Err(format!("duplicate coverage pin name {:?}", pin.name));
        }
        if pin.checkpoint_interval == 0 || pin.final_tick > pin.max_ticks {
            return Err(format!(
                "pin {} invalid bounds (interval={}, final_tick={}, max_ticks={})",
                pin.name, pin.checkpoint_interval, pin.final_tick, pin.max_ticks
            ));
        }
        let mut prev_tick = 0u32;
        for cp in &pin.checkpoints {
            if cp.tick <= prev_tick || cp.tick > pin.final_tick {
                return Err(format!(
                    "pin {} invalid checkpoint tick {} (prev={prev_tick}, final={})",
                    pin.name, cp.tick, pin.final_tick
                ));
            }
            let _ = (
                parse_hex_u64(&cp.world_hash)?,
                parse_hex_u64(&cp.orders_hash)?,
            );
            prev_tick = cp.tick;
        }
        let _ = (
            parse_hex_u64(&pin.final_world_hash)?,
            parse_hex_u64(&pin.final_orders_hash)?,
        );
    }
    Ok(doc)
}

fn load_manifest(path: &Path) -> Result<CoveragePinDocument, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    parse_manifest_json(&raw)
}

fn save_manifest(path: &Path, doc: &CoveragePinDocument) -> Result<(), String> {
    let mut json =
        serde_json::to_string_pretty(doc).map_err(|e| format!("serialize manifest: {e}"))?;
    json.push('\n');
    write_atomic(path, json.as_bytes())
}

fn default_manifest_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tools")
        .join("coverage_determinism_pins.json")
}

// ---------------------------------------------------------------------------
// MatchDriver: borrowed views, unified tick recording, lazy divergence trace
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct PrevTrace {
    tick: u32,
    orders_hash: u64,
    orders: Vec<(SlotId, OutgoingOrder)>,
    world_summary: String,
}

#[derive(Clone, Debug)]
struct LiveDivergence {
    tick: u32,
    prev: Option<PrevTrace>,
    cur_orders_hash: u64,
    cur_orders: Vec<(SlotId, OutgoingOrder)>,
    cur_events: Vec<EventKind>,
    cur_world_summary: String,
}

#[derive(Clone, Copy)]
struct RunOptions<'a> {
    checkpoint_interval: u32,
    expected_tape: Option<&'a [(u64, u64)]>,
    dump_tick: Option<u32>,
    stop_after_dump: bool,
}

#[derive(Clone, Debug, Default)]
struct CoverageSets {
    heroes_spawned: BTreeSet<HeroId>,
    heroes_moved: BTreeSet<HeroId>,
    heroes_acted: BTreeSet<HeroId>,
    heroes_cast: BTreeSet<HeroId>,
    items_bought: BTreeSet<ItemId>,
    items_used: BTreeSet<ItemId>,
    neutral_artifacts: BTreeSet<ItemId>,
    neutral_enchantments: BTreeSet<ItemId>,
    objective_and_gameplay_items: BTreeSet<ItemId>,
    legacy_unbuyable_items: BTreeSet<ItemId>,
    objectives: BTreeSet<String>,
}

struct PinRunOutcome {
    name: String,
    seed: u64,
    heroes: Vec<String>,
    max_ticks: u32,
    final_tick: u32,
    final_world_hash: u64,
    final_orders_hash: u64,
    final_view_hash: u64,
    final_events_hash: u64,
    total_orders: u64,
    checkpoints: Vec<PinCheckpoint>,
    tape: Vec<(u64, u64)>,
    live_divergence: Option<LiveDivergence>,
    cov: CoverageSets,
    stopped_after_dump: bool,
}

fn format_world_summary(view: &WorldView) -> String {
    let mut heroes = String::new();
    for p in &view.players {
        if !heroes.is_empty() {
            heroes.push_str(", ");
        }
        let hkey = hero_def(p.hero).map_or("?", |h| h.key);
        if let Some(u) = p.unit.and_then(|id| view.units.iter().find(|u| u.id == id)) {
            write!(
                heroes,
                "s{}:{}[({},{}) hp={}/{} mp={}/{}]",
                p.slot.index(),
                hkey,
                u.pos.x.to_int(),
                u.pos.y.to_int(),
                u.hp,
                u.max_hp,
                u.mana,
                u.max_mana
            )
            .expect("write to String is infallible");
        } else {
            write!(heroes, "s{}:{hkey}[dead]", p.slot.index())
                .expect("write to String is infallible");
        }
    }
    format!(
        "units={} loot={} runes={} projectiles={} heroes=[{heroes}]",
        view.units.len(),
        view.loot.len(),
        view.runes.len(),
        view.projectiles.len()
    )
}

struct TickDump<'a> {
    pin_name: &'a str,
    label: &'a str,
    tick: u32,
    world_hash: u64,
    orders_hash: u64,
    orders: &'a [(SlotId, OutgoingOrder)],
    events: &'a [EventKind],
    world_summary: &'a str,
}

fn print_tick_dump(dump: &TickDump<'_>) {
    println!(
        "COVERAGE_TICK_DUMP [{}:{}] tick={} world_hash={} orders_hash={} orders={} events={}",
        dump.pin_name,
        dump.label,
        dump.tick,
        fmt_hex_u64(dump.world_hash),
        fmt_hex_u64(dump.orders_hash),
        dump.orders.len(),
        dump.events.len()
    );
    println!("  world {}", dump.world_summary);
    for (seat, order) in dump.orders {
        println!("  order seat={} {order:?}", seat.index());
    }
    for ev in dump.events {
        println!("  event {ev:?}");
    }
}

fn player_of(view: &WorldView, seat: SlotId) -> Option<&PlayerView> {
    view.players.iter().find(|p| p.slot == seat)
}

fn unit_of(view: &WorldView, seat: SlotId) -> Option<&UnitView> {
    let uid = player_of(view, seat)?.unit?;
    view.units.iter().find(|u| u.id == uid)
}

fn find_item_slot(unit: &UnitView, item: ItemId) -> Option<ItemSlot> {
    unit.items.iter().enumerate().find_map(|(i, s)| {
        s.as_ref()
            .is_some_and(|st| st.id == item)
            .then_some(ItemSlot::new(i as u8).expect("slot fits"))
    })
}

fn is_legacy_unbuyable(id: ItemId) -> bool {
    item_def(id).is_some_and(|d| LEGACY_UNBUYABLE_KEYS.contains(&d.key))
}

fn is_gameplay_unbuyable(id: ItemId) -> bool {
    let Some(def) = item_def(id) else {
        return false;
    };
    !def.retired
        && !sold_items().any(|s| s == id)
        && neutral_artifact_tier(id).is_none()
        && !all_neutral_enchantments().contains(&id)
        && !LEGACY_UNBUYABLE_KEYS.contains(&def.key)
}

struct MatchDriver<'a> {
    name: String,
    seed: u64,
    max_ticks: u32,
    picks: Vec<Pick>,
    home_spots: [Vec2; 10],
    game: Match,
    seqs: [u32; 10],
    pending_orders: Vec<(SlotId, OutgoingOrder)>,
    orders_hash: u64,
    view_hash: u64,
    events_hash: u64,
    total_orders: u64,
    opts: RunOptions<'a>,
    tape: Vec<(u64, u64)>,
    checkpoints: Vec<PinCheckpoint>,
    live_divergence: Option<LiveDivergence>,
    prev: Option<PrevTrace>,
    stopped: bool,
    cov: CoverageSets,
    bought_orders_this_tick: BTreeSet<(SlotId, ItemId)>,
    crafted_seats_this_tick: BTreeSet<SlotId>,
    last_events: Vec<EventKind>,
}

impl<'a> MatchDriver<'a> {
    fn new(
        name: &str,
        seed: u64,
        max_ticks: u32,
        heroes: [HeroId; 10],
        opts: RunOptions<'a>,
    ) -> Self {
        let picks: Vec<Pick> = (0..10u8)
            .map(|s| Pick {
                slot: SlotId::new(s).expect("slot fits"),
                team: if s < 5 { Team::Radiant } else { Team::Dire },
                hero: heroes[usize::from(s)],
            })
            .collect();
        let setup = MatchSetup {
            map: DOTA_ID,
            rules: rules_for(DOTA_ID, RulePreset::Default),
            mode: TickMode::Lockstep,
            ack_timeout_ticks: 150,
            draft: DraftSetup::Fixed(picks.clone()),
            delays: Vec::new(),
            starting_gold_lost: Vec::new(),
            neutral_items: true,
            catalogue: Catalogue::FULL,
            sandbox: Some(Sandbox {
                cheats: true,
                ..Sandbox::default()
            }),
            chat: SeatChat::Pings,
            disconnect_grace_ticks: None,
        };
        let secrets = MatchSecrets::from_seed(seed);
        let mut game = Match::new_with(&dotaoss_world::KITS, &setup, &secrets)
            .expect("start 5v5 coverage match");
        let picks_h = hash_picks(name, seed, &picks);
        let _ = game.step();
        let open_h = game.hash().0;

        let mut home_spots = [Vec2::from_ints(2440, 2944); 10];
        let mut cov = CoverageSets::default();
        let mut view_hash = FNV_OFFSET;
        let mut events_hash = FNV_OFFSET;
        let open_summary = {
            let rec = game.record();
            fold_view_hash(&mut view_hash, 1, &rec.view, &rec.side_facts);
            fold_events_hash(&mut events_hash, 1, &rec.events);
            for p in &rec.view.players {
                if let Some(uid) = p.unit {
                    cov.heroes_spawned.insert(p.hero);
                    if let Some(u) = rec.view.units.iter().find(|u| u.id == uid) {
                        home_spots[usize::from(p.slot.index())] = u.pos;
                    }
                }
            }
            format_world_summary(&rec.view)
        };

        let mut drv = Self {
            name: name.to_owned(),
            seed,
            max_ticks,
            picks,
            home_spots,
            game,
            seqs: [0; 10],
            pending_orders: Vec::new(),
            orders_hash: FNV_OFFSET,
            view_hash,
            events_hash,
            total_orders: 0,
            opts,
            tape: Vec::with_capacity(512),
            checkpoints: Vec::new(),
            live_divergence: None,
            prev: None,
            stopped: false,
            cov,
            bought_orders_this_tick: BTreeSet::new(),
            crafted_seats_this_tick: BTreeSet::new(),
            last_events: Vec::new(),
        };
        // Tick 0: picks/seed fingerprint.
        drv.record_tick(
            0,
            picks_h,
            FNV_OFFSET,
            Vec::new(),
            Vec::new(),
            String::new(),
        );
        // Tick 1: opening world snapshot.
        if !drv.stopped {
            drv.record_tick(1, open_h, FNV_OFFSET, Vec::new(), Vec::new(), open_summary);
        }
        drv
    }

    fn record_tick(
        &mut self,
        tick: u32,
        wh: u64,
        oh: u64,
        orders: Vec<(SlotId, OutgoingOrder)>,
        events: Vec<EventKind>,
        world_summary: String,
    ) {
        self.tape.push((wh, oh));
        if tick > 0
            && self.opts.checkpoint_interval > 0
            && tick.is_multiple_of(self.opts.checkpoint_interval)
        {
            self.checkpoints.push(PinCheckpoint {
                tick,
                world_hash: fmt_hex_u64(wh),
                orders_hash: fmt_hex_u64(oh),
            });
        }

        let need_div = self.live_divergence.is_none()
            && self
                .opts
                .expected_tape
                .is_some_and(|e| e.get(tick as usize).map(|x| x.0) != Some(wh));
        if need_div {
            self.live_divergence = Some(LiveDivergence {
                tick,
                prev: self.prev.clone(),
                cur_orders_hash: oh,
                cur_orders: orders.clone(),
                cur_events: events.clone(),
                cur_world_summary: world_summary.clone(),
            });
        }

        if let Some(dt) = self.opts.dump_tick {
            if dt == tick {
                let label = if tick == 0 {
                    "draft"
                } else if tick == 1 {
                    "opening"
                } else {
                    "T"
                };
                print_tick_dump(&TickDump {
                    pin_name: &self.name,
                    label,
                    tick,
                    world_hash: wh,
                    orders_hash: oh,
                    orders: &orders,
                    events: &events,
                    world_summary: &world_summary,
                });
                if self.opts.stop_after_dump {
                    self.stopped = true;
                }
            } else if dt > 0 && dt - 1 == tick {
                print_tick_dump(&TickDump {
                    pin_name: &self.name,
                    label: "T-1",
                    tick,
                    world_hash: wh,
                    orders_hash: oh,
                    orders: &orders,
                    events: &events,
                    world_summary: &world_summary,
                });
            }
        }

        if self.live_divergence.is_none() && self.opts.expected_tape.is_some() {
            self.prev = Some(PrevTrace {
                tick,
                orders_hash: oh,
                orders,
                world_summary,
            });
        }
    }

    fn tick(&self) -> u32 {
        self.game.tick().index()
    }

    fn side_of(seat: SlotId) -> Side {
        if seat.index() < 5 {
            Side::Radiant
        } else {
            Side::Dire
        }
    }

    fn spectator(&mut self) -> &WorldView {
        &self.game.record().view
    }

    fn side_record(&mut self, side: Side) -> Arc<SideRecord> {
        Arc::clone(self.game.side(side))
    }

    fn home_pos(&self, seat: SlotId) -> Vec2 {
        self.home_spots[usize::from(seat.index())]
    }

    fn seat_unit_id(&mut self, seat: SlotId) -> Option<EntityId> {
        let side = self.side_record(Self::side_of(seat));
        unit_of(&side.view, seat).map(|u| u.id)
    }

    fn seat_alive(&mut self, seat: SlotId) -> bool {
        let side = self.side_record(Self::side_of(seat));
        unit_of(&side.view, seat).is_some_and(|u| u.hp > 0)
    }

    fn swinging(&mut self, seat: SlotId) -> bool {
        let side = self.side_record(Self::side_of(seat));
        unit_of(&side.view, seat)
            .and_then(|u| u.action)
            .is_some_and(|action| {
                matches!(
                    action.phase,
                    ActionPhase::AttackWindup | ActionPhase::AttackBackswing
                )
            })
    }

    fn ensure_alive_all(&mut self) {
        let mut any = false;
        for s in 0..10u8 {
            if !self.seat_alive(SlotId::new(s).expect("slot fits")) {
                self.submit_cheat(SlotId::new(s).expect("slot fits"), None, Cheat::Respawn);
                any = true;
            }
        }
        if any {
            self.step_one();
        }
    }

    fn madstone_sum(&mut self, seats: &[SlotId]) -> u32 {
        let sv = self.spectator();
        seats
            .iter()
            .filter_map(|&s| player_of(sv, s))
            .filter_map(|p| p.neutral_offer().map(|o| u32::from(o.madstone)))
            .sum()
    }

    fn is_legal(&self, seat: SlotId, unit: Option<EntityId>, order: Order) -> bool {
        let cmd = MatchCommand::Unit {
            unit,
            order,
            queue: dotaoss_proto::QueueMode::Now,
        };
        matches!(self.game.check(seat, &cmd), Ok(Verdict::Legal))
    }

    fn is_cheat_legal(&self, seat: SlotId, unit: Option<EntityId>, cheat: Cheat) -> bool {
        let cmd = MatchCommand::Cheat { unit, cheat };
        matches!(self.game.check(seat, &cmd), Ok(Verdict::Legal))
    }

    fn submit_order(&mut self, seat: SlotId, unit: Option<EntityId>, order: Order) -> bool {
        if self.stopped {
            return false;
        }
        let idx = usize::from(seat.index());
        self.seqs[idx] = self.seqs[idx].saturating_add(1);
        let seq = self.seqs[idx];
        let tick = self.game.tick();
        if let Order::Buy { item } = &order {
            self.bought_orders_this_tick.insert((seat, *item));
        }
        if matches!(order, Order::CraftNeutral { .. }) {
            self.crafted_seats_this_tick.insert(seat);
        }
        let outgoing = OutgoingOrder::unit(seq, unit, order, tick, dotaoss_proto::QueueMode::Now);
        let cmd = MatchCommand::Unit {
            unit,
            order,
            queue: dotaoss_proto::QueueMode::Now,
        };
        if self.game.submit(seat, seq, Some(tick), cmd).is_ok() {
            self.pending_orders.push((seat, outgoing));
            true
        } else {
            false
        }
    }

    fn submit_seat_order(&mut self, seat: SlotId, order: dotaoss_proto::SeatOrder) -> bool {
        if self.stopped {
            return false;
        }
        let idx = usize::from(seat.index());
        self.seqs[idx] = self.seqs[idx].saturating_add(1);
        let seq = self.seqs[idx];
        let tick = self.game.tick();
        let outgoing = OutgoingOrder::seat(seq, order, tick);
        let cmd = MatchCommand::Seat(order);
        if self.game.submit(seat, seq, Some(tick), cmd).is_ok() {
            self.pending_orders.push((seat, outgoing));
            true
        } else {
            false
        }
    }

    fn submit_cheat(&mut self, seat: SlotId, unit: Option<EntityId>, cheat: Cheat) {
        if self.stopped {
            return;
        }
        let idx = usize::from(seat.index());
        self.seqs[idx] = self.seqs[idx].saturating_add(1);
        let seq = self.seqs[idx];
        let tick = self.game.tick();
        let outgoing = OutgoingOrder::cheat(seq, unit, cheat, tick);
        let cmd = MatchCommand::Cheat { unit, cheat };
        self.game
            .submit(seat, seq, Some(tick), cmd)
            .unwrap_or_else(|e| {
                panic!(
                    "cheat rejected in pin {} tick {} seat {}: {cheat:?} -> {e:?}",
                    self.name,
                    self.tick(),
                    seat.index()
                )
            });
        self.pending_orders.push((seat, outgoing));
    }

    fn teleport_near(&mut self, seat: SlotId, target: Vec2) -> Vec2 {
        const OFFSETS: &[(i32, i32)] = &[
            (0, 0),
            (80, 0),
            (-80, 0),
            (0, 80),
            (0, -80),
            (80, 80),
            (-80, -80),
            (80, -80),
            (-80, 80),
            (150, 0),
            (-150, 0),
            (0, 150),
            (0, -150),
            (150, 150),
            (-150, -150),
            (150, -150),
            (-150, 150),
            (240, 0),
            (-240, 0),
            (0, 240),
            (0, -240),
            (320, 0),
            (-320, 0),
            (0, 320),
            (0, -320),
        ];
        for &(dx, dy) in OFFSETS {
            let at = Vec2::from_ints(target.x.to_int() + dx, target.y.to_int() + dy);
            if self.is_cheat_legal(seat, None, Cheat::Teleport { at }) {
                self.submit_cheat(seat, None, Cheat::Teleport { at });
                return at;
            }
        }
        let verdict = self.game.check(
            seat,
            &MatchCommand::Cheat {
                unit: None,
                cheat: Cheat::Teleport { at: target },
            },
        );
        panic!(
            "no open teleport ground near ({}, {}) in pin {} tick {} seat {} (verdict={verdict:?})",
            target.x.to_int(),
            target.y.to_int(),
            self.name,
            self.tick(),
            seat.index()
        );
    }

    fn plant_tree_near(&mut self, seat: SlotId, target: Vec2) -> Vec2 {
        const OFFSETS: &[(i32, i32)] = &[
            (0, 0),
            (90, 0),
            (-90, 0),
            (0, 90),
            (0, -90),
            (90, 90),
            (-90, -90),
            (160, 0),
            (-160, 0),
            (0, 160),
            (0, -160),
            (220, 100),
            (-220, -100),
        ];
        for &(dx, dy) in OFFSETS {
            let at = Vec2::from_ints(target.x.to_int() + dx, target.y.to_int() + dy);
            if self.is_cheat_legal(seat, None, Cheat::PlantTree { at }) {
                self.submit_cheat(seat, None, Cheat::PlantTree { at });
                return at;
            }
        }
        panic!(
            "no open tree spot near ({}, {}) in pin {} tick {}",
            target.x.to_int(),
            target.y.to_int(),
            self.name,
            self.tick()
        );
    }

    fn use_held_item(&mut self, seat: SlotId, item: ItemId, target: Target) -> bool {
        let side = self.side_record(Self::side_of(seat));
        let Some(slot) = unit_of(&side.view, seat).and_then(|u| find_item_slot(u, item)) else {
            return false;
        };
        self.submit_order(seat, None, Order::Use { slot, target })
    }

    fn step_one(&mut self) {
        if self.stopped {
            return;
        }
        let orders = std::mem::take(&mut self.pending_orders);
        let bought = std::mem::take(&mut self.bought_orders_this_tick);
        let crafted = std::mem::take(&mut self.crafted_seats_this_tick);

        let _ = self.game.step();
        let tick = self.game.tick().index();
        let wh = self.game.hash().0;
        assert!(
            tick <= self.max_ticks,
            "pin {} exceeded max_ticks bound ({tick} > {})",
            self.name,
            self.max_ticks
        );

        for (seat, order) in &orders {
            fold_order(&mut self.orders_hash, tick, *seat, order);
            self.total_orders += 1;
        }
        let oh = self.orders_hash;

        let need_summary = self.opts.expected_tape.is_some()
            || self
                .opts
                .dump_tick
                .is_some_and(|dt| tick == dt || tick + 1 == dt);

        let (events, world_summary) = {
            let rec = self.game.record();
            let view = &rec.view;
            fold_view_hash(&mut self.view_hash, tick, view, &rec.side_facts);
            fold_events_hash(&mut self.events_hash, tick, &rec.events);
            let events: Vec<EventKind> = rec.events.clone();

            // Attribute genuine orders, item uses, casts, attacks, neutrals, and gameplay items.
            for ev in &events {
                match ev {
                    EventKind::ItemBought { slot, item } => {
                        if bought.contains(&(*slot, *item)) {
                            self.cov.items_bought.insert(*item);
                        }
                    }
                    EventKind::ItemUsed { item, .. } | EventKind::ItemPlaced { item, .. } => {
                        if !is_legacy_unbuyable(*item) {
                            self.cov.items_used.insert(*item);
                        }
                    }
                    EventKind::AbilityCast {
                        caster, ability, ..
                    } => {
                        if let Some(p) = view.players.iter().find(|p| p.unit == Some(*caster)) {
                            if let Some(hd) = hero_def(p.hero)
                                && (hd.abilities.contains(ability) || hd.innate == Some(*ability))
                            {
                                self.cov.heroes_cast.insert(p.hero);
                            }
                            self.cov.heroes_acted.insert(p.hero);
                        }
                    }
                    EventKind::AttackLaunched { attacker, .. } => {
                        if let Some(p) = view.players.iter().find(|p| p.unit == Some(*attacker)) {
                            self.cov.heroes_acted.insert(p.hero);
                        }
                    }
                    _ => {}
                }
            }

            for p in &view.players {
                let Some(u) = p.unit.and_then(|id| view.units.iter().find(|u| u.id == id)) else {
                    continue;
                };
                // Credit Winter Wyvern's Eldwurm's Edda strictly upon observing its real applied effect!
                if u.effects.iter().any(|e| e.id == EffectId::ELDWURMS_EDDA) {
                    self.cov.items_used.insert(ItemId::ELDWURMS_EDDA);
                }
                if let Some(n) = u.neutral {
                    if let Some(artifact) = n.artifact {
                        if crafted.contains(&p.slot) && neutral_artifact_tier(artifact).is_some() {
                            self.cov.neutral_artifacts.insert(artifact);
                        }
                        if is_gameplay_unbuyable(artifact) {
                            self.cov.objective_and_gameplay_items.insert(artifact);
                        }
                    }
                    if crafted.contains(&p.slot)
                        && let Some(e) = n.enchantment
                    {
                        self.cov.neutral_enchantments.insert(e.item);
                    }
                }
                for st in u.items.iter().flatten() {
                    if is_gameplay_unbuyable(st.id) {
                        self.cov.objective_and_gameplay_items.insert(st.id);
                    }
                }
            }

            let summary = if need_summary {
                format_world_summary(view)
            } else {
                String::new()
            };
            (events, summary)
        };

        self.last_events = events.clone();
        self.record_tick(tick, wh, oh, orders, events, world_summary);
    }

    fn step_n(&mut self, n: u32) {
        for _ in 0..n {
            if self.stopped {
                break;
            }
            self.step_one();
        }
    }

    fn wait_until(&mut self, max_ticks: u32, mut pred: impl FnMut(&mut Self) -> bool) -> bool {
        if pred(self) {
            return true;
        }
        for _ in 0..max_ticks {
            if self.stopped {
                return false;
            }
            self.step_one();
            if pred(self) {
                return true;
            }
        }
        false
    }

    fn wait_for_event(&mut self, max_ticks: u32, mut pred: impl FnMut(&EventKind) -> bool) -> bool {
        let mut seen = false;
        self.wait_until(max_ticks, |d| {
            if d.last_events.iter().any(&mut pred) {
                seen = true;
            }
            seen
        })
    }

    fn finish(self) -> PinRunOutcome {
        let (final_world_hash, final_orders_hash) = self.tape.last().copied().unwrap_or((0, 0));
        let heroes = self
            .picks
            .iter()
            .map(|p| hero_def(p.hero).expect("hero").key.to_owned())
            .collect();
        PinRunOutcome {
            name: self.name,
            seed: self.seed,
            heroes,
            max_ticks: self.max_ticks,
            final_tick: self.game.tick().index(),
            final_world_hash,
            final_orders_hash,
            final_view_hash: self.view_hash,
            final_events_hash: self.events_hash,
            total_orders: self.total_orders,
            checkpoints: self.checkpoints,
            tape: self.tape,
            live_divergence: self.live_divergence,
            cov: self.cov,
            stopped_after_dump: self.stopped,
        }
    }
}

// ---------------------------------------------------------------------------
// Dynamic registry queries & stable FNV-1a key-hash partitioning (P2-5)
// ---------------------------------------------------------------------------

struct HeroSliceSpec {
    name: String,
    seed: u64,
    heroes: [HeroId; 10],
    non_recipe_per_seat: [Vec<ItemId>; 10],
    recipe_per_seat: [Vec<ItemId>; 10],
}

fn pad_to_ten(mut list: Vec<HeroId>, fillers: &[HeroId]) -> [HeroId; 10] {
    for &f in fillers {
        if list.len() == 10 {
            break;
        }
        if !list.contains(&f) {
            list.push(f);
        }
    }
    list.try_into().expect("10 distinct heroes per slice")
}

/// Stable key-hash partitioning for both `HEROES` and `sold_items()` (P2-5):
/// - Each hero maps to bucket `fnv_key(hero.key) % HERO_HASH_BUCKETS`, sorted by key;
///   overflow beyond 10 in a bucket spills into `heroes_overflow_XX` slices only.
/// - Each sold item maps to `(bucket = fnv_key(item.key) % HERO_HASH_BUCKETS, seat = (fnv_key(item.key) >> 16) % 10)`.
///
/// Adding or removing a single sold item perturbs only its single bucket; adding or removing a
/// hero whose key sorts after the 20-key filler window likewise perturbs only its single bucket.
fn build_hero_slice_specs() -> Vec<HeroSliceSpec> {
    let mut all_heroes: Vec<(HeroId, &'static str)> = HEROES
        .iter()
        .enumerate()
        .map(|(i, h)| (HeroId(i as u16), h.key))
        .collect();
    all_heroes.sort_by_key(|&(_, key)| key);
    let fillers: Vec<HeroId> = all_heroes.iter().take(20).map(|&(id, _)| id).collect();

    let mut buckets: Vec<Vec<HeroId>> = vec![Vec::new(); HERO_HASH_BUCKETS];
    for &(id, key) in &all_heroes {
        buckets[(fnv_key(key) as usize) % HERO_HASH_BUCKETS].push(id);
    }

    let mut overflow = Vec::new();
    let mut primary_heroes: Vec<[HeroId; 10]> = Vec::with_capacity(HERO_HASH_BUCKETS);
    for mut b in buckets {
        if b.len() > 10 {
            overflow.extend(b.drain(10..));
        }
        primary_heroes.push(pad_to_ten(b, &fillers));
    }

    let mut non_rec: Vec<[Vec<ItemId>; 10]> = (0..HERO_HASH_BUCKETS)
        .map(|_| std::array::from_fn(|_| Vec::new()))
        .collect();
    let mut rec: Vec<[Vec<ItemId>; 10]> = (0..HERO_HASH_BUCKETS)
        .map(|_| std::array::from_fn(|_| Vec::new()))
        .collect();

    let mut sold_sorted: Vec<(ItemId, &'static str, bool)> = sold_items()
        .map(|id| {
            let def = item_def(id).expect("sold item def");
            (id, def.key, def.key.starts_with("item_recipe_"))
        })
        .collect();
    sold_sorted.sort_by_key(|&(_, key, _)| key);

    for (id, key, is_recipe) in sold_sorted {
        let h = fnv_key(key);
        let bucket = (h as usize) % HERO_HASH_BUCKETS;
        let seat = ((h >> 16) as usize) % 10;
        if is_recipe {
            rec[bucket][seat].push(id);
        } else {
            non_rec[bucket][seat].push(id);
        }
    }

    let mut specs = Vec::with_capacity(HERO_HASH_BUCKETS + overflow.len().div_ceil(10));
    for (idx, ((heroes, nr), r)) in primary_heroes.into_iter().zip(non_rec).zip(rec).enumerate() {
        specs.push(HeroSliceSpec {
            name: format!("heroes_{idx:02}"),
            seed: BASE_HERO_SLICE_SEED + idx as u64,
            heroes,
            non_recipe_per_seat: nr,
            recipe_per_seat: r,
        });
    }
    for (ov_idx, chunk) in overflow.chunks(10).enumerate() {
        specs.push(HeroSliceSpec {
            name: format!("heroes_overflow_{ov_idx:02}"),
            seed: BASE_HERO_SLICE_SEED + 0x1000 + ov_idx as u64,
            heroes: pad_to_ten(chunk.to_vec(), &fillers),
            non_recipe_per_seat: std::array::from_fn(|_| Vec::new()),
            recipe_per_seat: std::array::from_fn(|_| Vec::new()),
        });
    }
    specs
}

fn all_neutral_artifacts() -> BTreeSet<ItemId> {
    let mut set = BTreeSet::new();
    for tier in NEUTRAL_CRAFTING.tiers {
        for pool in tier.artifact_pools {
            for a in pool.artifacts {
                set.insert(a.item);
            }
        }
    }
    set
}

fn all_neutral_enchantments() -> BTreeSet<ItemId> {
    let mut set = BTreeSet::new();
    for tier in NEUTRAL_CRAFTING.tiers {
        for e in tier
            .enchantments
            .global
            .iter()
            .chain(tier.enchantments.strength)
            .chain(tier.enchantments.agility)
            .chain(tier.enchantments.intelligence)
            .chain(tier.enchantments.universal)
        {
            set.insert(e.item);
        }
    }
    set
}

fn tier_artifacts(tier_1based: u8) -> Vec<ItemId> {
    let tier = &NEUTRAL_CRAFTING.tiers[usize::from(tier_1based - 1)];
    tier.artifact_pools
        .iter()
        .flat_map(|p| p.artifacts.iter().map(|a| a.item))
        .collect()
}

fn tier_enchantments_for_primary(tier_1based: u8, primary: Option<Attribute>) -> Vec<ItemId> {
    let e = &NEUTRAL_CRAFTING.tiers[usize::from(tier_1based - 1)].enchantments;
    let specific = match primary {
        Some(Attribute::Strength) => e.strength,
        Some(Attribute::Agility) => e.agility,
        Some(Attribute::Intelligence) => e.intelligence,
        None => e.universal,
    };
    let mut out = Vec::new();
    for item in specific.iter().chain(e.global.iter()).map(|x| x.item) {
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

fn choose_neutral_offer_indices(
    global_seat: usize,
    tier: u8,
    recraft_step: usize,
    primary: Option<Attribute>,
    offer_arts: &[ItemId],
    offer_enchs: &[dotaoss_proto::NeutralEnchantmentView],
) -> (u8, u8) {
    let all_arts = tier_artifacts(tier);
    let art_idx = if all_arts.is_empty() {
        0
    } else {
        let want =
            all_arts[(global_seat + usize::from(tier) * 5 + recraft_step * 7) % all_arts.len()];
        offer_arts
            .iter()
            .position(|&id| id == want)
            .unwrap_or((global_seat + usize::from(tier) + recraft_step) % offer_arts.len())
    };
    let all_enchs = tier_enchantments_for_primary(tier, primary);
    let ench_idx = if all_enchs.is_empty() {
        0
    } else {
        let want =
            all_enchs[(global_seat + usize::from(tier) * 3 + recraft_step * 5) % all_enchs.len()];
        offer_enchs
            .iter()
            .position(|e| e.item == want)
            .unwrap_or((global_seat + usize::from(tier) + recraft_step) % offer_enchs.len())
    };
    (art_idx as u8, ench_idx as u8)
}

// ---------------------------------------------------------------------------
// Genuine shop buying, bag clearing, and smart target probing
// ---------------------------------------------------------------------------

fn secret_pos_for(seat: SlotId) -> Vec2 {
    if seat.index() < 5 {
        DOTA_SECRET_SHOPS[0].pos
    } else {
        DOTA_SECRET_SHOPS[1].pos
    }
}

fn buy_item_genuinely(d: &mut MatchDriver<'_>, seat: SlotId, item: ItemId, depth: u8) {
    if d.stopped || depth > 8 {
        return;
    }
    if !d.seat_alive(seat) {
        d.submit_cheat(seat, None, Cheat::Respawn);
        d.step_one();
    }
    let def = item_def(item).expect("buyable item exists");
    if !def.components.is_empty() {
        for &comp in def.components {
            if item_def(comp).is_some_and(|c| !c.components.is_empty()) {
                buy_item_genuinely(d, seat, comp, depth + 1);
            }
        }
    }

    let (held, primary) = {
        let side = d.side_record(MatchDriver::side_of(seat));
        let Some(player) = player_of(&side.view, seat) else {
            return;
        };
        let hero_unit = unit_of(&side.view, seat);
        let mut h = Vec::new();
        if let Some(u) = hero_unit {
            h.extend(u.items.iter().flatten().map(|s| s.id));
        }
        if let Some(st) = player.stash() {
            h.extend(st.iter().flatten().map(|s| s.id));
        }
        (h, hero_unit.and_then(|u| u.primary))
    };

    let missing = purchase_parts(item, &held, primary);
    let has_secret = missing
        .iter()
        .any(|&p| item_def(p).is_some_and(|pd| pd.secret_shop));
    let has_home = missing
        .iter()
        .any(|&p| item_def(p).is_some_and(|pd| !pd.secret_shop));

    if has_secret && has_home {
        let home = d.home_pos(seat);
        d.teleport_near(seat, home);
        d.step_one();
        for &part in &missing {
            if item_def(part).is_some_and(|pd| !pd.secret_shop) {
                d.submit_order(seat, None, Order::Buy { item: part });
                d.step_one();
            }
        }
        d.teleport_near(seat, secret_pos_for(seat));
        d.step_one();
        d.submit_order(seat, None, Order::Buy { item });
        d.step_one();
    } else if has_secret {
        d.teleport_near(seat, secret_pos_for(seat));
        d.step_one();
        d.submit_order(seat, None, Order::Buy { item });
        d.step_one();
    } else {
        let home = d.home_pos(seat);
        d.teleport_near(seat, home);
        d.step_one();
        d.submit_order(seat, None, Order::Buy { item });
        d.step_one();
    }
}

fn clear_bag_at_home(d: &mut MatchDriver<'_>, seat: SlotId) {
    if d.stopped {
        return;
    }
    if !d.seat_alive(seat) {
        d.submit_cheat(seat, None, Cheat::Respawn);
        d.step_one();
    }
    let home = d.home_pos(seat);
    d.teleport_near(seat, home);
    d.step_one();
    let to_clear: Vec<ItemSlot> = {
        let side = d.side_record(MatchDriver::side_of(seat));
        let mut out = Vec::new();
        if let Some(u) = unit_of(&side.view, seat) {
            for (i, st) in u.items.iter().enumerate() {
                if let Some(item) = st
                    && !matches!(item.id, ItemId::GRISGRIS | ItemId::ELDWURMS_EDDA)
                {
                    out.push(ItemSlot::new(i as u8).expect("slot fits"));
                }
            }
        }
        if let Some(st) = player_of(&side.view, seat).and_then(|p| p.stash()) {
            for (i, item) in st.iter().enumerate() {
                if item.is_some() {
                    out.push(ItemSlot::new((9 + i) as u8).expect("slot fits"));
                }
            }
        }
        out
    };
    for slot in to_clear {
        let sell = Order::Sell { slot };
        if d.is_legal(seat, None, sell) {
            d.submit_order(seat, None, sell);
        } else if slot.index() < 9 {
            let put = Order::Put {
                slot,
                target: dotaoss_proto::PutTarget::None,
            };
            if d.is_legal(seat, None, put) {
                d.submit_order(seat, None, put);
            }
        }
    }
    d.step_one();
}

struct TargetProbe<'a> {
    me: &'a UnitView,
    enemy_hero: Option<&'a UnitView>,
    ally_hero: Option<&'a UnitView>,
    enemy_creep: Option<&'a UnitView>,
    tree_pos: Vec2,
    allied_tower: Vec2,
    open_ground: Vec2,
}

fn find_legal_cast_order(
    d: &MatchDriver<'_>,
    seat: SlotId,
    slot: AbilitySlot,
    aim: Aim,
    probe: &TargetProbe<'_>,
) -> Option<Order> {
    let me = probe.me;
    let enemy_pos = probe.enemy_hero.map_or(probe.open_ground, |u| u.pos);
    let candidates: Vec<Target> = match aim {
        Aim::Own => vec![Target::None],
        Aim::Unit => {
            let mut v = Vec::new();
            if let Some(e) = probe.enemy_hero {
                v.push(Target::Unit(e.id));
            }
            if let Some(c) = probe.enemy_creep {
                v.push(Target::Unit(c.id));
            }
            if let Some(a) = probe.ally_hero {
                v.push(Target::Unit(a.id));
            }
            v.push(Target::Unit(me.id));
            v.push(Target::Pos(enemy_pos));
            v.push(Target::None);
            v
        }
        Aim::Point => vec![
            Target::Pos(enemy_pos),
            Target::Pos(probe.open_ground),
            Target::Pos(me.pos),
            Target::Pos(probe.tree_pos),
        ],
        Aim::Tree => vec![Target::Pos(probe.tree_pos)],
        Aim::Building => vec![Target::Pos(probe.allied_tower), Target::Pos(enemy_pos)],
        Aim::Vector => vec![
            Target::Vector {
                start: enemy_pos,
                end: me.pos,
            },
            Target::Vector {
                start: me.pos,
                end: enemy_pos,
            },
        ],
    };
    candidates.into_iter().find_map(|target| {
        let order = Order::Cast { slot, target };
        d.is_legal(seat, None, order).then_some(order)
    })
}

fn item_target_candidates(def: &dotaoss_core::ItemDef, probe: &TargetProbe<'_>) -> Vec<Target> {
    let me = probe.me;
    let enemy_pos = probe.enemy_hero.map_or(probe.open_ground, |u| u.pos);
    let mut out = Vec::new();
    match def.effect {
        UseSpec::FellTree => out.push(Target::Pos(probe.tree_pos)),
        UseSpec::Transmute | UseSpec::Dominate { .. } => {
            if let Some(c) = probe.enemy_creep {
                out.push(Target::Unit(c.id));
            }
        }
        UseSpec::Teleport(_) => out.push(Target::Pos(probe.allied_tower)),
        UseSpec::PlantTree { .. }
        | UseSpec::Blink { .. }
        | UseSpec::Ward { .. }
        | UseSpec::Dispense
        | UseSpec::GemScan { .. }
        | UseSpec::Meteor { .. }
        | UseSpec::AreaEffect(_) => {
            if def.aim == Some(Aim::Own) {
                out.push(Target::None);
            }
            out.push(Target::Pos(probe.open_ground));
            out.push(Target::Pos(enemy_pos));
        }
        _ => match def.aim {
            Some(Aim::Own) => out.push(Target::None),
            Some(Aim::Tree) => out.push(Target::Pos(probe.tree_pos)),
            Some(Aim::Point) => {
                out.push(Target::Pos(enemy_pos));
                out.push(Target::Pos(probe.open_ground));
                out.push(Target::Pos(probe.tree_pos));
            }
            Some(Aim::Building) => out.push(Target::Pos(probe.allied_tower)),
            Some(Aim::Unit) => {
                if let Some(e) = probe.enemy_hero {
                    out.push(Target::Unit(e.id));
                }
                if let Some(a) = probe.ally_hero {
                    out.push(Target::Unit(a.id));
                }
                out.push(Target::Unit(me.id));
                if let Some(c) = probe.enemy_creep {
                    out.push(Target::Unit(c.id));
                }
                out.push(Target::Pos(enemy_pos));
            }
            _ => {
                out.push(Target::None);
                if let Some(e) = probe.enemy_hero {
                    out.push(Target::Unit(e.id));
                }
                if let Some(a) = probe.ally_hero {
                    out.push(Target::Unit(a.id));
                }
                out.push(Target::Unit(me.id));
                out.push(Target::Pos(probe.open_ground));
            }
        },
    }
    out
}

fn build_probe<'a>(
    view: &'a WorldView,
    me: &'a UnitView,
    tree_pos: Vec2,
    allied_tower: Vec2,
) -> TargetProbe<'a> {
    let enemy_hero = view
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Hero && u.team != me.team)
        .min_by_key(|u| u.pos.distance_squared(me.pos));
    let ally_hero = view
        .units
        .iter()
        .filter(|u| u.kind == UnitKind::Hero && u.team == me.team && u.id != me.id)
        .min_by_key(|u| u.pos.distance_squared(me.pos));
    let enemy_creep = view
        .units
        .iter()
        .filter(|u| {
            u.team != me.team
                && u.owner.is_none()
                && matches!(
                    u.kind,
                    UnitKind::CreepMelee | UnitKind::CreepRanged | UnitKind::CreepNeutral
                )
        })
        .min_by_key(|u| u.pos.distance_squared(me.pos));
    let open_ground = Vec2::from_ints(me.pos.x.to_int(), me.pos.y.to_int() - 220);
    TargetProbe {
        me,
        enemy_hero,
        ally_hero,
        enemy_creep,
        tree_pos,
        allied_tower,
        open_ground,
    }
}

// ---------------------------------------------------------------------------
// Hero + Shop + Neutral Crafting Slice Runner (with Cast Drill & Item Drill!)
// ---------------------------------------------------------------------------

fn level_and_learn_slice(d: &mut MatchDriver<'_>, heroes: [HeroId; 10]) {
    d.submit_cheat(SlotId::of::<0>(), None, Cheat::StartGame);
    for s in 0..10u8 {
        let seat = SlotId::new(s).expect("slot fits");
        d.submit_cheat(
            seat,
            None,
            Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<99_999>(),
            },
        );
        d.submit_cheat(seat, None, Cheat::Levels { count: 24 });
        d.submit_cheat(
            seat,
            None,
            Cheat::Madstone {
                amount: dotaoss_proto::CheatMadstone::of::<200>(),
            },
        );
    }
    d.step_n(2);

    // Genuine opening movement out of fountain toward mid lane (zero disables/debuffs).
    let pre_pos: Vec<Option<Vec2>> = (0..10u8)
        .map(|s| {
            let side = d.side_record(MatchDriver::side_of(SlotId::new(s).expect("slot fits")));
            unit_of(&side.view, SlotId::new(s).expect("slot fits")).map(|u| u.pos)
        })
        .collect();
    for s in 0..10u8 {
        let seat = SlotId::new(s).expect("slot fits");
        let goal = Vec2::from_ints(9000, 9000);
        d.submit_order(
            seat,
            None,
            Order::Move {
                target: dotaoss_proto::NavTarget::Pos(goal),
            },
        );
    }
    d.step_n(12);
    for s in 0..10u8 {
        let side = d.side_record(MatchDriver::side_of(SlotId::new(s).expect("slot fits")));
        if let (Some(before), Some(after)) = (
            pre_pos[usize::from(s)],
            unit_of(&side.view, SlotId::new(s).expect("slot fits")),
        ) && after.pos != before
        {
            d.cov.heroes_moved.insert(heroes[usize::from(s)]);
        }
    }

    // Genuinely learn abilities, talents, and attribute bonuses through player orders.
    for _ in 0..30 {
        if d.stopped {
            break;
        }
        let rad = d.side_record(Side::Radiant);
        let dire = d.side_record(Side::Dire);
        let mut any = false;
        for s in 0..10u8 {
            let seat = SlotId::new(s).expect("slot fits");
            let v = if s < 5 { &rad.view } else { &dire.view };
            if let Some(u) = unit_of(v, seat) {
                for (i, ab) in u.abilities.iter().enumerate() {
                    if ab.learnable() == Some(true) {
                        let ord = Order::Learn {
                            slot: AbilitySlot::new(i as u8).expect("slot fits"),
                        };
                        if d.is_legal(seat, None, ord) {
                            d.submit_order(seat, None, ord);
                            any = true;
                        }
                    }
                }
            }
            if let Some(tv) = v.talents.iter().find(|t| t.slot == seat) {
                if let Some(may) = tv.may_learn {
                    for tid in 0..TalentSlot::COUNT {
                        let ts = TalentSlot::new(tid).expect("slot fits");
                        if may.has(ts) {
                            let ord = Order::LearnTalent { talent: ts };
                            if d.is_legal(seat, None, ord) {
                                d.submit_order(seat, None, ord);
                                any = true;
                                break;
                            }
                        }
                    }
                }
                if tv.may_learn_attribute_bonus == Some(true)
                    && d.is_legal(seat, None, Order::LearnAttributeBonus)
                {
                    d.submit_order(seat, None, Order::LearnAttributeBonus);
                    any = true;
                }
            }
        }
        d.step_one();
        if !any {
            break;
        }
    }
}

/// Activate a single active item held in `slot` on `seat` using calm mid-river targets
/// (river water for Polliwog Charm, enemy hero, allied hero, enemy creep, planted tree, tower).
fn activate_slot_in_drill(
    d: &mut MatchDriver<'_>,
    seat: SlotId,
    slot: ItemSlot,
    item: ItemId,
    tree_pos: &mut Vec2,
    allied_tower: Vec2,
) {
    let Some(def) = item_def(item) else {
        return;
    };
    if d.stopped || d.cov.items_used.contains(&item) || is_legacy_unbuyable(item) {
        return;
    }
    // Lower HP/MP slightly so heal/mana consumables always have room (Huskar has 0 max_mana).
    let pools = Cheat::SetPools {
        health: dotaoss_proto::CheatHealthPct::of::<75>(),
        mana: dotaoss_proto::CheatManaPct::of::<75>(),
    };
    if d.is_cheat_legal(seat, None, pools) {
        d.submit_cheat(seat, None, pools);
    } else {
        let hp_only = Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<75>(),
            mana: dotaoss_proto::CheatManaPct::of::<0>(),
        };
        if d.is_cheat_legal(seat, None, hp_only) {
            d.submit_cheat(seat, None, hp_only);
        }
    }
    d.step_one();

    let (candidates, risen) = {
        let side = d.side_record(MatchDriver::side_of(seat));
        let Some(me) = unit_of(&side.view, seat) else {
            return;
        };
        let probe = build_probe(&side.view, me, *tree_pos, allied_tower);
        let mut effects = me.effects.iter();
        let risen = effects.any(|e| e.id == EffectId::FOUNTAIN_INVULNERABLE);
        (item_target_candidates(def, &probe), risen)
    };
    // A carrier that fell in an earlier drill rose untouchable, by its own items too, until it takes
    // a command.
    let usable = |d: &MatchDriver<'_>, target| d.is_legal(seat, None, Order::Use { slot, target });
    if risen && !candidates.iter().any(|&target| usable(d, target)) {
        let stand_still = Order::Move {
            target: dotaoss_proto::NavTarget::None,
        };
        d.submit_order(seat, None, stand_still);
        d.step_one();
    }

    for target in candidates {
        if d.stopped || d.cov.items_used.contains(&item) {
            break;
        }
        let ord = Order::Use { slot, target };
        if !d.is_legal(seat, None, ord) {
            continue;
        }
        d.submit_order(seat, None, ord);
        if d.wait_until(8, |drv| drv.cov.items_used.contains(&item)) {
            break;
        }
        // A carrier that comes to face an enemy while it turns to its aim swings at it first, and
        // makes the use it was ordered once that swing is over.
        if d.swinging(seat)
            && d.wait_until(2 * rules::TICKS_PER_SECOND, |drv| {
                drv.cov.items_used.contains(&item)
            })
        {
            break;
        }
    }
    // Let short channels/banishes (Meteor Hammer, Starforge, Outworld Staff, Ogre Seal) settle.
    d.step_n(2);
    if !d.seat_alive(seat) {
        d.submit_cheat(seat, None, Cheat::Respawn);
        d.step_one();
    }
}

/// Exercise active Tier 1..=3 neutral artifacts in mid-river water with stationary enemy/ally/tree
/// before the next tier overwrites them (closes P1-2 for all 20 active neutral artifacts!).
fn drill_tier_neutral_actives(d: &mut MatchDriver<'_>, allied_rad_t1: Vec2, allied_dire_t1: Vec2) {
    let seats_with_active: Vec<(SlotId, ItemId)> = (0..10u8)
        .filter_map(|s| {
            let seat = SlotId::new(s).expect("slot fits");
            let side = d.side_record(MatchDriver::side_of(seat));
            let art = unit_of(&side.view, seat)?.neutral?.artifact?;
            let active = item_def(art).is_some_and(|def| def.aim.is_some());
            (active && !d.cov.items_used.contains(&art)).then_some((seat, art))
        })
        .collect();
    if seats_with_active.is_empty() {
        return;
    }

    let mut tree = d.plant_tree_near(SlotId::of::<0>(), Vec2::from_ints(8800, 8920));
    let mut creep_spawned = false;
    for (seat, art) in seats_with_active {
        if d.stopped || d.cov.items_used.contains(&art) {
            continue;
        }
        d.ensure_alive_all();
        let opp = if seat.index() < 5 {
            SlotId::of::<5>()
        } else {
            SlotId::of::<0>()
        };
        let ally = if seat.index() < 5 {
            SlotId::new((seat.index() + 1) % 5).expect("slot fits")
        } else {
            SlotId::new(5 + ((seat.index() - 5 + 1) % 5)).expect("slot fits")
        };
        // Mid river `(8800, 8800)` sits in river water so Polliwog Charm is legal!
        d.teleport_near(seat, Vec2::from_ints(8800, 8800));
        d.teleport_near(opp, Vec2::from_ints(8960, 8800));
        d.teleport_near(ally, Vec2::from_ints(8660, 8800));
        if !creep_spawned {
            d.submit_cheat(
                seat,
                None,
                Cheat::CreateCreeps {
                    enemy: true,
                    at: Vec2::from_ints(8800, 8640),
                },
            );
            creep_spawned = true;
        }
        d.step_one();
        let tower = if seat.index() < 5 {
            allied_rad_t1
        } else {
            allied_dire_t1
        };
        activate_slot_in_drill(d, seat, ItemSlot::NEUTRAL, art, &mut tree, tower);
        // Settle self-banish/channel (Outworld Staff, Trusty Shovel, Ogre Seal Totem) cleanly.
        d.step_n(28);
        d.ensure_alive_all();
    }
}

fn forage_three_foods_if_present(d: &mut MatchDriver<'_>, slice_idx: usize) {
    // Only need one slice (`heroes_01`) to run the multi-cycle Forager's Kit loop for all 3 foods.
    if slice_idx != 1 {
        return;
    }
    let foragers_kit = item_by_key("item_foragers_kit").expect("item_foragers_kit");
    let fseat = {
        let sv = d.spectator();
        sv.players.iter().find_map(|p| {
            let u = p.unit.and_then(|id| sv.units.iter().find(|u| u.id == id))?;
            u.neutral
                .is_some_and(|n| n.artifact == Some(foragers_kit))
                .then_some(p.slot)
        })
    };
    let Some(fseat) = fseat else {
        return;
    };
    let spot = d.teleport_near(fseat, Vec2::from_ints(7200, 7200));
    d.plant_tree_near(
        fseat,
        Vec2::from_ints(spot.x.to_int() + 90, spot.y.to_int()),
    );
    d.plant_tree_near(
        fseat,
        Vec2::from_ints(spot.x.to_int() - 90, spot.y.to_int()),
    );
    d.plant_tree_near(
        fseat,
        Vec2::from_ints(spot.x.to_int(), spot.y.to_int() + 90),
    );
    // The kit forages where its carrier stands: he must not walk back to whom he fought before.
    let stand_still = Order::Move {
        target: dotaoss_proto::NavTarget::None,
    };
    d.submit_order(fseat, None, stand_still);
    d.step_one();
    for cycle in 0..8 {
        if d.stopped {
            break;
        }
        if [
            ItemId::FORAGERS_HEALTH,
            ItemId::FORAGERS_STATS,
            ItemId::FORAGERS_MANA,
        ]
        .iter()
        .all(|id| d.cov.objective_and_gameplay_items.contains(id) && d.cov.items_used.contains(id))
        {
            break;
        }
        if cycle > 0 {
            d.step_n(155); // `tree_creation_interval` = 5s (150 ticks)
        }
        for _ in 0..3 {
            if d.stopped {
                break;
            }
            // Setup shortcut: reset Forager's Kit own cooldown between trees to keep slice short.
            d.submit_cheat(fseat, None, Cheat::Refresh);
            d.step_n(26);
            for food in [
                ItemId::FORAGERS_HEALTH,
                ItemId::FORAGERS_STATS,
                ItemId::FORAGERS_MANA,
            ] {
                if let Some(uid) = d.seat_unit_id(fseat)
                    && !d.use_held_item(fseat, food, Target::Unit(uid))
                {
                    let _ = d.use_held_item(fseat, food, Target::None);
                }
            }
            d.step_one();
        }
    }
    clear_bag_at_home(d, fseat);
}

/// Activates a freshly purchased active sold item while it sits cleanly in the hero's empty bag
/// (covers 88/89 sold active items directly; `item_tpscroll` is activated in `objectives_all`).
fn activate_freshly_bought_item(
    d: &mut MatchDriver<'_>,
    seat: SlotId,
    item_id: ItemId,
    tree_pos: &mut Vec2,
    rad_t1: Vec2,
    dire_t1: Vec2,
) {
    let Some(def) = item_def(item_id) else {
        return;
    };
    if d.stopped || def.aim.is_none() || d.cov.items_used.contains(&item_id) {
        return;
    }
    let slot = {
        let side = d.side_record(MatchDriver::side_of(seat));
        unit_of(&side.view, seat).and_then(|u| find_item_slot(u, item_id))
    };
    let Some(slot) = slot else {
        return;
    };

    d.ensure_alive_all();
    let is_rad = seat.index() < 5;
    let opp = if is_rad {
        SlotId::of::<5>()
    } else {
        SlotId::of::<0>()
    };
    let ally = if is_rad {
        SlotId::new((seat.index() + 1) % 5).expect("slot fits")
    } else {
        SlotId::new(5 + ((seat.index() - 5 + 1) % 5)).expect("slot fits")
    };
    let tower = if is_rad { rad_t1 } else { dire_t1 };

    // Position carrier, stationary enemy hero, and allied hero around mid river.
    // Park enemy at home for Blink items so melee auto-attacks cannot trigger 3s damage mute.
    d.submit_cheat(
        seat,
        None,
        Cheat::Dispel {
            target: Target::None,
            strong: true,
            buffs: false,
        },
    );
    let is_blink = matches!(def.effect, UseSpec::Blink { .. });
    let seat_pos = if is_blink {
        d.home_pos(seat)
    } else {
        Vec2::from_ints(8800, 8800)
    };
    d.teleport_near(seat, seat_pos);
    let opp_pos = if is_blink {
        d.home_pos(opp)
    } else {
        Vec2::from_ints(8940, 8800)
    };
    d.teleport_near(opp, opp_pos);
    d.teleport_near(ally, Vec2::from_ints(8660, 8800));
    d.submit_cheat(seat, None, Cheat::Refresh);
    d.step_one();

    // Charge-dependent items: genuine nearby enemy cast (Stick/Wand/Locket) or enemy death (Urn/Vessel/Distiller).
    if matches!(def.effect, UseSpec::Restore { .. } | UseSpec::HolyLocket(_)) {
        d.submit_cheat(opp, None, Cheat::Refresh);
        d.step_one();
        let opp_side = d.side_record(MatchDriver::side_of(opp));
        if let Some(ou) = unit_of(&opp_side.view, opp) {
            let probe = build_probe(
                &opp_side.view,
                ou,
                *tree_pos,
                if is_rad { dire_t1 } else { rad_t1 },
            );
            for (i, ab) in ou.abilities.iter().enumerate() {
                if !ab.passive
                    && dotaoss_core::unit_ability_visible(ou, i)
                    && ab.level.unwrap_or(0) > 0
                    && let Some(ord) = find_legal_cast_order(
                        d,
                        opp,
                        AbilitySlot::new(i as u8).expect("slot fits"),
                        ab.aim,
                        &probe,
                    )
                {
                    d.submit_order(opp, None, ord);
                    d.step_n(18);
                    break;
                }
            }
        }
    } else if matches!(def.effect, UseSpec::SoulRelease(_)) {
        d.submit_cheat(
            opp,
            None,
            Cheat::SetPools {
                health: dotaoss_proto::CheatHealthPct::of::<1>(),
                mana: dotaoss_proto::CheatManaPct::of::<0>(),
            },
        );
        d.step_one();
        let side = d.side_record(MatchDriver::side_of(seat));
        if let Some(oid) = side
            .view
            .units
            .iter()
            .find(|u| u.owner == Some(opp) && u.kind == UnitKind::Hero)
            .map(|u| u.id)
        {
            d.submit_order(
                seat,
                None,
                Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(oid),
                },
            );
            // Allow past lingering 90-tick fountain aura so slow melee carriers finish the kill.
            let _ = d.wait_until(120, |drv| !drv.seat_alive(opp));
        }
        d.submit_cheat(opp, None, Cheat::Respawn);
        d.step_one();
        d.teleport_near(opp, Vec2::from_ints(8940, 8800));
        d.step_one();
    } else if matches!(def.effect, UseSpec::Transmute | UseSpec::Dominate { .. }) {
        d.submit_cheat(
            seat,
            None,
            Cheat::CreateCreeps {
                enemy: true,
                at: Vec2::from_ints(8860, 8800),
            },
        );
        d.step_n(2);
    } else if def.aim == Some(Aim::Tree) || matches!(def.effect, UseSpec::FellTree) {
        *tree_pos = d.plant_tree_near(SlotId::of::<0>(), Vec2::from_ints(8800, 8920));
        d.step_one();
    }

    activate_slot_in_drill(d, seat, slot, item_id, tree_pos, tower);
    d.ensure_alive_all();
}

fn craft_neutrals_and_buy_shop(d: &mut MatchDriver<'_>, slice_idx: usize, spec: &HeroSliceSpec) {
    let map = map_of(DOTA_ID);
    let rad_t1 = map.radiant_towers[0].2;
    let dire_t1 = map.dire_towers[0].2;
    let stages: &[(u32, u8, usize)] = &[
        (0, 1, 0),
        (1000, 2, 0),
        (1805, 3, 0),
        (3005, 4, 0),
        (3905, 4, 1),
        (3910, 4, 2),
    ];

    for &(game_secs, tier, recraft_step) in stages {
        if d.stopped {
            break;
        }
        if game_secs > 0 {
            d.submit_cheat(
                SlotId::of::<0>(),
                None,
                Cheat::SetGameTime {
                    seconds: dotaoss_proto::CheatGameTime::new(game_secs)
                        .expect("game time within bounds"),
                },
            );
            d.step_one();
        }
        let rad = d.side_record(Side::Radiant);
        let dire = d.side_record(Side::Dire);
        for s in 0..10u8 {
            let seat = SlotId::new(s).expect("slot fits");
            let global_seat = slice_idx * 10 + usize::from(s);
            let v = if s < 5 { &rad.view } else { &dire.view };
            let Some(player) = player_of(v, seat) else {
                continue;
            };
            let Some(offer) = player.neutral_offer() else {
                continue;
            };
            if offer.offer_tier != Some(tier)
                || offer.artifacts.is_empty()
                || offer.enchantments.is_empty()
            {
                continue;
            }
            let primary = unit_of(v, seat).and_then(|u| u.primary);
            let (art_i, ench_i) = choose_neutral_offer_indices(
                global_seat,
                tier,
                recraft_step,
                primary,
                &offer.artifacts,
                &offer.enchantments,
            );
            let ord = Order::CraftNeutral {
                artifact: dotaoss_proto::ArtifactIndex::new(art_i).expect("artifact index < 8"),
                enchantment: dotaoss_proto::EnchantmentIndex::new(ench_i)
                    .expect("enchantment index < 8"),
            };
            if d.is_legal(seat, None, ord) {
                d.submit_order(seat, None, ord);
            }
        }
        d.step_one();

        if tier == 1 {
            forage_three_foods_if_present(d, slice_idx);
        }
        if tier < 4 {
            drill_tier_neutral_actives(d, rad_t1, dire_t1);
        }

        // At Tier 2 (clock = 1000s, ALL stocked items unlocked): genuinely buy assigned items
        // into a clean bag and activate each active sold item immediately before moving on!
        if tier == 2 {
            let mut tree = d.plant_tree_near(SlotId::of::<0>(), Vec2::from_ints(8800, 8920));
            for s in 0..10u8 {
                let seat = SlotId::new(s).expect("slot fits");
                for &recipe_id in &spec.recipe_per_seat[usize::from(s)] {
                    buy_item_genuinely(d, seat, recipe_id, 0);
                    clear_bag_at_home(d, seat);
                }
            }
            for s in 0..10u8 {
                let seat = SlotId::new(s).expect("slot fits");
                let items = &spec.non_recipe_per_seat[usize::from(s)];
                for (pos, &item_id) in items.iter().enumerate() {
                    clear_bag_at_home(d, seat);
                    buy_item_genuinely(d, seat, item_id, 0);
                    activate_freshly_bought_item(d, seat, item_id, &mut tree, rad_t1, dire_t1);
                    if pos + 1 < items.len() {
                        clear_bag_at_home(d, seat);
                    }
                }
            }
        }
    }
}

/// P1-1: Bounded pre-brawl cast drill guaranteeing EVERY hero (`128/128`) emits a genuine
/// `EventKind::AbilityCast` without enemy disables/taunts cancelling long cast points.
/// Also naturally charges Magic Stick / Magic Wand / Holy Locket via nearby enemy casts!
fn run_cast_drill(d: &mut MatchDriver<'_>, heroes: [HeroId; 10]) {
    let map = map_of(DOTA_ID);
    let rad_t1 = map.radiant_towers[0].2;
    let dire_t1 = map.dire_towers[0].2;
    let tree = d.plant_tree_near(SlotId::of::<0>(), Vec2::from_ints(8780, 8920));

    for side_idx in 0..2u8 {
        if d.stopped {
            break;
        }
        let casters: [SlotId; 5] = if side_idx == 0 {
            [
                SlotId::of::<0>(),
                SlotId::of::<1>(),
                SlotId::of::<2>(),
                SlotId::of::<3>(),
                SlotId::of::<4>(),
            ]
        } else {
            [
                SlotId::of::<5>(),
                SlotId::of::<6>(),
                SlotId::of::<7>(),
                SlotId::of::<8>(),
                SlotId::of::<9>(),
            ]
        };
        let target_seat = if side_idx == 0 {
            SlotId::of::<5>()
        } else {
            SlotId::of::<0>()
        };
        let opp_seats: [SlotId; 5] = if side_idx == 0 {
            [
                SlotId::of::<5>(),
                SlotId::of::<6>(),
                SlotId::of::<7>(),
                SlotId::of::<8>(),
                SlotId::of::<9>(),
            ]
        } else {
            [
                SlotId::of::<0>(),
                SlotId::of::<1>(),
                SlotId::of::<2>(),
                SlotId::of::<3>(),
                SlotId::of::<4>(),
            ]
        };

        // Respawn any dead seat & park opposing team stationary within Stick/Wand charge range (800u)
        // with the primary target invulnerable so casts never get interrupted or run out of target!
        d.ensure_alive_all();
        for (i, &c) in casters.iter().enumerate() {
            d.teleport_near(c, Vec2::from_ints(8620, 8620 + (i as i32) * 80));
            d.submit_cheat(c, None, Cheat::Refresh);
        }
        for (i, &o) in opp_seats.iter().enumerate() {
            let at = if o == target_seat {
                Vec2::from_ints(8900, 8780)
            } else {
                Vec2::from_ints(9220, 8620 + (i as i32) * 80)
            };
            d.teleport_near(o, at);
            d.submit_cheat(o, None, Cheat::Invulnerable { on: true });
        }
        d.submit_cheat(
            casters[0],
            None,
            Cheat::CreateCreeps {
                enemy: true,
                at: Vec2::from_ints(8820, 8640),
            },
        );
        d.step_n(2);

        let tower = if side_idx == 0 { rad_t1 } else { dire_t1 };
        let mut cursor = [0usize; 5];
        for round in 0..8 {
            if d.stopped
                || casters
                    .iter()
                    .all(|c| d.cov.heroes_cast.contains(&heroes[usize::from(c.index())]))
            {
                break;
            }
            if round == 4 {
                d.ensure_alive_all();
                // Relocate any remaining uncast heroes + target away from lingering AoE zones
                // (e.g. an ally's Chronosphere or Arena at mid river). Creeps come along: the
                // target is invulnerable, and some heroes have nothing to cast but at an enemy.
                d.teleport_near(target_seat, Vec2::from_ints(7840, 7600));
                d.submit_cheat(
                    casters[0],
                    None,
                    Cheat::CreateCreeps {
                        enemy: true,
                        at: Vec2::from_ints(7780, 7640),
                    },
                );
                for (ci, &seat) in casters.iter().enumerate() {
                    if !d
                        .cov
                        .heroes_cast
                        .contains(&heroes[usize::from(seat.index())])
                    {
                        d.submit_cheat(
                            seat,
                            None,
                            Cheat::Dispel {
                                target: Target::None,
                                strong: true,
                                buffs: false,
                            },
                        );
                        d.submit_cheat(seat, None, Cheat::Refresh);
                        d.teleport_near(seat, Vec2::from_ints(7620, 7520 + (ci as i32) * 70));
                    }
                }
                d.step_n(2);
            }
            let side_rec = d.side_record(if side_idx == 0 {
                Side::Radiant
            } else {
                Side::Dire
            });
            for (ci, &seat) in casters.iter().enumerate() {
                if d.cov
                    .heroes_cast
                    .contains(&heroes[usize::from(seat.index())])
                {
                    continue;
                }
                let Some(me) = unit_of(&side_rec.view, seat) else {
                    continue;
                };
                if me.action.is_some_and(|a| {
                    matches!(a.phase, ActionPhase::CastPoint | ActionPhase::Channel)
                }) {
                    continue;
                }
                let probe = build_probe(&side_rec.view, me, tree, tower);
                let count = me.abilities.len();
                for offset in 0..count {
                    let ab_idx = (cursor[ci] + offset) % count;
                    let ab = &me.abilities[ab_idx];
                    if ab.passive
                        || !dotaoss_core::unit_ability_visible(me, ab_idx)
                        || ab.level.unwrap_or(0) == 0
                        || ab.cooldown_left().count() > 0
                    {
                        continue;
                    }
                    if let Some(ord) = find_legal_cast_order(
                        d,
                        seat,
                        AbilitySlot::new(ab_idx as u8).expect("slot fits"),
                        ab.aim,
                        &probe,
                    ) {
                        d.submit_order(seat, None, ord);
                        cursor[ci] = (ab_idx + 1) % count;
                        break;
                    }
                }
            }
            // Wait up to 22 ticks for long cast points (e.g. Jakiro, Leshrac, Warlock) to land!
            d.wait_until(22, |drv| {
                casters.iter().all(|c| {
                    drv.cov
                        .heroes_cast
                        .contains(&heroes[usize::from(c.index())])
                })
            });
        }

        for &o in &opp_seats {
            d.submit_cheat(o, None, Cheat::Invulnerable { on: false });
        }
        d.step_n(2);
    }

    if !d.stopped {
        for &h in &heroes {
            let key = hero_def(h).expect("hero").key;
            assert!(
                d.cov.heroes_cast.contains(&h),
                "pin {}: hero {key} must emit EventKind::AbilityCast during cast drill",
                d.name
            );
        }
    }
}

/// P1-2: Activates remaining Tier 4 neutral artifacts, Witch Doctor's Gris-Gris, and
/// Winter Wyvern's Eldwurm's Edda (credited strictly upon observing `EffectId::ELDWURMS_EDDA`).
fn run_active_item_drill(d: &mut MatchDriver<'_>) {
    let map = map_of(DOTA_ID);
    let rad_t1 = map.radiant_towers[0].2;
    let dire_t1 = map.dire_towers[0].2;
    let mut tree = d.plant_tree_near(SlotId::of::<0>(), Vec2::from_ints(8800, 8920));
    d.step_n(20);
    d.ensure_alive_all();

    for s in 0..10u8 {
        if d.stopped {
            break;
        }
        let seat = SlotId::new(s).expect("slot fits");
        let (neutral_art, gris_slot, has_edda) = {
            let side = d.side_record(MatchDriver::side_of(seat));
            match unit_of(&side.view, seat) {
                Some(u) => {
                    let neut = u.neutral.and_then(|n| n.artifact);
                    let gris = find_item_slot(u, ItemId::GRISGRIS);
                    let edda = neut == Some(ItemId::ELDWURMS_EDDA)
                        || find_item_slot(u, ItemId::ELDWURMS_EDDA).is_some();
                    (neut, gris, edda)
                }
                None => (None, None, false),
            }
        };
        let need_neut = neutral_art.filter(|&art| {
            item_def(art).is_some_and(|def| def.aim.is_some()) && !d.cov.items_used.contains(&art)
        });
        let need_gris = gris_slot.filter(|_| !d.cov.items_used.contains(&ItemId::GRISGRIS));
        let need_edda = has_edda && !d.cov.items_used.contains(&ItemId::ELDWURMS_EDDA);
        if need_neut.is_none() && need_gris.is_none() && !need_edda {
            continue;
        }

        d.ensure_alive_all();
        let is_rad = s < 5;
        let opp = if is_rad {
            SlotId::of::<5>()
        } else {
            SlotId::of::<0>()
        };
        let ally = if is_rad {
            SlotId::new((s + 1) % 5).expect("slot fits")
        } else {
            SlotId::new(5 + ((s - 5 + 1) % 5)).expect("slot fits")
        };
        d.teleport_near(seat, Vec2::from_ints(8800, 8800));
        d.teleport_near(opp, Vec2::from_ints(8940, 8800));
        d.teleport_near(ally, Vec2::from_ints(8660, 8800));
        d.submit_cheat(seat, None, Cheat::Refresh);
        d.step_one();

        let tower = if is_rad { rad_t1 } else { dire_t1 };
        if need_edda {
            let ord = Order::ConsumeEdda {
                slot: AbilitySlot::of::<0>(),
            };
            if d.is_legal(seat, None, ord) {
                d.submit_order(seat, None, ord);
                let _ = d.wait_until(5, |drv| drv.cov.items_used.contains(&ItemId::ELDWURMS_EDDA));
            }
        }
        if let Some(art) = need_neut {
            activate_slot_in_drill(d, seat, ItemSlot::NEUTRAL, art, &mut tree, tower);
        }
        if let Some(gslot) = need_gris {
            activate_slot_in_drill(d, seat, gslot, ItemId::GRISGRIS, &mut tree, tower);
        }
    }
}

fn run_movement_and_skirmish(d: &mut MatchDriver<'_>, heroes: [HeroId; 10]) {
    let rad_spots = [
        Vec2::from_ints(8720, 8720),
        Vec2::from_ints(8800, 8700),
        Vec2::from_ints(8880, 8780),
        Vec2::from_ints(8740, 8840),
        Vec2::from_ints(8820, 8880),
    ];
    let dire_spots = [
        Vec2::from_ints(8960, 8960),
        Vec2::from_ints(9020, 8880),
        Vec2::from_ints(8900, 9020),
        Vec2::from_ints(9060, 8980),
        Vec2::from_ints(8980, 9060),
    ];
    d.step_n(30);
    d.ensure_alive_all();
    d.wait_until(60, |drv| {
        (0..10u8).all(|s| {
            let slot = SlotId::new(s).expect("slot fits");
            !drv.seat_alive(slot)
                || drv.is_cheat_legal(slot, None, Cheat::Teleport { at: rad_spots[0] })
        })
    });
    d.ensure_alive_all();

    for s in 0..10u8 {
        let seat = SlotId::new(s).expect("slot fits");
        let at = if s < 5 {
            rad_spots[usize::from(s)]
        } else {
            dire_spots[usize::from(s - 5)]
        };
        d.submit_cheat(
            seat,
            None,
            Cheat::Dispel {
                target: Target::None,
                strong: true,
                buffs: false,
            },
        );
        d.teleport_near(seat, at);
        d.submit_cheat(seat, None, Cheat::Refresh);
    }
    d.step_n(2);

    // Brief 5v5 combat exchange exercising real attacks & teamfight interactions.
    for _round in 0..4 {
        if d.stopped {
            break;
        }
        let rad = d.side_record(Side::Radiant);
        let dire = d.side_record(Side::Dire);
        for s in 0..10u8 {
            let seat = SlotId::new(s).expect("slot fits");
            let v = if s < 5 { &rad.view } else { &dire.view };
            let Some(me) = unit_of(v, seat) else {
                continue;
            };
            if me.action.is_some() {
                continue;
            }
            if let Some(enemy) = v
                .units
                .iter()
                .filter(|u| u.kind == UnitKind::Hero && u.team != me.team)
                .min_by_key(|u| u.pos.distance_squared(me.pos))
            {
                let atk = Order::Attack {
                    target: dotaoss_proto::AttackTarget::Unit(enemy.id),
                };
                if d.is_legal(seat, None, atk) {
                    d.submit_order(seat, None, atk);
                }
            }
        }
        d.step_n(12);
    }

    if !d.stopped {
        for &h in &heroes {
            let key = hero_def(h).expect("hero").key;
            assert!(
                d.cov.heroes_spawned.contains(&h),
                "pin {}: {key} must spawn",
                d.name
            );
            assert!(
                d.cov.heroes_moved.contains(&h),
                "pin {}: {key} must move",
                d.name
            );
            assert!(
                d.cov.heroes_cast.contains(&h),
                "pin {}: {key} must cast",
                d.name
            );
            assert!(
                d.cov.heroes_acted.contains(&h),
                "pin {}: {key} must act",
                d.name
            );
        }
    }
}

fn run_hero_slice(slice_idx: usize, spec: &HeroSliceSpec, opts: RunOptions<'_>) -> PinRunOutcome {
    let mut d = MatchDriver::new(
        &spec.name,
        spec.seed,
        HERO_SLICE_MAX_TICKS,
        spec.heroes,
        opts,
    );
    level_and_learn_slice(&mut d, spec.heroes);
    run_cast_drill(&mut d, spec.heroes);
    craft_neutrals_and_buy_shop(&mut d, slice_idx, spec);
    run_active_item_drill(&mut d);
    run_movement_and_skirmish(&mut d, spec.heroes);
    d.finish()
}

// ---------------------------------------------------------------------------
// Table-Driven Map Objectives Pin (`objectives_all`, 28/28 objectives, <=70L steps)
// ---------------------------------------------------------------------------

struct ObjectivesCtx<'a> {
    d: MatchDriver<'a>,
    r0: SlotId,
    r1: SlotId,
    r2: SlotId,
    r3: SlotId,
    r4: SlotId,
    d0: SlotId,
    d1: SlotId,
    camp_a_pos: Vec2,
    camp_b_pos: Vec2,
}

impl<'a> ObjectivesCtx<'a> {
    fn kill_target(
        &mut self,
        attackers: &[SlotId],
        kind: UnitKind,
        team_filter: Option<Team>,
        near: Vec2,
        radius: i32,
        max_ticks: u32,
    ) -> bool {
        let is_boss = matches!(kind, UnitKind::Roshan | UnitKind::Tormentor);
        let match_u = |u: &UnitView| {
            u.kind == kind
                && team_filter.is_none_or(|t| u.team == t)
                && (is_boss || u.pos.within(near, Fixed::from_int(radius)))
        };
        let mut saw = false;
        let mut repath = 0u32;
        self.d.wait_until(max_ticks, |drv| {
            let live_pos = drv
                .spectator()
                .units
                .iter()
                .find(|u| match_u(u))
                .map(|u| u.pos);
            let Some(tpos) = live_pos else {
                return saw;
            };
            saw = true;
            if repath.is_multiple_of(12) {
                let side = drv.side_record(Side::Radiant);
                let target_id = side.view.units.iter().find(|u| match_u(u)).map(|u| u.id);
                for &seat in attackers {
                    if let Some(tid) = target_id {
                        let atk = Order::Attack {
                            target: dotaoss_proto::AttackTarget::Unit(tid),
                        };
                        if drv.is_legal(seat, None, atk) {
                            drv.submit_order(seat, None, atk);
                            continue;
                        }
                    }
                    drv.submit_order(
                        seat,
                        None,
                        Order::Move {
                            target: dotaoss_proto::NavTarget::Pos(tpos),
                        },
                    );
                }
            }
            repath += 1;
            false
        })
    }

    fn pick_up_loot(&mut self, seat: SlotId, item: ItemId) -> bool {
        let pos = {
            let sv = self.d.spectator();
            sv.loot.iter().find(|l| l.item == item).map(|l| l.pos)
        };
        let Some(loot_pos) = pos else {
            return false;
        };
        for attempt in 0..4 {
            if attempt > 0 {
                self.d.submit_cheat(
                    seat,
                    None,
                    Cheat::Dispel {
                        target: Target::None,
                        strong: true,
                        buffs: false,
                    },
                );
            }
            self.d.teleport_near(seat, loot_pos);
            self.d.step_one();
            let side = self.d.side_record(MatchDriver::side_of(seat));
            let lid = side.view.loot.iter().find(|l| l.item == item).map(|l| l.id);
            if let Some(id) = lid {
                self.d.submit_order(
                    seat,
                    None,
                    Order::Take {
                        target: dotaoss_proto::TakeTarget(id),
                    },
                );
            }
            if self.d.wait_until(30, |drv| {
                let s = drv.side_record(MatchDriver::side_of(seat));
                unit_of(&s.view, seat).is_some_and(|u| find_item_slot(u, item).is_some())
            }) {
                return true;
            }
        }
        false
    }

    fn count_neutrals_near(&mut self, pos: Vec2, radius: i32) -> usize {
        self.d
            .spectator()
            .units
            .iter()
            .filter(|u| {
                u.kind == UnitKind::CreepNeutral && u.pos.within(pos, Fixed::from_int(radius))
            })
            .count()
    }

    fn kill_boss_at_time(&mut self, seconds: Option<u32>, kind: UnitKind) {
        if let Some(sec) = seconds {
            self.d.submit_cheat(
                self.r0,
                None,
                Cheat::SetGameTime {
                    seconds: dotaoss_proto::CheatGameTime::new(sec)
                        .expect("boss game time within bounds"),
                },
            );
        }
        self.d.submit_cheat(self.r1, None, Cheat::Respawn);
        self.d.submit_cheat(self.r2, None, Cheat::Respawn);
        self.d.step_n(5);
        let pos = self
            .d
            .spectator()
            .units
            .iter()
            .find(|u| u.kind == kind)
            .unwrap_or_else(|| panic!("{kind:?} must be spawned"))
            .pos;
        for s in [self.r1, self.r2] {
            self.d.teleport_near(s, pos);
            self.d.submit_cheat(s, None, Cheat::Refresh);
        }
        self.d.step_one();
        assert!(self.kill_target(&[self.r1, self.r2], kind, None, pos, 1400, 900));
    }

    fn pluck_lotus(&mut self, carrier: SlotId, grow_sec: u32) -> bool {
        let pool_pos = DOTA_LOTUS_POOLS[0];
        self.d.submit_cheat(
            self.r0,
            None,
            Cheat::SetGameTime {
                seconds: dotaoss_proto::CheatGameTime::new(grow_sec - 1)
                    .expect("lotus grow time within bounds"),
            },
        );
        self.d.teleport_near(carrier, pool_pos);
        self.d.step_n(35);
        self.d
            .wait_for_event(90, |e| matches!(e, EventKind::LotusPlucked { .. }))
    }
}

fn obj_lane_creep_wave(ctx: &mut ObjectivesCtx<'_>) {
    let is_lane = |k: UnitKind| {
        matches!(
            k,
            UnitKind::CreepMelee
                | UnitKind::CreepRanged
                | UnitKind::CreepFlagbearer
                | UnitKind::CreepSiege
        )
    };
    let sv = ctx.d.spectator();
    let rad = sv
        .units
        .iter()
        .filter(|u| is_lane(u.kind) && u.team == Team::Radiant)
        .count();
    let dire = sv
        .units
        .iter()
        .filter(|u| is_lane(u.kind) && u.team == Team::Dire)
        .count();
    assert!(
        rad > 0 && dire > 0,
        "lane creeps must spawn at horn (rad={rad}, dire={dire})"
    );
}

fn obj_rune_bounty(ctx: &mut ObjectivesCtx<'_>) {
    let rpos = ctx
        .d
        .spectator()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Bounty)
        .expect("0:00 bounty rune")
        .pos;
    ctx.d.teleport_near(ctx.r0, rpos);
    ctx.d.step_one();
    let side = ctx.d.side_record(Side::Radiant);
    let rid = side
        .view
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Bounty && r.pos == rpos)
        .expect("radiant sees bounty")
        .id;
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Take {
            target: dotaoss_proto::TakeTarget(rid),
        },
    );
    assert!(
        ctx.d.wait_for_event(30, |e| matches!(
            e,
            EventKind::RuneActivated { kind: RuneKind::Bounty, gold: Some(g), .. } if *g > 0
        )),
        "opening Bounty Rune must grant gold"
    );
}

fn obj_glyph(ctx: &mut ObjectivesCtx<'_>) {
    ctx.d.submit_cheat(ctx.r0, None, Cheat::Refresh);
    ctx.d.step_one();
    ctx.d
        .submit_seat_order(ctx.r0, dotaoss_proto::SeatOrder::Glyph);
    ctx.d.step_n(2);
    let sv = ctx.d.spectator();
    let active = sv
        .glyphs
        .iter()
        .any(|g| g.team == Team::Radiant && g.active_for.count() > 0);
    let fortified = sv.units.iter().any(|u| {
        u.kind == UnitKind::Tower
            && u.team == Team::Radiant
            && u.effects.iter().any(|e| e.id == EffectId::FORTIFIED)
    });
    assert!(
        active && fortified,
        "Glyph must activate and fortify Radiant buildings"
    );
}

fn obj_scan(ctx: &mut ObjectivesCtx<'_>) {
    let spot = Vec2::from_ints(9200, 9200);
    ctx.d.teleport_near(ctx.d0, spot);
    ctx.d.submit_seat_order(
        ctx.r0,
        dotaoss_proto::SeatOrder::Scan {
            at: dotaoss_proto::MapPos::clamped(spot),
        },
    );
    let found = ctx.d.wait_until(40, |drv| {
        drv.spectator()
            .scans
            .iter()
            .any(|s| s.team == Team::Radiant && s.radars.iter().any(|r| r.found))
    });
    assert!(found, "Radiant Scan must detect Dire hero");
}

fn obj_shared_tango(ctx: &mut ObjectivesCtx<'_>) {
    clear_bag_at_home(&mut ctx.d, ctx.r0);
    clear_bag_at_home(&mut ctx.d, ctx.r3);
    let base = ctx.d.home_pos(ctx.r0);
    ctx.d.teleport_near(ctx.r0, base);
    ctx.d.teleport_near(
        ctx.r3,
        Vec2::from_ints(base.x.to_int() + 100, base.y.to_int()),
    );
    ctx.d.step_one();
    buy_item_genuinely(&mut ctx.d, ctx.r0, ItemId::TANGO, 0);
    let r3_id = ctx.d.seat_unit_id(ctx.r3).expect("r3 id");
    assert!(
        ctx.d
            .use_held_item(ctx.r0, ItemId::TANGO, Target::Unit(r3_id))
    );
    ctx.d.step_n(5);

    let tree = ctx.d.plant_tree_near(ctx.r3, Vec2::from_ints(7200, 7200));
    ctx.d.teleport_near(
        ctx.r3,
        Vec2::from_ints(tree.x.to_int() - 80, tree.y.to_int()),
    );
    ctx.d.step_one();
    assert!(
        ctx.d
            .use_held_item(ctx.r3, ItemId::TANGO_SHARED, Target::Pos(tree))
    );
    assert!(
        ctx.d
            .wait_for_event(25, |e| matches!(e, EventKind::TreeFelled { .. })),
        "shared Tango must fell tree"
    );
}

fn obj_stash_and_backpack(ctx: &mut ObjectivesCtx<'_>) {
    clear_bag_at_home(&mut ctx.d, ctx.r0);
    buy_item_genuinely(&mut ctx.d, ctx.r0, ItemId::IRON_BRANCH, 0);
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Swap {
            from: ItemSlot::of::<0>(),
            to: ItemSlot::of::<6>(),
        },
    );
    ctx.d.step_one();
    {
        let side = ctx.d.side_record(Side::Radiant);
        assert!(
            unit_of(&side.view, ctx.r0)
                .and_then(|u| u.items.get(6).and_then(|s| s.as_ref()))
                .is_some_and(|i| i.id == ItemId::IRON_BRANCH),
            "item moved to backpack slot 6"
        );
    }
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Swap {
            from: ItemSlot::of::<6>(),
            to: ItemSlot::of::<9>(),
        },
    );
    ctx.d.step_one();
    {
        let side = ctx.d.side_record(Side::Radiant);
        let in_stash = player_of(&side.view, ctx.r0)
            .and_then(|p| p.stash())
            .and_then(|st| st.first())
            .and_then(|s| s.as_ref())
            .is_some_and(|i| i.id == ItemId::IRON_BRANCH);
        assert!(in_stash, "item moved to stash slot 9");
    }
    // P2-1: Assert EjectFromStash actually empties stash AND drops branch on ground loot!
    ctx.d.submit_seat_order(
        ctx.r0,
        dotaoss_proto::SeatOrder::EjectFromStash {
            slot: dotaoss_proto::StashSlot::of::<9>(),
        },
    );
    ctx.d.step_n(2);
    let side = ctx.d.side_record(Side::Radiant);
    let stash_empty = player_of(&side.view, ctx.r0)
        .and_then(|p| p.stash())
        .and_then(|st| st.first())
        .is_some_and(Option::is_none);
    let on_ground = ctx
        .d
        .spectator()
        .loot
        .iter()
        .any(|l| l.item == ItemId::IRON_BRANCH);
    assert!(
        stash_empty && on_ground,
        "EjectFromStash must empty stash and drop loot on ground"
    );
}

fn obj_disassemble_and_lock(ctx: &mut ObjectivesCtx<'_>) {
    let arcane = item_by_key("item_arcane_boots").expect("arcane_boots");
    buy_item_genuinely(&mut ctx.d, ctx.r0, arcane, 0);
    let home = ctx.d.home_pos(ctx.r0);
    ctx.d.teleport_near(ctx.r0, home);
    ctx.d.step_one();
    let ab_slot = {
        let side = ctx.d.side_record(Side::Radiant);
        find_item_slot(unit_of(&side.view, ctx.r0).expect("r0"), arcane).expect("arcane")
    };
    ctx.d
        .submit_order(ctx.r0, None, Order::Disassemble { slot: ab_slot });
    ctx.d.step_one();
    let (boots_slot, locked_before) = {
        let side = ctx.d.side_record(Side::Radiant);
        let u = unit_of(&side.view, ctx.r0).expect("r0");
        assert!(
            find_item_slot(u, arcane).is_none(),
            "Arcane Boots disassembled"
        );
        let bs = find_item_slot(u, ItemId::BOOTS).expect("disassembled boots");
        (
            bs,
            u.items[usize::from(bs.index())]
                .as_ref()
                .and_then(|i| i.locked()),
        )
    };
    assert_eq!(
        locked_before,
        Some(true),
        "disassembled component must start combine-locked"
    );
    // P2-1: Assert SetCombineLock actually transitions locked: Some(true) -> Some(false)!
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::SetCombineLock {
            slot: boots_slot,
            locked: false,
        },
    );
    ctx.d.step_one();
    let locked_after = {
        let side = ctx.d.side_record(Side::Radiant);
        unit_of(&side.view, ctx.r0)
            .and_then(|u| u.items[usize::from(boots_slot.index())].as_ref())
            .and_then(|i| i.locked())
    };
    assert_eq!(
        locked_after,
        Some(false),
        "SetCombineLock must unlock disassembled component"
    );
    clear_bag_at_home(&mut ctx.d, ctx.r0);
}

fn dispatch_courier_deliver(d: &mut MatchDriver<'_>, seat: SlotId) {
    let side = d.side_record(MatchDriver::side_of(seat));
    let courier = side
        .view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Courier && u.owner == Some(seat))
        .expect("seat courier");
    let cid = courier.id;
    let take_slot = courier
        .abilities
        .iter()
        .position(|a| a.id == AbilityId::TAKE_STASH);
    let deliver_slot = courier
        .abilities
        .iter()
        .position(|a| {
            a.id == AbilityId::COURIER_TAKE_STASH_AND_TRANSFER || a.id == AbilityId::DELIVER
        })
        .expect("courier deliver ability");
    if let Some(ts) = take_slot {
        d.submit_order(
            seat,
            Some(cid),
            Order::Cast {
                slot: AbilitySlot::new(ts as u8).expect("slot fits"),
                target: Target::None,
            },
        );
        d.step_n(2);
    }
    d.submit_order(
        seat,
        Some(cid),
        Order::Cast {
            slot: AbilitySlot::new(deliver_slot as u8).expect("slot fits"),
            target: Target::None,
        },
    );
}

fn obj_courier_delivery(ctx: &mut ObjectivesCtx<'_>) {
    ctx.d.teleport_near(ctx.r0, Vec2::from_ints(5500, 5500));
    ctx.d.step_one();
    let circlet = item_by_key("item_circlet").expect("circlet");
    ctx.d
        .submit_order(ctx.r0, None, Order::Buy { item: circlet });
    ctx.d.step_one();
    let side = ctx.d.side_record(Side::Radiant);
    let stashed = player_of(&side.view, ctx.r0)
        .and_then(|p| p.stash())
        .is_some_and(|st| st.iter().flatten().any(|i| i.id == circlet));
    assert!(stashed, "away-from-base purchase must land in stash");
    dispatch_courier_deliver(&mut ctx.d, ctx.r0);
    let delivered = ctx.d.wait_until(450, |drv| {
        let s = drv.side_record(Side::Radiant);
        unit_of(&s.view, ctx.r0).is_some_and(|u| find_item_slot(u, circlet).is_some())
    });
    assert!(delivered, "courier must deliver stashed item to hero");
}

fn obj_courier_secret_shop(ctx: &mut ObjectivesCtx<'_>) {
    let (cid, sec_slot) = {
        let side = ctx.d.side_record(Side::Radiant);
        let c = side
            .view
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Courier && u.owner == Some(ctx.r0))
            .expect("r0 courier");
        let slot = c
            .abilities
            .iter()
            .position(|a| a.id == AbilityId::COURIER_GO_TO_SECRET_SHOP)
            .expect("GoToSecretShop");
        (c.id, slot)
    };
    ctx.d.submit_order(
        ctx.r0,
        Some(cid),
        Order::Cast {
            slot: AbilitySlot::new(sec_slot as u8).expect("slot fits"),
            target: Target::None,
        },
    );
    let ring = item_by_key("item_ring_of_health").expect("item_ring_of_health");
    let reached = ctx.d.wait_until(650, |drv| {
        drv.is_legal(ctx.r0, None, Order::Buy { item: ring })
    });
    assert!(
        reached,
        "courier must reach Secret Shop so secret-shop Buy is legal"
    );

    // P2-1: Assert ItemBought fires, item lands on courier, courier delivers, AND hero receives it!
    ctx.d.submit_order(ctx.r0, None, Order::Buy { item: ring });
    let bought_ev = ctx.d.wait_for_event(
        5,
        |e| matches!(e, EventKind::ItemBought { slot, item } if *slot == ctx.r0 && *item == ring),
    );
    assert!(
        bought_ev,
        "ItemBought must fire for courier secret-shop purchase"
    );
    let on_courier = {
        let side = ctx.d.side_record(Side::Radiant);
        side.view
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Courier && u.owner == Some(ctx.r0))
            .is_some_and(|c| find_item_slot(c, ring).is_some())
    };
    assert!(
        on_courier,
        "secret-shop purchase must land in courier inventory"
    );
    dispatch_courier_deliver(&mut ctx.d, ctx.r0);
    let delivered = ctx.d.wait_until(650, |drv| {
        let s = drv.side_record(Side::Radiant);
        unit_of(&s.view, ctx.r0).is_some_and(|u| find_item_slot(u, ring).is_some())
    });
    assert!(delivered, "courier must deliver secret-shop item to hero");
    clear_bag_at_home(&mut ctx.d, ctx.r0);
}

fn obj_smoke_activate_and_break(ctx: &mut ObjectivesCtx<'_>) {
    buy_item_genuinely(&mut ctx.d, ctx.r0, ItemId::SMOKE_OF_DECEIT, 0);
    ctx.d.teleport_near(ctx.r0, Vec2::from_ints(6500, 6500));
    ctx.d.teleport_near(ctx.d0, Vec2::from_ints(10200, 10200));
    ctx.d.step_one();
    assert!(
        ctx.d
            .use_held_item(ctx.r0, ItemId::SMOKE_OF_DECEIT, Target::None)
    );
    ctx.d.step_n(2);
    assert!(
        unit_of(ctx.d.spectator(), ctx.r0)
            .is_some_and(|u| u.effects.iter().any(|e| e.id == EffectId::RUNE_DISGUISE)),
        "Smoke of Deceit must apply smoke buff"
    );
    ctx.d.teleport_near(ctx.r0, Vec2::from_ints(9700, 10200));
    let broke = ctx.d.wait_until(20, |drv| {
        unit_of(drv.spectator(), ctx.r0)
            .is_some_and(|u| !u.effects.iter().any(|e| e.id == EffectId::RUNE_DISGUISE))
    });
    assert!(broke, "Smoke of Deceit must break on enemy proximity");
}

fn obj_wards_reveal_deward(ctx: &mut ObjectivesCtx<'_>) {
    let ward_spot = Vec2::from_ints(8600, 9200);
    buy_item_genuinely(&mut ctx.d, ctx.d0, ItemId::OBSERVER_WARD, 0);
    ctx.d.teleport_near(ctx.d0, Vec2::from_ints(8650, 9200));
    ctx.d.step_one();
    assert!(
        ctx.d
            .use_held_item(ctx.d0, ItemId::OBSERVER_WARD, Target::Pos(ward_spot))
    );
    ctx.d.step_n(4);
    let d0_home = ctx.d.home_pos(ctx.d0);
    ctx.d.teleport_near(ctx.d0, d0_home);
    ctx.d.step_one();
    let dire_obs_id = ctx
        .d
        .spectator()
        .units
        .iter()
        .find(|u| u.kind == UnitKind::Ward && u.team == Team::Dire)
        .expect("Dire Observer Ward")
        .id;

    clear_bag_at_home(&mut ctx.d, ctx.r0);
    buy_item_genuinely(&mut ctx.d, ctx.r0, ItemId::OBSERVER_WARD, 0);
    buy_item_genuinely(&mut ctx.d, ctx.r0, ItemId::SENTRY_WARD, 0);
    ctx.d.teleport_near(ctx.r0, Vec2::from_ints(8520, 9200));
    ctx.d.step_one();
    assert!(
        !ctx.d.game.sight().sees_unit(Team::Radiant, dire_obs_id),
        "obs invisible before sentry"
    );
    assert!(ctx.d.use_held_item(
        ctx.r0,
        ItemId::WARD_DISPENSER,
        Target::Pos(Vec2::from_ints(8460, 9200))
    ));
    ctx.d.step_n(20);

    let sentry_slot = {
        let side = ctx.d.side_record(Side::Radiant);
        let u = unit_of(&side.view, ctx.r0).expect("r0");
        if let Some(ds) = find_item_slot(u, ItemId::WARD_DISPENSER) {
            ctx.d
                .submit_order(ctx.r0, None, Order::SwitchWard { slot: ds });
            ctx.d.step_one();
            ds
        } else {
            find_item_slot(u, ItemId::SENTRY_WARD).expect("sentry ward")
        }
    };
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Use {
            slot: sentry_slot,
            target: Target::Pos(Vec2::from_ints(8570, 9200)),
        },
    );
    ctx.d.step_n(5);
    assert!(
        ctx.d.game.sight().sees_unit(Team::Radiant, dire_obs_id),
        "Sentry reveals Dire Observer"
    );

    let enemy_ward = {
        let side = ctx.d.side_record(Side::Radiant);
        side.view
            .units
            .iter()
            .find(|u| u.kind == UnitKind::Ward && u.team == Team::Dire)
            .expect("Radiant sees revealed Dire ward")
            .id
    };
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(enemy_ward),
        },
    );
    assert!(
        ctx.d.wait_until(120, |drv| {
            !drv.spectator()
                .units
                .iter()
                .any(|u| u.kind == UnitKind::Ward && u.team == Team::Dire)
        }),
        "Radiant hero must deward revealed Dire Observer Ward"
    );
}

fn obj_watcher_capture_and_flip(ctx: &mut ObjectivesCtx<'_>) {
    let wpos = DOTA_WATCHERS[0];
    let near_w =
        |u: &UnitView| u.kind == UnitKind::Watcher && u.pos.within(wpos, Fixed::from_int(50));
    ctx.d.teleport_near(ctx.r0, wpos);
    ctx.d.step_one();
    let wid = ctx
        .d
        .side_record(Side::Radiant)
        .view
        .units
        .iter()
        .find(|u| near_w(u))
        .expect("watcher")
        .id;
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Move {
            target: dotaoss_proto::NavTarget::Unit(wid),
        },
    );
    assert!(
        ctx.d.wait_until(90, |drv| drv
            .spectator()
            .units
            .iter()
            .find(|u| near_w(u))
            .is_some_and(|u| u.lit_for == Some(Team::Radiant))),
        "Watcher must become lit for Radiant"
    );

    let r0_home = ctx.d.home_pos(ctx.r0);
    ctx.d.teleport_near(ctx.r0, r0_home);
    ctx.d.teleport_near(ctx.d0, wpos);
    ctx.d.step_one();
    let dwid = ctx
        .d
        .side_record(Side::Dire)
        .view
        .units
        .iter()
        .find(|u| near_w(u))
        .expect("dire watcher")
        .id;
    ctx.d.submit_order(
        ctx.d0,
        None,
        Order::Move {
            target: dotaoss_proto::NavTarget::Unit(dwid),
        },
    );
    assert!(
        ctx.d.wait_until(90, |drv| drv
            .spectator()
            .units
            .iter()
            .find(|u| near_w(u))
            .is_some_and(|u| u.lit_for.is_none())),
        "Dire channel must deactivate Radiant-lit Watcher (LampOff)"
    );
    let d0_home = ctx.d.home_pos(ctx.d0);
    ctx.d.teleport_near(ctx.d0, d0_home);
    ctx.d.step_one();
}

fn obj_twin_gate_teleport(ctx: &mut ObjectivesCtx<'_>) {
    let gate0 = DOTA_TWIN_GATES[0].at;
    let gate1_exit = DOTA_TWIN_GATES[1].exit;
    ctx.d.teleport_near(
        ctx.r0,
        Vec2::from_ints(gate0.x.to_int(), gate0.y.to_int() - 140),
    );
    ctx.d.step_one();
    let gid = ctx
        .d
        .side_record(Side::Radiant)
        .view
        .units
        .iter()
        .find(|u| u.kind == UnitKind::TwinGate && u.pos.within(gate0, Fixed::from_int(50)))
        .expect("TwinGate 0")
        .id;
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Move {
            target: dotaoss_proto::NavTarget::Unit(gid),
        },
    );
    let mut warped = false;
    let arrived = ctx.d.wait_until(160, |drv| {
        if drv
            .last_events
            .iter()
            .any(|e| matches!(e, EventKind::GateWarped { .. }))
        {
            warped = true;
        }
        warped
            && unit_of(drv.spectator(), ctx.r0)
                .is_some_and(|u| u.pos.within(gate1_exit, Fixed::from_int(600)))
    });
    assert!(arrived, "Twin Gate must warp hero to partner exit");
}

fn obj_teleport_scroll(ctx: &mut ObjectivesCtx<'_>) {
    let rad_t1 = map_of(DOTA_ID).radiant_towers[0].2;
    ctx.d.submit_cheat(ctx.r0, None, Cheat::Refresh);
    ctx.d.step_one();
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Use {
            slot: ItemSlot::TOWN_PORTAL,
            target: Target::Pos(rad_t1),
        },
    );
    let mut landed = false;
    let ok =
        ctx.d.wait_until(160, |drv| {
            if drv.last_events.iter().any(
                |e| matches!(e, EventKind::Teleported { slot, landed: true } if *slot == ctx.r0),
            ) {
                landed = true;
            }
            landed
                && unit_of(drv.spectator(), ctx.r0)
                    .is_some_and(|u| u.pos.within(rad_t1, Fixed::from_int(900)))
        });
    assert!(
        ok && ctx.d.cov.items_used.contains(&ItemId::TOWN_PORTAL_SCROLL),
        "TP Scroll must channel, emit ItemUsed, and teleport hero to allied tower"
    );
}

fn obj_fountain_heal(ctx: &mut ObjectivesCtx<'_>) {
    let r0_home = ctx.d.home_pos(ctx.r0);
    ctx.d.teleport_near(ctx.r0, r0_home);
    ctx.d.submit_cheat(
        ctx.r0,
        None,
        Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<30>(),
            mana: dotaoss_proto::CheatManaPct::of::<30>(),
        },
    );
    ctx.d.step_one();
    let before = unit_of(ctx.d.spectator(), ctx.r0).expect("r0").hp;
    ctx.d.step_n(40);
    let u = unit_of(ctx.d.spectator(), ctx.r0).expect("r0");
    assert!(
        u.effects.iter().any(|e| e.id == EffectId::FOUNTAIN) && u.hp > before + 100,
        "Fountain must heal damaged hero ({before} -> {})",
        u.hp
    );
}

fn obj_buyback(ctx: &mut ObjectivesCtx<'_>) {
    ctx.d.teleport_near(ctx.r3, Vec2::from_ints(9000, 9000));
    ctx.d.teleport_near(ctx.d0, Vec2::from_ints(9120, 9000));
    ctx.d.submit_cheat(
        ctx.r3,
        None,
        Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<5>(),
            mana: dotaoss_proto::CheatManaPct::of::<50>(),
        },
    );
    ctx.d.step_one();
    let r3_id = ctx
        .d
        .side_record(Side::Dire)
        .view
        .units
        .iter()
        .find(|u| u.owner == Some(ctx.r3) && u.kind == UnitKind::Hero)
        .expect("d0 sees r3")
        .id;
    ctx.d.submit_order(
        ctx.d0,
        None,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(r3_id),
        },
    );
    assert!(
        ctx.d.wait_until(90, |drv| {
            player_of(drv.spectator(), ctx.r3).is_some_and(|p| p.respawn_left.count() > 0)
        }),
        "r3 must die before buyback"
    );
    ctx.d
        .submit_seat_order(ctx.r3, dotaoss_proto::SeatOrder::Buyback);
    let mut bb_ev = false;
    let ok = ctx.d.wait_until(10, |drv| {
        if drv
            .last_events
            .iter()
            .any(|e| matches!(e, EventKind::BoughtBack { slot } if *slot == ctx.r3))
        {
            bb_ev = true;
        }
        bb_ev
            && player_of(drv.spectator(), ctx.r3)
                .is_some_and(|p| p.respawn_left.count() == 0 && p.bought_back_at.is_some())
    });
    assert!(ok, "dead hero must genuinely buy back");
    let d0_home = ctx.d.home_pos(ctx.d0);
    ctx.d.teleport_near(ctx.d0, d0_home);
    ctx.d.step_one();
}

fn obj_tower_destruction(ctx: &mut ObjectivesCtx<'_>) {
    let map = map_of(DOTA_ID);
    for tier in [1u8, 2u8] {
        let tpos = map
            .dire_towers
            .iter()
            .find(|&&(lane, t, _)| lane == 1 && t == tier)
            .expect("Dire mid tower")
            .2;
        let near = ctx.d.teleport_near(
            ctx.r1,
            Vec2::from_ints(tpos.x.to_int() - 220, tpos.y.to_int() - 220),
        );
        // Setup shortcut: spawn allied lane creeps next to tower to lift backdoor protection.
        ctx.d.submit_cheat(
            ctx.r1,
            None,
            Cheat::CreateCreeps {
                enemy: false,
                at: near,
            },
        );
        ctx.d.teleport_near(
            ctx.r2,
            Vec2::from_ints(tpos.x.to_int() - 320, tpos.y.to_int() - 320),
        );
        ctx.d.step_one();
        assert!(
            ctx.kill_target(
                &[ctx.r1, ctx.r2],
                UnitKind::Tower,
                Some(Team::Dire),
                tpos,
                1200,
                450
            ),
            "Dire mid T{tier} must be destroyed"
        );
    }
}

fn obj_outpost_capture(ctx: &mut ObjectivesCtx<'_>) {
    let pos = DOTA_OUTPOSTS
        .iter()
        .find(|o| o.home == Team::Dire)
        .expect("Dire outpost")
        .at;
    let is_outpost =
        |u: &UnitView| u.kind == UnitKind::Outpost && u.pos.within(pos, Fixed::from_int(60));
    ctx.d.teleport_near(ctx.r0, pos);
    ctx.d.step_one();
    let oid = ctx
        .d
        .side_record(Side::Radiant)
        .view
        .units
        .iter()
        .find(|u| is_outpost(u))
        .expect("outpost")
        .id;
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Move {
            target: dotaoss_proto::NavTarget::Unit(oid),
        },
    );
    assert!(
        ctx.d.wait_until(260, |drv| drv
            .spectator()
            .units
            .iter()
            .find(|u| is_outpost(u))
            .is_some_and(|u| u.team == Team::Radiant)),
        "Radiant hero must capture Dire Outpost"
    );
}

fn obj_roshan_aegis_reincarnation(ctx: &mut ObjectivesCtx<'_>) {
    let pit = ROSHAN_DAY_PIT;
    for s in [ctx.r0, ctx.r1, ctx.r2] {
        ctx.d.teleport_near(s, pit);
    }
    ctx.d.step_one();
    assert!(ctx.kill_target(
        &[ctx.r0, ctx.r1, ctx.r2],
        UnitKind::Roshan,
        None,
        pit,
        1400,
        500
    ));
    assert!(
        ctx.pick_up_loot(ctx.r0, ItemId::AEGIS),
        "r0 must pick up Aegis"
    );
    let deaths_before = player_of(ctx.d.spectator(), ctx.r0).expect("r0").deaths;
    ctx.d.teleport_near(ctx.r0, Vec2::from_ints(9000, 9000));
    ctx.d.teleport_near(ctx.d0, Vec2::from_ints(9110, 9000));
    ctx.d.submit_cheat(
        ctx.r0,
        None,
        Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<5>(),
            mana: dotaoss_proto::CheatManaPct::of::<50>(),
        },
    );
    ctx.d.step_one();
    let r0_in_dire = ctx
        .d
        .side_record(Side::Dire)
        .view
        .units
        .iter()
        .find(|u| u.owner == Some(ctx.r0) && u.kind == UnitKind::Hero)
        .expect("d0 sees r0")
        .id;
    ctx.d.submit_order(
        ctx.d0,
        None,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(r0_in_dire),
        },
    );
    assert!(
        ctx.d.wait_until(60, |drv| {
            unit_of(drv.spectator(), ctx.r0)
                .is_none_or(|u| find_item_slot(u, ItemId::AEGIS).is_none())
        }),
        "Aegis must trigger on death"
    );
    let d0_home = ctx.d.home_pos(ctx.d0);
    ctx.d.teleport_near(ctx.d0, d0_home);
    assert!(
        ctx.d.wait_until(200, |drv| {
            let sv = drv.spectator();
            player_of(sv, ctx.r0)
                .is_some_and(|p| p.deaths == deaths_before && p.respawn_left.count() == 0)
                && unit_of(sv, ctx.r0).is_some_and(|u| u.hp == u.max_hp)
        }),
        "Aegis carrier must reincarnate at full HP without death increment"
    );
}

fn obj_neutral_camp_stack(ctx: &mut ObjectivesCtx<'_>) {
    let map = map_of(DOTA_ID);
    let jump_1m = Cheat::SetGameTime {
        seconds: dotaoss_proto::CheatGameTime::of::<59>(),
    };
    if ctx.d.is_cheat_legal(ctx.r0, None, jump_1m) {
        ctx.d.submit_cheat(ctx.r0, None, jump_1m);
        ctx.d.step_n(45);
    }
    let idx_a = map
        .camps
        .iter()
        .position(|c| !c.flooded && c.pos.x.to_int() < 9000 && c.pos.y.to_int() < 9000)
        .expect("Radiant dry camp A");
    let idx_b = map
        .camps
        .iter()
        .enumerate()
        .position(|(i, c)| {
            i != idx_a
                && !c.flooded
                && c.pos.x.to_int() < 9000
                && c.pos.y.to_int() < 9000
                && !c.pos.within(map.camps[idx_a].pos, Fixed::from_int(900))
        })
        .expect("Radiant dry camp B");
    ctx.camp_a_pos = map.camps[idx_a].pos;
    ctx.camp_b_pos = map.camps[idx_b].pos;
    let before = ctx.count_neutrals_near(ctx.camp_a_pos, 700);
    assert!(before > 0, "camp A must spawn at 1:00");

    ctx.d.submit_cheat(
        ctx.r0,
        None,
        Cheat::SetGameTime {
            seconds: dotaoss_proto::CheatGameTime::of::<114>(),
        },
    );
    ctx.d.teleport_near(
        ctx.r0,
        Vec2::from_ints(ctx.camp_a_pos.x.to_int() - 120, ctx.camp_a_pos.y.to_int()),
    );
    ctx.d.step_one();
    let creep = ctx
        .d
        .side_record(Side::Radiant)
        .view
        .units
        .iter()
        .find(|u| {
            u.kind == UnitKind::CreepNeutral && u.pos.within(ctx.camp_a_pos, Fixed::from_int(500))
        })
        .expect("camp A neutral")
        .id;
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Unit(creep),
        },
    );
    ctx.d.step_n(12);
    let pull = Vec2::from_ints(
        ctx.camp_a_pos.x.to_int() - 1000,
        ctx.camp_a_pos.y.to_int() - 400,
    );
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Move {
            target: dotaoss_proto::NavTarget::Pos(pull),
        },
    );
    let camp_a = ctx.camp_a_pos;
    assert!(
        ctx.d.wait_until(220, |drv| {
            drv.spectator()
                .units
                .iter()
                .filter(|u| {
                    u.kind == UnitKind::CreepNeutral && u.pos.within(camp_a, Fixed::from_int(1400))
                })
                .count()
                > before
        }),
        "neutral camp A must stack across 2:00 mark"
    );
}

fn obj_rune_water(ctx: &mut ObjectivesCtx<'_>) {
    let rpos = ctx
        .d
        .spectator()
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Water)
        .expect("2:00 Water Rune")
        .pos;
    ctx.d.teleport_near(ctx.r0, rpos);
    ctx.d.step_one();
    let rid = ctx
        .d
        .side_record(Side::Radiant)
        .view
        .runes
        .iter()
        .find(|r| r.kind == RuneKind::Water && r.pos == rpos)
        .expect("radiant sees water rune")
        .id;
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Take {
            target: dotaoss_proto::TakeTarget(rid),
        },
    );
    assert!(
        ctx.d.wait_for_event(30, |e| matches!(
            e,
            EventKind::RuneActivated {
                kind: RuneKind::Water,
                ..
            }
        )),
        "Water Rune must be activated"
    );
}

fn obj_neutral_camp_clear_madstone(ctx: &mut ObjectivesCtx<'_>) {
    let mad_before = ctx.d.madstone_sum(&[ctx.r1, ctx.r2]);
    let camp_a = ctx.camp_a_pos;
    ctx.d.teleport_near(ctx.r1, camp_a);
    ctx.d.teleport_near(ctx.r2, camp_a);
    ctx.d.step_one();
    assert!(ctx.kill_target(
        &[ctx.r1, ctx.r2],
        UnitKind::CreepNeutral,
        None,
        camp_a,
        1400,
        400
    ));
    ctx.d.step_n(3);
    let mad_after = ctx.d.madstone_sum(&[ctx.r1, ctx.r2]);
    assert!(
        mad_after > mad_before,
        "clearing neutral camp must grant Madstone ({mad_before} -> {mad_after})"
    );
}

fn obj_neutral_camp_contested_madstone_bundle(ctx: &mut ObjectivesCtx<'_>) {
    let camp_b = ctx.camp_b_pos;
    assert!(
        ctx.count_neutrals_near(camp_b, 600) > 0,
        "camp B must be populated"
    );
    // Contest from 550u (within the 800u contest radius, outside melee aggro/auto-pickup)
    // and hold still so no-damage `d1` does not walk into camp B and auto-pickup the bundle.
    ctx.d.teleport_near(
        ctx.d1,
        Vec2::from_ints(camp_b.x.to_int() + 550, camp_b.y.to_int()),
    );
    ctx.d.submit_order(
        ctx.d1,
        None,
        Order::Move {
            target: dotaoss_proto::NavTarget::None,
        },
    );
    ctx.d
        .submit_cheat(ctx.d1, None, Cheat::Invulnerable { on: true });
    // Ranged Sniper (r2) clears from 350u and steps back from the last one, which dies beside him,
    // so auto-pickup radius (100u) leaves physical bundle on ground!
    let stand_off = Vec2::from_ints(camp_b.x.to_int() - 350, camp_b.y.to_int());
    ctx.d.teleport_near(ctx.r2, stand_off);
    ctx.d.step_one();
    assert!(ctx.kill_target(&[ctx.r2], UnitKind::CreepNeutral, None, camp_b, 700, 350));
    ctx.d
        .teleport_near(ctx.r2, stand_off - Vec2::from_ints(200, 0));
    ctx.d.step_n(2);
    assert!(
        ctx.d
            .spectator()
            .loot
            .iter()
            .any(|l| l.item == ItemId::MADSTONE_BUNDLE),
        "contested neutral clear must drop physical item_madstone_bundle"
    );
    let bundle_pos = ctx
        .d
        .spectator()
        .loot
        .iter()
        .find(|l| l.item == ItemId::MADSTONE_BUNDLE)
        .expect("bundle")
        .pos;
    let mad_before = ctx.d.madstone_sum(&[ctx.r2]);
    ctx.d.teleport_near(ctx.r2, bundle_pos);
    ctx.d.step_n(4);
    let mad_after = ctx.d.madstone_sum(&[ctx.r2]);
    assert!(
        mad_after > mad_before,
        "picking up Madstone Bundle must grant Madstone"
    );
    ctx.d
        .cov
        .objective_and_gameplay_items
        .insert(ItemId::MADSTONE_BUNDLE);
    ctx.d
        .submit_cheat(ctx.d1, None, Cheat::Invulnerable { on: false });
    let d1_home = ctx.d.home_pos(ctx.d1);
    ctx.d.teleport_near(ctx.d1, d1_home);
    ctx.d.step_one();
}

fn obj_lotus_pool_harvest_and_consume(ctx: &mut ObjectivesCtx<'_>) {
    clear_bag_at_home(&mut ctx.d, ctx.r3);
    assert!(ctx.pluck_lotus(ctx.r3, 180), "pluck 3:00 Healing Lotus");
    ctx.d.submit_cheat(
        ctx.r3,
        None,
        Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<60>(),
            mana: dotaoss_proto::CheatManaPct::of::<60>(),
        },
    );
    ctx.d.step_one();
    assert!(
        ctx.d
            .use_held_item(ctx.r3, ItemId::HEALING_LOTUS, Target::None)
    );
    ctx.d.step_n(2);
    assert!(ctx.d.cov.items_used.contains(&ItemId::HEALING_LOTUS));
    assert!(ctx.pluck_lotus(ctx.r3, 360), "pluck 6:00 Healing Lotus");
}

fn obj_rune_power(ctx: &mut ObjectivesCtx<'_>) {
    let rpos = ctx
        .d
        .spectator()
        .runes
        .iter()
        .find(|r| !matches!(r.kind, RuneKind::Bounty | RuneKind::Water))
        .expect("6:00 Power Rune")
        .pos;
    ctx.d.teleport_near(ctx.r0, rpos);
    ctx.d.step_one();
    let rid = ctx
        .d
        .side_record(Side::Radiant)
        .view
        .runes
        .iter()
        .find(|r| r.pos == rpos)
        .expect("radiant sees power rune")
        .id;
    ctx.d.submit_order(
        ctx.r0,
        None,
        Order::Take {
            target: dotaoss_proto::TakeTarget(rid),
        },
    );
    assert!(
        ctx.d.wait_for_event(30, |e| matches!(
            e,
            EventKind::RuneActivated { kind, .. } if !matches!(kind, RuneKind::Bounty | RuneKind::Water)
        )),
        "Power Rune must be activated"
    );
}

fn obj_shrine_of_wisdom(ctx: &mut ObjectivesCtx<'_>) {
    let xp_before = player_of(ctx.d.spectator(), ctx.r0).expect("r0").xp();
    ctx.d.submit_cheat(
        ctx.r0,
        None,
        Cheat::SetGameTime {
            seconds: dotaoss_proto::CheatGameTime::of::<419>(),
        },
    );
    ctx.d.teleport_near(ctx.r0, DOTA_SHRINES[0]);
    assert!(
        ctx.d.wait_for_event(
            160,
            |e| matches!(e, EventKind::ShrineActivated { xp, .. } if *xp > 0)
        ),
        "Shrine of Wisdom must activate at 7:00"
    );
    let xp_after = player_of(ctx.d.spectator(), ctx.r0).expect("r0").xp();
    assert!(
        xp_after > xp_before,
        "Shrine of Wisdom must grant XP ({xp_before} -> {xp_after})"
    );

    // Pluck 9:00 & 12:00 lotuses -> auto-combine into Great Healing Lotus & consume!
    assert!(ctx.pluck_lotus(ctx.r3, 540), "pluck 9:00 lotus");
    assert!(
        ctx.pluck_lotus(ctx.r3, 720),
        "pluck 12:00 lotus -> Great Healing Lotus"
    );
    ctx.d.submit_cheat(
        ctx.r3,
        None,
        Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<60>(),
            mana: dotaoss_proto::CheatManaPct::of::<60>(),
        },
    );
    ctx.d.step_one();
    assert!(
        ctx.d
            .use_held_item(ctx.r3, ItemId::GREAT_HEALING_LOTUS, Target::None)
    );
    ctx.d.step_n(2);
    assert!(ctx.d.cov.items_used.contains(&ItemId::GREAT_HEALING_LOTUS));
}

fn obj_tormentor_kill_and_shard(ctx: &mut ObjectivesCtx<'_>) {
    // Roshan #2 (12:15 Day) -> Banner (picked up & planted).
    ctx.kill_boss_at_time(Some(735), UnitKind::Roshan);
    assert!(ctx.pick_up_loot(ctx.r0, ItemId::ROSHANS_BANNER));
    let bspot = ctx.d.teleport_near(ctx.r0, Vec2::from_ints(7000, 7000));
    ctx.d.step_one();
    assert!(
        ctx.d
            .use_held_item(ctx.r0, ItemId::ROSHANS_BANNER, Target::Pos(bspot))
    );
    ctx.d.step_n(3);
    assert!(ctx.d.cov.items_used.contains(&ItemId::ROSHANS_BANNER));

    // Tormentor #1 (15:02) -> Greater Horn of Battle.
    ctx.kill_boss_at_time(Some(902), UnitKind::Tormentor);
    assert!(ctx.pick_up_loot(ctx.r0, ItemId::HORN_OF_BATTLE_GREATER));
    assert!(
        ctx.d
            .use_held_item(ctx.r0, ItemId::HORN_OF_BATTLE_GREATER, Target::None)
    );
    ctx.d.step_n(3);
    assert!(
        ctx.d
            .cov
            .items_used
            .contains(&ItemId::HORN_OF_BATTLE_GREATER)
    );

    // Roshan #3 (24:00 Day) -> Cheese + Refresher Shard.
    ctx.kill_boss_at_time(Some(1440), UnitKind::Roshan);
    assert!(ctx.pick_up_loot(ctx.r0, ItemId::CHEESE));
    assert!(ctx.pick_up_loot(ctx.r0, ItemId::REFRESHER_SHARD));
    ctx.d.submit_cheat(
        ctx.r0,
        None,
        Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<40>(),
            mana: dotaoss_proto::CheatManaPct::of::<40>(),
        },
    );
    ctx.d.step_one();
    assert!(ctx.d.use_held_item(ctx.r0, ItemId::CHEESE, Target::None));
    ctx.d.step_one();
    assert!(
        ctx.d
            .use_held_item(ctx.r0, ItemId::REFRESHER_SHARD, Target::None)
    );
    ctx.d.step_n(2);
    assert!(
        ctx.d.cov.items_used.contains(&ItemId::CHEESE)
            && ctx.d.cov.items_used.contains(&ItemId::REFRESHER_SHARD)
    );

    // Tormentor #2 (25:15) -> grants Aghanim's Shard.
    let shards_before = ctx
        .d
        .spectator()
        .players
        .iter()
        .filter(|p| p.team == Team::Radiant && p.upgrades().is_some_and(|u| u.shard))
        .count();
    ctx.kill_boss_at_time(Some(1515), UnitKind::Tormentor);
    let shards_after = ctx
        .d
        .spectator()
        .players
        .iter()
        .filter(|p| p.team == Team::Radiant && p.upgrades().is_some_and(|u| u.shard))
        .count();
    assert!(
        shards_after > shards_before,
        "Tormentor #2 must grant Aghanim's Shard"
    );
}

fn obj_roshan_banner_cheese_refresher_block(ctx: &mut ObjectivesCtx<'_>) {
    clear_bag_at_home(&mut ctx.d, ctx.r3);
    assert!(
        ctx.pluck_lotus(ctx.r3, 3060),
        "pluck 51:00 Greater Healing Lotus"
    );
    ctx.d.submit_cheat(
        ctx.r3,
        None,
        Cheat::SetPools {
            health: dotaoss_proto::CheatHealthPct::of::<50>(),
            mana: dotaoss_proto::CheatManaPct::of::<50>(),
        },
    );
    ctx.d.step_one();
    assert!(
        ctx.d
            .use_held_item(ctx.r3, ItemId::GREATER_HEALING_LOTUS, Target::None)
    );
    ctx.d.step_n(2);
    assert!(
        ctx.d
            .cov
            .items_used
            .contains(&ItemId::GREATER_HEALING_LOTUS)
    );

    // Roshan #4 (51:00 Day) -> Cheese + 3 Greater Lotuses (54/57/60) -> Block of Cheese!
    ctx.kill_boss_at_time(None, UnitKind::Roshan);
    assert!(ctx.pick_up_loot(ctx.r3, ItemId::CHEESE));
    for sec in [3240u32, 3420, 3600] {
        assert!(ctx.pluck_lotus(ctx.r3, sec), "pluck {sec}s Greater Lotus");
    }
    ctx.d.step_n(2);
    assert!(
        ctx.d
            .use_held_item(ctx.r3, ItemId::ROYALE_WITH_CHEESE, Target::None)
    );
    ctx.d.step_n(2);
    let has_shield = unit_of(ctx.d.spectator(), ctx.r3).is_some_and(|u| {
        u.effects
            .iter()
            .any(|e| e.id == EffectId::ROYALE_WITH_CHEESE_SHIELD)
    });
    assert!(
        has_shield && ctx.d.cov.items_used.contains(&ItemId::ROYALE_WITH_CHEESE),
        "Block of Cheese must grant shield"
    );
}

/// P2-4: Exercise the 6 guarded legacy unbuyable items, inserting ONLY after verifying the
/// grant actually succeeded (never crediting them into `items_bought` or genuine `items_used`!).
fn exercise_legacy_unbuyables(ctx: &mut ObjectivesCtx<'_>) {
    clear_bag_at_home(&mut ctx.d, ctx.r4);
    for &key in LEGACY_UNBUYABLE_KEYS {
        let id = item_by_key(key).expect("legacy item exists");
        let (shard_before, scepter_before) = player_of(ctx.d.spectator(), ctx.r4)
            .and_then(|p| p.upgrades())
            .map_or((false, false), |u| (u.shard, u.scepter_blessing));
        ctx.d.submit_cheat(ctx.r4, None, Cheat::Item { item: id });
        ctx.d.step_one();
        let granted_in_bag =
            unit_of(ctx.d.spectator(), ctx.r4).is_some_and(|u| find_item_slot(u, id).is_some());
        let (shard_after, scepter_after) = player_of(ctx.d.spectator(), ctx.r4)
            .and_then(|p| p.upgrades())
            .map_or((false, false), |u| (u.shard, u.scepter_blessing));
        let auto_consumed = (!shard_before && shard_after) || (!scepter_before && scepter_after);
        assert!(
            granted_in_bag || auto_consumed,
            "Cheat::Item for legacy unbuyable {key} must visibly grant item or permanent upgrade"
        );
        ctx.d.cov.legacy_unbuyable_items.insert(id);
    }
}

type ObjectiveStep = (&'static str, fn(&mut ObjectivesCtx<'_>));

/// Ordered objective table: `REQUIRED_OBJECTIVES` is derived directly from this table!
const OBJECTIVE_STEPS: &[ObjectiveStep] = &[
    ("lane_creep_wave", obj_lane_creep_wave),
    ("rune_bounty", obj_rune_bounty),
    ("glyph_of_fortification", obj_glyph),
    ("scan_detect_enemy", obj_scan),
    ("shared_tango", obj_shared_tango),
    ("stash_and_backpack", obj_stash_and_backpack),
    ("disassemble_and_lock", obj_disassemble_and_lock),
    ("courier_delivery", obj_courier_delivery),
    ("courier_secret_shop", obj_courier_secret_shop),
    ("smoke_activate_and_break", obj_smoke_activate_and_break),
    (
        "wards_observer_sentry_reveal_deward",
        obj_wards_reveal_deward,
    ),
    ("watcher_capture_and_flip", obj_watcher_capture_and_flip),
    ("twin_gate_teleport", obj_twin_gate_teleport),
    ("teleport_scroll", obj_teleport_scroll),
    ("fountain_heal", obj_fountain_heal),
    ("buyback", obj_buyback),
    ("tower_damage_and_destruction", obj_tower_destruction),
    ("outpost_capture", obj_outpost_capture),
    ("roshan_aegis_reincarnation", obj_roshan_aegis_reincarnation),
    ("neutral_camp_stack", obj_neutral_camp_stack),
    ("rune_water", obj_rune_water),
    (
        "neutral_camp_clear_madstone",
        obj_neutral_camp_clear_madstone,
    ),
    (
        "neutral_camp_contested_madstone_bundle",
        obj_neutral_camp_contested_madstone_bundle,
    ),
    (
        "lotus_pool_harvest_and_consume",
        obj_lotus_pool_harvest_and_consume,
    ),
    ("rune_power", obj_rune_power),
    ("shrine_of_wisdom", obj_shrine_of_wisdom),
    ("tormentor_kill_and_shard", obj_tormentor_kill_and_shard),
    (
        "roshan_banner_cheese_refresher_block",
        obj_roshan_banner_cheese_refresher_block,
    ),
];

fn run_objectives_pin(opts: RunOptions<'_>) -> PinRunOutcome {
    let pick_key = |k: &str| {
        HEROES
            .iter()
            .position(|h| h.key == k)
            .map(|i| HeroId(i as u16))
            .unwrap_or_else(|| panic!("missing hero {k}"))
    };
    let heroes = [
        pick_key("npc_dota_hero_sven"),
        pick_key("npc_dota_hero_ursa"),
        pick_key("npc_dota_hero_sniper"),
        pick_key("npc_dota_hero_lina"),
        pick_key("npc_dota_hero_crystal_maiden"),
        pick_key("npc_dota_hero_axe"),
        pick_key("npc_dota_hero_pudge"),
        pick_key("npc_dota_hero_lion"),
        pick_key("npc_dota_hero_earthshaker"),
        pick_key("npc_dota_hero_antimage"),
    ];
    let mut ctx = ObjectivesCtx {
        d: MatchDriver::new(
            "objectives_all",
            OBJECTIVES_SEED,
            OBJECTIVES_MAX_TICKS,
            heroes,
            opts,
        ),
        r0: SlotId::of::<0>(),
        r1: SlotId::of::<1>(),
        r2: SlotId::of::<2>(),
        r3: SlotId::of::<3>(),
        r4: SlotId::of::<4>(),
        d0: SlotId::of::<5>(),
        d1: SlotId::of::<6>(),
        camp_a_pos: Vec2::ZERO,
        camp_b_pos: Vec2::ZERO,
    };

    ctx.d.submit_cheat(ctx.r0, None, Cheat::StartGame);
    for s in 0..10u8 {
        ctx.d.submit_cheat(
            SlotId::new(s).expect("slot fits"),
            None,
            Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<99_999>(),
            },
        );
        ctx.d.submit_cheat(
            SlotId::new(s).expect("slot fits"),
            None,
            Cheat::Levels { count: 24 },
        );
        ctx.d.submit_cheat(
            SlotId::new(s).expect("slot fits"),
            None,
            Cheat::MaxAbilities,
        );
    }
    ctx.d.step_n(2);

    let rapier = item_by_key("item_rapier").expect("rapier");
    let moon = item_by_key("item_moon_shard").expect("moon_shard");
    let deso = item_by_key("item_desolator").expect("desolator");
    let satanic = item_by_key("item_satanic").expect("satanic");
    for (seat, items) in [
        (ctx.r1, &[rapier, rapier, satanic, moon][..]),
        (ctx.r2, &[rapier, rapier, deso, satanic, moon][..]),
        (ctx.d0, &[rapier, moon][..]),
    ] {
        for &it in items {
            buy_item_genuinely(&mut ctx.d, seat, it, 0);
        }
    }
    ctx.d.step_n(2);

    for &(name, step_fn) in OBJECTIVE_STEPS {
        if ctx.d.stopped {
            break;
        }
        step_fn(&mut ctx);
        ctx.d.cov.objectives.insert(name.to_owned());
    }
    if !ctx.d.stopped {
        exercise_legacy_unbuyables(&mut ctx);
    }
    ctx.d.finish()
}

// ---------------------------------------------------------------------------
// Orchestration, zero-gap & pairwise-disjoint coverage assertions, pin checks
// ---------------------------------------------------------------------------

struct ExpectedPinTape {
    entries: Option<Vec<(u64, u64)>>,
    warning: Option<String>,
}

type PinTapeMap = BTreeMap<String, ExpectedPinTape>;

fn run_selected_pins(
    specs: &[HeroSliceSpec],
    filter: Option<&str>,
    tape_dir: Option<&Path>,
    expected_doc: Option<&CoveragePinDocument>,
    dump_tick: Option<u32>,
    stop_after_dump: bool,
) -> Result<(Vec<PinRunOutcome>, PinTapeMap), String> {
    let mut all_names: Vec<String> = specs.iter().map(|s| s.name.clone()).collect();
    all_names.push("objectives_all".to_owned());
    if let Some(f) = filter
        && !all_names.iter().any(|n| n == f)
    {
        return Err(format!(
            "unknown DOTAOSS_COVERAGE_PIN {f:?}; expected one of {all_names:?}"
        ));
    }

    let mut selected = Vec::new();
    let mut tape_info: PinTapeMap = BTreeMap::new();
    for name in &all_names {
        if let Some(f) = filter
            && f != name
        {
            continue;
        }
        let exp_pin = expected_doc.and_then(|doc| doc.pins.iter().find(|p| p.name == *name));
        let (entries, warning) = match tape_dir {
            Some(dir) => {
                let p = dir.join(format!("{name}.bin"));
                if !p.is_file() {
                    return Err(format!(
                        "DOTAOSS_COVERAGE_TAPE_DIR tape missing or unreadable: {}",
                        p.display()
                    ));
                }
                match read_tape(&p) {
                    Ok(t) => match exp_pin {
                        Some(pin) => match validate_tape_against_pin(pin, &t) {
                            Ok(()) => (Some(t.entries), None),
                            Err(e) => (None, Some(e)),
                        },
                        None => (Some(t.entries), None),
                    },
                    Err(e) => (None, Some(e)),
                }
            }
            None => (None, None),
        };
        let checkpoint_interval = exp_pin.map_or(CHECKPOINT_INTERVAL, |p| p.checkpoint_interval);
        let slice_idx = if name == "objectives_all" {
            None
        } else {
            Some(
                specs
                    .iter()
                    .position(|s| s.name == *name)
                    .expect("slice spec"),
            )
        };
        tape_info.insert(name.clone(), ExpectedPinTape { entries, warning });
        selected.push((name.clone(), checkpoint_interval, slice_idx));
    }

    let run_one = |(name, checkpoint_interval, slice_idx): &(String, u32, Option<usize>)| {
        let entries = tape_info.get(name).and_then(|info| info.entries.as_deref());
        let opts = RunOptions {
            checkpoint_interval: *checkpoint_interval,
            expected_tape: entries,
            dump_tick,
            stop_after_dump,
        };
        match slice_idx {
            Some(idx) => run_hero_slice(*idx, &specs[*idx], opts),
            None => run_objectives_pin(opts),
        }
    };

    let worker_cap = std::env::var("RUST_TEST_THREADS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
        });
    let workers = selected.len().min(worker_cap);

    let outcomes = if dump_tick.is_some() || workers <= 1 {
        selected.iter().map(run_one).collect()
    } else {
        // Dispatch `objectives_all` (4020 ticks, longest pin) first on the calling thread while
        // helper workers process the remaining slices in parallel, writing each outcome back to
        // its canonical `selected` index so output, aggregate hashes, and failure reporting stay
        // bit-identical and the calling thread is guaranteed dirty before the reruns below.
        let mut order: Vec<usize> = (0..selected.len()).collect();
        order.sort_by_key(|&idx| usize::from(selected[idx].2.is_some()));
        let next = AtomicUsize::new(1);
        let results: Vec<std::sync::Mutex<Option<std::thread::Result<PinRunOutcome>>>> = (0
            ..selected.len())
            .map(|_| std::sync::Mutex::new(None))
            .collect();
        let run_slot = |idx: usize| {
            let outcome =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_one(&selected[idx])));
            *results[idx].lock().expect("result slot lock") = Some(outcome);
        };
        let drain_rest = || loop {
            let step = next.fetch_add(1, Ordering::Relaxed);
            let Some(&idx) = order.get(step) else {
                break;
            };
            run_slot(idx);
        };
        std::thread::scope(|scope| {
            let handles: Vec<_> = (1..workers).map(|_| scope.spawn(drain_rest)).collect();
            run_slot(order[0]);
            drain_rest();
            for handle in handles {
                if let Err(payload) = handle.join() {
                    std::panic::resume_unwind(payload);
                }
            }
        });
        let mut outcomes = Vec::with_capacity(selected.len());
        for slot in results {
            match slot
                .into_inner()
                .expect("result slot lock")
                .expect("every selected pin ran")
            {
                Ok(outcome) => outcomes.push(outcome),
                Err(payload) => std::panic::resume_unwind(payload),
            }
        }
        outcomes
    };
    Ok((outcomes, tape_info))
}

fn sorted_item_keys(ids: &BTreeSet<ItemId>) -> Vec<String> {
    let mut v: Vec<String> = ids
        .iter()
        .map(|&id| ITEMS[usize::from(id.0)].key.to_owned())
        .collect();
    v.sort();
    v
}

fn validate_legacy_unbuyables(
    sold_set: &BTreeSet<ItemId>,
    neutral_arts: &BTreeSet<ItemId>,
    neutral_enchs: &BTreeSet<ItemId>,
) -> Result<BTreeSet<ItemId>, String> {
    let mut sold_components = BTreeSet::new();
    for &id in sold_set {
        if let Some(def) = item_def(id) {
            sold_components.extend(def.components.iter().copied());
        }
    }
    let mut legacy_set = BTreeSet::new();
    for &key in LEGACY_UNBUYABLE_KEYS {
        let id = item_by_key(key).ok_or_else(|| format!("unknown legacy item key {key}"))?;
        let def = item_def(id).ok_or_else(|| format!("missing def for legacy item {key}"))?;
        if sold_set.contains(&id)
            || neutral_arts.contains(&id)
            || neutral_enchs.contains(&id)
            || def.retired
            || sold_components.contains(&id)
            || ROSHAN_DROPS.iter().any(|d| d.item == id)
        {
            return Err(format!(
                "LEGACY_UNBUYABLE entry {key} has a real acquisition or retired status; remove from legacy hatch"
            ));
        }
        legacy_set.insert(id);
    }
    Ok(legacy_set)
}

fn build_aggregate_coverage(outcomes: &[PinRunOutcome]) -> Result<AggregateCoverage, String> {
    let mut agg = CoverageSets::default();
    for o in outcomes {
        agg.heroes_spawned.extend(&o.cov.heroes_spawned);
        agg.heroes_moved.extend(&o.cov.heroes_moved);
        agg.heroes_acted.extend(&o.cov.heroes_acted);
        agg.heroes_cast.extend(&o.cov.heroes_cast);
        agg.items_bought.extend(&o.cov.items_bought);
        agg.items_used.extend(&o.cov.items_used);
        agg.neutral_artifacts.extend(&o.cov.neutral_artifacts);
        agg.neutral_enchantments.extend(&o.cov.neutral_enchantments);
        agg.objective_and_gameplay_items
            .extend(&o.cov.objective_and_gameplay_items);
        agg.legacy_unbuyable_items
            .extend(&o.cov.legacy_unbuyable_items);
        agg.objectives.extend(o.cov.objectives.iter().cloned());
    }

    // 1. Dynamic 128/128 heroes: spawned, moved, cast (P1-1!), acted.
    let all_heroes: BTreeSet<HeroId> = (0..HERO_COUNT).map(|i| HeroId(i as u16)).collect();
    for (label, set) in [
        ("heroes_spawned", &agg.heroes_spawned),
        ("heroes_moved", &agg.heroes_moved),
        ("heroes_cast", &agg.heroes_cast),
        ("heroes_acted", &agg.heroes_acted),
    ] {
        let missing: Vec<&str> = all_heroes
            .difference(set)
            .map(|&h| hero_def(h).expect("hero").key)
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "missing {label} ({} heroes): {missing:?}",
                missing.len()
            ));
        }
    }

    // 2. Dynamic 100% shop items, neutral artifacts, neutral enchantments, gameplay, legacy, retired.
    let expected_sold: BTreeSet<ItemId> = sold_items().collect();
    let expected_arts = all_neutral_artifacts();
    let expected_enchs = all_neutral_enchantments();
    let expected_legacy =
        validate_legacy_unbuyables(&expected_sold, &expected_arts, &expected_enchs)?;
    let expected_retired: BTreeSet<ItemId> = ITEMS
        .iter()
        .enumerate()
        .filter_map(|(i, d)| d.retired.then_some(ItemId(i as u16)))
        .collect();
    let expected_gameplay: BTreeSet<ItemId> = (0..ITEM_COUNT)
        .map(|i| ItemId(i as u16))
        .filter(|&id| is_gameplay_unbuyable(id))
        .collect();

    for (label, expected, actual) in [
        ("sold_items", &expected_sold, &agg.items_bought),
        ("neutral_artifacts", &expected_arts, &agg.neutral_artifacts),
        (
            "neutral_enchantments",
            &expected_enchs,
            &agg.neutral_enchantments,
        ),
        (
            "gameplay_items",
            &expected_gameplay,
            &agg.objective_and_gameplay_items,
        ),
        (
            "legacy_unbuyable_items",
            &expected_legacy,
            &agg.legacy_unbuyable_items,
        ),
    ] {
        let missing: Vec<&str> = expected
            .difference(actual)
            .map(|&id| item_def(id).expect("item").key)
            .collect();
        if !missing.is_empty() {
            return Err(format!("missing {label} ({}): {missing:?}", missing.len()));
        }
    }

    // 3. Pairwise disjointness across all 6 ItemId categories + union == ITEMS (P1-4 / P2-1).
    let named_sets: [(&str, &BTreeSet<ItemId>); 6] = [
        ("bought", &agg.items_bought),
        ("neutral_artifacts", &agg.neutral_artifacts),
        ("neutral_enchantments", &agg.neutral_enchantments),
        ("gameplay", &agg.objective_and_gameplay_items),
        ("legacy", &agg.legacy_unbuyable_items),
        ("retired", &expected_retired),
    ];
    for i in 0..named_sets.len() {
        for j in (i + 1)..named_sets.len() {
            let overlap: Vec<&str> = named_sets[i]
                .1
                .intersection(named_sets[j].1)
                .map(|&id| item_def(id).expect("item").key)
                .collect();
            if !overlap.is_empty() {
                return Err(format!(
                    "ItemId sets {} and {} overlap: {overlap:?}",
                    named_sets[i].0, named_sets[j].0
                ));
            }
        }
    }
    let mut accounted = BTreeSet::new();
    for (_, set) in named_sets {
        accounted.extend(set.iter().copied());
    }
    let all_items: BTreeSet<ItemId> = (0..ITEM_COUNT).map(|i| ItemId(i as u16)).collect();
    if accounted != all_items {
        let uncovered: Vec<&str> = all_items
            .difference(&accounted)
            .map(|&id| item_def(id).expect("item").key)
            .collect();
        return Err(format!(
            "uncovered ItemIds ({}): {uncovered:?}",
            uncovered.len()
        ));
    }

    // 4. P1-2: Hard-assert ALL valid active items (sold ∪ neutral_artifacts ∪ gameplay with aim.is_some())
    //    minus explicit reasoned ACTIVE_USE_EXCLUSIONS were genuinely activated!
    let mut exclusions = BTreeSet::new();
    for &(key, _reason) in ACTIVE_USE_EXCLUSIONS {
        let id = item_by_key(key).ok_or_else(|| format!("unknown exclusion {key}"))?;
        if item_def(id).is_none_or(|d| d.aim.is_none()) {
            return Err(format!("exclusion {key} has aim == None"));
        }
        exclusions.insert(id);
    }
    let mut missing_actives = Vec::new();
    for &id in expected_sold
        .iter()
        .chain(&expected_arts)
        .chain(&expected_gameplay)
    {
        if item_def(id).is_some_and(|d| d.aim.is_some())
            && !exclusions.contains(&id)
            && !agg.items_used.contains(&id)
        {
            missing_actives.push(item_def(id).expect("item").key);
        }
    }
    if !missing_actives.is_empty() {
        return Err(format!(
            "unactivated active items ({}): {missing_actives:?}",
            missing_actives.len()
        ));
    }

    // 5. Required objectives derived directly from OBJECTIVE_STEPS!
    let missing_objs: Vec<&str> = OBJECTIVE_STEPS
        .iter()
        .map(|&(name, _)| name)
        .filter(|&name| !agg.objectives.contains(name))
        .collect();
    if !missing_objs.is_empty() {
        return Err(format!("missing map objectives: {missing_objs:?}"));
    }

    let mut hero_keys: Vec<String> = agg
        .heroes_spawned
        .iter()
        .map(|&h| hero_def(h).expect("hero").key.to_owned())
        .collect();
    hero_keys.sort();

    let items_bought = sorted_item_keys(&agg.items_bought);
    let items_used = sorted_item_keys(&agg.items_used);
    let neutral_artifacts = sorted_item_keys(&agg.neutral_artifacts);
    let neutral_enchantments = sorted_item_keys(&agg.neutral_enchantments);
    let objective_and_gameplay_items = sorted_item_keys(&agg.objective_and_gameplay_items);
    let legacy_unbuyable_items = sorted_item_keys(&agg.legacy_unbuyable_items);
    let retired_items = sorted_item_keys(&expected_retired);
    let objectives: Vec<String> = agg.objectives.into_iter().collect();

    Ok(AggregateCoverage {
        heroes_count: hero_keys.len(),
        heroes_cast_count: agg.heroes_cast.len(),
        items_bought_count: items_bought.len(),
        items_used_count: items_used.len(),
        neutral_artifacts_count: neutral_artifacts.len(),
        neutral_enchantments_count: neutral_enchantments.len(),
        objective_and_gameplay_items_count: objective_and_gameplay_items.len(),
        legacy_unbuyable_items_count: legacy_unbuyable_items.len(),
        retired_items_count: retired_items.len(),
        total_registry_items: ITEM_COUNT,
        objectives_count: objectives.len(),
        heroes: hero_keys,
        items_bought,
        items_used,
        neutral_artifacts,
        neutral_enchantments,
        objective_and_gameplay_items,
        legacy_unbuyable_items,
        retired_items,
        objectives,
    })
}

fn outcome_to_manifest_entry(o: &PinRunOutcome, checkpoint_interval: u32) -> PinManifestEntry {
    PinManifestEntry {
        name: o.name.clone(),
        seed: o.seed,
        heroes: o.heroes.clone(),
        max_ticks: o.max_ticks,
        final_tick: o.final_tick,
        final_world_hash: fmt_hex_u64(o.final_world_hash),
        final_orders_hash: fmt_hex_u64(o.final_orders_hash),
        total_orders: o.total_orders,
        checkpoint_interval,
        checkpoints: o.checkpoints.clone(),
    }
}

fn verify_pin_outcome(
    exp: &PinManifestEntry,
    act: &PinRunOutcome,
    exp_tape: Option<&[(u64, u64)]>,
    tape_warning: Option<&str>,
) -> Result<(), String> {
    let mut diffs = Vec::new();
    let exp_fw = parse_hex_u64(&exp.final_world_hash)?;
    let exp_fo = parse_hex_u64(&exp.final_orders_hash)?;
    if act.seed != exp.seed {
        diffs.push(format!("seed: {} -> {}", exp.seed, act.seed));
    }
    if act.max_ticks != exp.max_ticks {
        diffs.push(format!("max_ticks: {} -> {}", exp.max_ticks, act.max_ticks));
    }
    if act.final_tick > exp.max_ticks {
        diffs.push(format!(
            "final_tick {} exceeded max_ticks {}",
            act.final_tick, exp.max_ticks
        ));
    }
    if act.final_tick != exp.final_tick {
        diffs.push(format!(
            "final_tick: {} -> {}",
            exp.final_tick, act.final_tick
        ));
    }
    if act.final_world_hash != exp_fw {
        diffs.push(format!(
            "final_world_hash: {} -> {}",
            exp.final_world_hash,
            fmt_hex_u64(act.final_world_hash)
        ));
    }
    if act.final_orders_hash != exp_fo {
        diffs.push(format!(
            "final_orders_hash: {} -> {}",
            exp.final_orders_hash,
            fmt_hex_u64(act.final_orders_hash)
        ));
    }
    if act.total_orders != exp.total_orders {
        diffs.push(format!(
            "total_orders: {} -> {}",
            exp.total_orders, act.total_orders
        ));
    }
    if act.heroes != exp.heroes {
        diffs.push("heroes roster changed".to_owned());
    }

    let mut first_bad_cp: Option<(u32, u32, bool)> = None;
    let mut prev_cp = 0u32;
    for (idx, cp) in exp.checkpoints.iter().enumerate() {
        let got = act.checkpoints.get(idx);
        let mismatch = got.is_none_or(|g| {
            g.tick != cp.tick || g.world_hash != cp.world_hash || g.orders_hash != cp.orders_hash
        });
        if mismatch && first_bad_cp.is_none() {
            let orders_diff = got.is_none_or(|g| g.orders_hash != cp.orders_hash);
            first_bad_cp = Some((prev_cp, cp.tick, orders_diff));
            diffs.push(format!(
                "checkpoint tick {}: world {} -> {}, orders {} -> {}",
                cp.tick,
                cp.world_hash,
                got.map_or("<missing>", |g| g.world_hash.as_str()),
                cp.orders_hash,
                got.map_or("<missing>", |g| g.orders_hash.as_str()),
            ));
        }
        prev_cp = cp.tick;
    }

    if let Some(warn) = tape_warning {
        return Err(format!("pin {} LOCAL TAPE STALE/CORRUPT: {warn}", exp.name));
    }
    if let Some(tape) = exp_tape {
        let (tw, to) = first_divergent_ticks(tape, &act.tape);
        if tw.is_some() || to.is_some() {
            diffs.push(format!(
                "per-tick tape diverged: world={tw:?} orders={to:?}"
            ));
        }
    }
    if diffs.is_empty() {
        return Ok(());
    }

    let mut msg = String::new();
    writeln!(
        msg,
        "\n==============================================================================\n\
         COVERAGE DETERMINISM PIN CHANGED — REPORT OLD->NEW HASH, FIRST DIVERGENT TICK, AND ROOT CAUSE TO OWNER BEFORE RE-PINNING!\n\
         ==============================================================================\n\
         pin: {}\n\
         final_world_hash:  {} -> {}\n\
         final_orders_hash: {} -> {}\n\
         final_tick: {} -> {}, total_orders: {} -> {}",
        exp.name,
        exp.final_world_hash,
        fmt_hex_u64(act.final_world_hash),
        exp.final_orders_hash,
        fmt_hex_u64(act.final_orders_hash),
        exp.final_tick,
        act.final_tick,
        exp.total_orders,
        act.total_orders,
    )
    .expect("write to String is infallible");
    if let Some(tape) = exp_tape {
        let (tw, to) = first_divergent_ticks(tape, &act.tape);
        if let Some(t) = tw {
            writeln!(msg, "\nEXACT FIRST DIVERGENT TICK: T = {t}")
                .expect("write to String is infallible");
            if t > 0 {
                let ew = tape
                    .get(t - 1)
                    .map(|x| fmt_hex_u64(x.0))
                    .unwrap_or_else(|| "<eof>".to_owned());
                let aw = act
                    .tape
                    .get(t - 1)
                    .map(|x| fmt_hex_u64(x.0))
                    .unwrap_or_else(|| "<eof>".to_owned());
                writeln!(
                    msg,
                    "  tick T-1 ({}): expected={ew} actual={aw} (MATCHED)",
                    t - 1
                )
                .expect("write to String is infallible");
            }
            let ew = tape
                .get(t)
                .map(|x| fmt_hex_u64(x.0))
                .unwrap_or_else(|| "<eof>".to_owned());
            let aw = act
                .tape
                .get(t)
                .map(|x| fmt_hex_u64(x.0))
                .unwrap_or_else(|| "<eof>".to_owned());
            writeln!(
                msg,
                "  tick T   ({t}): expected={ew} actual={aw} (DIVERGED)"
            )
            .expect("write to String is infallible");
            match to {
                None => {
                    writeln!(
                        msg,
                        "  orders_hash: IDENTICAL across all ticks (simulation diverged)"
                    )
                    .expect("write to String is infallible");
                }
                Some(ot) if ot <= t => {
                    writeln!(
                        msg,
                        "  orders_hash: DIVERGED AT OR BEFORE T (first mismatch at tick {ot})"
                    )
                    .expect("write to String is infallible");
                }
                Some(ot) => {
                    writeln!(
                        msg,
                        "  orders_hash: MATCHED through T (later mismatch at tick {ot})"
                    )
                    .expect("write to String is infallible");
                }
            }
        }
        if let Some(div) = &act.live_divergence {
            if let Some(prev) = &div.prev {
                writeln!(
                    msg,
                    "\n  world at tick T-1 ({}): {}\n  orders at tick T-1 ({}) [{} orders, orders_hash={}]:",
                    prev.tick,
                    prev.world_summary,
                    prev.tick,
                    prev.orders.len(),
                    fmt_hex_u64(prev.orders_hash)
                )
                .expect("write to String is infallible");
                for (seat, ord) in &prev.orders {
                    writeln!(msg, "    seat={} {ord:?}", seat.index())
                        .expect("write to String is infallible");
                }
            }
            writeln!(
                msg,
                "\n  world at tick T ({}): {}\n  orders at tick T ({}) [{} orders, orders_hash={}]:",
                div.tick,
                div.cur_world_summary,
                div.tick,
                div.cur_orders.len(),
                fmt_hex_u64(div.cur_orders_hash)
            )
            .expect("write to String is infallible");
            for (seat, ord) in &div.cur_orders {
                writeln!(msg, "    seat={} {ord:?}", seat.index())
                    .expect("write to String is infallible");
            }
            writeln!(
                msg,
                "  events at tick T ({}) [{} events]:",
                div.tick,
                div.cur_events.len()
            )
            .expect("write to String is infallible");
            for ev in &div.cur_events {
                writeln!(msg, "    {ev:?}").expect("write to String is infallible");
            }
        }
    } else if let Some((prev_cp, bad_cp, ord_diff)) = first_bad_cp {
        writeln!(
            msg,
            "\nDIVERGENCE CHECKPOINT WINDOW (no valid tape): ({prev_cp}, {bad_cp}] \
             (orders_hash diverged by tick {bad_cp}: {ord_diff})"
        )
        .expect("write to String is infallible");
    }
    writeln!(msg, "\nMismatch details:").expect("write to String is infallible");
    for d in diffs {
        writeln!(msg, "  - {d}").expect("write to String is infallible");
    }
    Err(msg)
}

fn assert_runs_bit_exact(a: &PinRunOutcome, b: &PinRunOutcome) -> Result<(), String> {
    if a.final_tick != b.final_tick
        || a.final_world_hash != b.final_world_hash
        || a.final_orders_hash != b.final_orders_hash
        || a.final_view_hash != b.final_view_hash
        || a.final_events_hash != b.final_events_hash
        || a.tape != b.tape
    {
        let (tw, to) = first_divergent_ticks(&a.tape, &b.tape);
        return Err(format!(
            "self-determinism failure on pin {}: world={tw:?} orders={to:?} view=({} vs {}) events=({} vs {})",
            a.name,
            fmt_hex_u64(a.final_view_hash),
            fmt_hex_u64(b.final_view_hash),
            fmt_hex_u64(a.final_events_hash),
            fmt_hex_u64(b.final_events_hash),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Second behavioral fingerprint (view + events) & per-kit pin grouping (`kit01`..`kit10`)
// ---------------------------------------------------------------------------

struct KitSliceSpec {
    kit: &'static str,
    name: String,
    seed: u64,
    heroes: [HeroId; 10],
}

#[derive(Clone, Copy)]
struct KitPin {
    kit: &'static str,
    name: &'static str,
    final_tick: u32,
    world_hash: u64,
    orders_hash: u64,
    view_hash: u64,
    events_hash: u64,
}

fn build_kit_slice_specs() -> Vec<KitSliceSpec> {
    let mut by_kit: BTreeMap<&'static str, Vec<(HeroId, &'static str)>> = BTreeMap::new();
    for (i, h) in HEROES.iter().enumerate() {
        let kit = kit_name_for_hero_key(h.key)
            .unwrap_or_else(|| panic!("hero {} does not map to any kit01..kit10 bucket", h.key));
        by_kit
            .entry(kit)
            .or_default()
            .push((HeroId(i as u16), h.key));
    }
    let mut specs = Vec::with_capacity(KIT_BUCKETS.len() * 2);
    for (kit_idx, &(kit, _, _)) in KIT_BUCKETS.iter().enumerate() {
        let list = by_kit
            .get_mut(kit)
            .unwrap_or_else(|| panic!("missing heroes for {kit}"));
        list.sort_by_key(|&(_, key)| hero_module_name(key));
        let ids: Vec<HeroId> = list.iter().map(|&(id, _)| id).collect();
        assert!(
            ids.len() >= 10,
            "{kit} must contain at least 10 distinct heroes, found {}",
            ids.len()
        );
        let first_ten: [HeroId; 10] = ids[..10].try_into().expect("10 heroes");
        let second_ten: [HeroId; 10] = if ids.len() > 10 {
            pad_to_ten(ids[10..].to_vec(), &ids)
        } else {
            let mut rotated = Vec::with_capacity(10);
            rotated.extend_from_slice(&ids[5..10]);
            rotated.extend_from_slice(&ids[0..5]);
            rotated.try_into().expect("10 rotated heroes")
        };
        specs.push(KitSliceSpec {
            kit,
            name: format!("{kit}_a"),
            seed: BASE_KIT_SLICE_SEED + (kit_idx as u64) * 2,
            heroes: first_ten,
        });
        specs.push(KitSliceSpec {
            kit,
            name: format!("{kit}_b"),
            seed: BASE_KIT_SLICE_SEED + (kit_idx as u64) * 2 + 1,
            heroes: second_ten,
        });
    }
    specs
}

fn run_kit_slice(spec: &KitSliceSpec) -> PinRunOutcome {
    let opts = RunOptions {
        checkpoint_interval: 0,
        expected_tape: None,
        dump_tick: None,
        stop_after_dump: false,
    };
    let mut d = MatchDriver::new(
        &spec.name,
        spec.seed,
        HERO_SLICE_MAX_TICKS,
        spec.heroes,
        opts,
    );
    level_and_learn_slice(&mut d, spec.heroes);
    run_cast_drill(&mut d, spec.heroes);
    run_movement_and_skirmish(&mut d, spec.heroes);
    d.finish()
}

fn run_kit_slices_parallel(specs: &[KitSliceSpec]) -> Vec<PinRunOutcome> {
    let worker_cap = std::env::var("RUST_TEST_THREADS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n > 0)
        .unwrap_or_else(|| {
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1)
        });
    let workers = specs.len().min(worker_cap);
    if workers <= 1 {
        return specs.iter().map(run_kit_slice).collect();
    }
    let next = AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<std::thread::Result<PinRunOutcome>>>> = (0..specs
        .len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    let drain = || loop {
        let idx = next.fetch_add(1, Ordering::Relaxed);
        if idx >= specs.len() {
            break;
        }
        let out =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_kit_slice(&specs[idx])));
        *results[idx].lock().expect("kit result lock") = Some(out);
    };
    std::thread::scope(|scope| {
        let handles: Vec<_> = (1..workers).map(|_| scope.spawn(drain)).collect();
        drain();
        for h in handles {
            if let Err(payload) = h.join() {
                std::panic::resume_unwind(payload);
            }
        }
    });
    results
        .into_iter()
        .map(|slot| {
            match slot
                .into_inner()
                .expect("kit result lock")
                .expect("every kit slice ran")
            {
                Ok(o) => o,
                Err(payload) => std::panic::resume_unwind(payload),
            }
        })
        .collect()
}

/// Second behavioral fingerprint `(name, final_view_hash, final_events_hash)` for the 18
/// full-coverage matches. Independent of internal `StateHash` / ECS layout.
const COVERAGE_BEHAVIORAL_PINS: &[(&str, u64, u64)] = &[
    // BEGIN_COVERAGE_BEHAVIORAL_PINS
    ("heroes_00", 0x54a9_3bd5_fbf0_16c1, 0x70c0_3ca2_8ef2_eca5),
    ("heroes_01", 0xc6db_8305_6561_1529, 0xfcf6_cf20_3fe0_b2fb),
    ("heroes_02", 0x6342_d63e_92bb_b245, 0x2a58_def4_c597_b84f),
    ("heroes_03", 0x8544_5a9a_a8a9_cc92, 0x953d_8bc9_8025_9003),
    ("heroes_04", 0xfa5c_1177_8af2_ce01, 0x6dae_de64_4e81_0145),
    ("heroes_05", 0xec22_76e5_cd59_04d1, 0x2110_87bc_7e22_f265),
    ("heroes_06", 0xafe5_5bd2_30ff_650b, 0xe0e9_91ea_3168_ac77),
    ("heroes_07", 0x8956_3b6f_3b6c_b91c, 0x6389_98c5_3390_c522),
    ("heroes_08", 0xa032_bb5a_aa46_2dbf, 0x6c59_80fb_6d31_529b),
    ("heroes_09", 0x3854_ea38_648b_21b5, 0x45cf_e98f_4f8f_dee0),
    ("heroes_10", 0x2041_30b0_b8f6_4990, 0xa987_f4e3_2f61_0c19),
    ("heroes_11", 0x98fe_f5ec_0948_49c1, 0x68a2_2ef7_dbbc_a1cc),
    ("heroes_12", 0x251f_7eef_dda7_0493, 0xf0a3_78c1_d5f8_8528),
    ("heroes_13", 0xc89d_08c5_8950_1332, 0x8dce_092b_afc8_dbc3),
    ("heroes_14", 0x3c56_28d1_a9ca_ba26, 0xa696_2524_cb2e_8daa),
    ("heroes_15", 0xe588_49fe_df62_ac39, 0x6a97_6fab_1a85_124b),
    (
        "heroes_overflow_00",
        0x06e9_4bfa_171f_c84c,
        0xc392_e410_9e05_2a6a,
    ),
    (
        "objectives_all",
        0x13ae_a4f9_8afc_883d,
        0x19a8_6bd7_0d59_a1e5,
    ),
    // END_COVERAGE_BEHAVIORAL_PINS
];

/// Per-kit coverage pins (`kit01_a`..`kit10_b`): 20 isolated hero matches covering 128/128 heroes
/// with zero cross-kit hero mixing, recording both `StateHash` and behavioral `(view, events)` hashes.
const KIT_COVERAGE_PINS: &[KitPin] = &[
    // BEGIN_KIT_COVERAGE_PINS
    KitPin {
        kit: "kit01",
        name: "kit01_a",
        final_tick: 139,
        world_hash: 0x7052_a475_1312_03eb,
        orders_hash: 0x0c89_90c5_509d_1314,
        view_hash: 0xe1d1_29f9_3a38_507c,
        events_hash: 0x2cf4_4281_ed8b_7e42,
    },
    KitPin {
        kit: "kit01",
        name: "kit01_b",
        final_tick: 151,
        world_hash: 0xdbda_e4e1_c9a0_6935,
        orders_hash: 0x8a82_e9a1_e20e_c4fc,
        view_hash: 0xff70_c6c0_dc59_09be,
        events_hash: 0x5a23_a221_1ed7_4b20,
    },
    KitPin {
        kit: "kit02",
        name: "kit02_a",
        final_tick: 225,
        world_hash: 0x6a57_a190_6106_aed5,
        orders_hash: 0xafca_adc9_538c_eef6,
        view_hash: 0xf95b_9849_fc66_f2ac,
        events_hash: 0x5a9e_35b6_a321_7361,
    },
    KitPin {
        kit: "kit02",
        name: "kit02_b",
        final_tick: 137,
        world_hash: 0x2815_b822_f3fa_8181,
        orders_hash: 0x920e_ee19_6c2e_0267,
        view_hash: 0x5b3d_246f_6376_8181,
        events_hash: 0x7842_4213_da9f_16a3,
    },
    KitPin {
        kit: "kit03",
        name: "kit03_a",
        final_tick: 158,
        world_hash: 0x1d13_4c38_6f50_55b0,
        orders_hash: 0xb604_460d_e9a3_571d,
        view_hash: 0x3d1e_8e06_78a7_a3b4,
        events_hash: 0xd308_796b_0633_fb19,
    },
    KitPin {
        kit: "kit03",
        name: "kit03_b",
        final_tick: 147,
        world_hash: 0x150e_a876_e41e_ca05,
        orders_hash: 0xbd34_1376_ce79_8c34,
        view_hash: 0xc485_1f87_937f_1019,
        events_hash: 0xbdcb_4a78_fa1e_07a5,
    },
    KitPin {
        kit: "kit04",
        name: "kit04_a",
        final_tick: 234,
        world_hash: 0x727b_c20c_e8fc_8a0d,
        orders_hash: 0xdf04_17e9_bb49_bd40,
        view_hash: 0x9099_69ad_2378_8f0d,
        events_hash: 0xa5c2_86f0_9e29_fa99,
    },
    KitPin {
        kit: "kit04",
        name: "kit04_b",
        final_tick: 146,
        world_hash: 0xbcd4_c549_04c4_0436,
        orders_hash: 0xeac5_328e_87fe_45d2,
        view_hash: 0xb30a_f568_5f22_9802,
        events_hash: 0x8df3_811f_a687_a083,
    },
    KitPin {
        kit: "kit05",
        name: "kit05_a",
        final_tick: 207,
        world_hash: 0xf185_1d44_fb50_9148,
        orders_hash: 0x99d3_fb22_507f_4d39,
        view_hash: 0xe782_03dd_9c47_3ba5,
        events_hash: 0xbe10_0f47_f7fa_7d6e,
    },
    KitPin {
        kit: "kit05",
        name: "kit05_b",
        final_tick: 163,
        world_hash: 0xc692_b397_c895_d4ed,
        orders_hash: 0x586b_57ac_e72f_9248,
        view_hash: 0x84ad_e752_bffc_e0cd,
        events_hash: 0x9349_83cf_28eb_7d2e,
    },
    KitPin {
        kit: "kit06",
        name: "kit06_a",
        final_tick: 222,
        world_hash: 0xee55_0473_6f1f_2338,
        orders_hash: 0x3fc1_21e8_eeb2_dfbb,
        view_hash: 0x8a7a_035b_a941_ad5a,
        events_hash: 0x7184_f123_c468_1bec,
    },
    KitPin {
        kit: "kit06",
        name: "kit06_b",
        final_tick: 188,
        world_hash: 0xe8ac_34fb_fe0d_2253,
        orders_hash: 0xe1af_3042_f1f1_a04f,
        view_hash: 0xea34_4e32_d87e_4dbd,
        events_hash: 0x7bf0_fa7d_21fb_8bf0,
    },
    KitPin {
        kit: "kit07",
        name: "kit07_a",
        final_tick: 134,
        world_hash: 0x87c7_43ea_e80a_dd82,
        orders_hash: 0x326f_994a_8124_023f,
        view_hash: 0xb248_9d8f_f1ba_feb9,
        events_hash: 0xd03e_d0c3_4b04_4a84,
    },
    KitPin {
        kit: "kit07",
        name: "kit07_b",
        final_tick: 222,
        world_hash: 0xd6b6_b8aa_8ce7_03f4,
        orders_hash: 0xfcc8_f50b_0ae1_5aa4,
        view_hash: 0xf695_f4ec_708e_d240,
        events_hash: 0x7e93_ff26_10cf_2d35,
    },
    KitPin {
        kit: "kit08",
        name: "kit08_a",
        final_tick: 227,
        world_hash: 0xe729_7431_d891_dbe8,
        orders_hash: 0xbfea_ace0_375c_3a4c,
        view_hash: 0xa444_b0fa_fe86_5a6b,
        events_hash: 0x0f5e_19c4_b41f_ab78,
    },
    KitPin {
        kit: "kit08",
        name: "kit08_b",
        final_tick: 251,
        world_hash: 0xab5d_ff0b_e895_7d67,
        orders_hash: 0xca5b_60f0_0581_46b9,
        view_hash: 0x27ee_fb35_0233_1a8b,
        events_hash: 0x4c70_e9bf_6e22_ca15,
    },
    KitPin {
        kit: "kit09",
        name: "kit09_a",
        final_tick: 138,
        world_hash: 0xff79_a8d9_d0c2_81c2,
        orders_hash: 0xf940_1f0b_3d3b_9024,
        view_hash: 0x82ad_8f48_b903_3abb,
        events_hash: 0x716e_acba_9304_0f5a,
    },
    KitPin {
        kit: "kit09",
        name: "kit09_b",
        final_tick: 222,
        world_hash: 0x36e8_6c03_d733_733f,
        orders_hash: 0x1f35_875a_ef76_c73b,
        view_hash: 0x795f_1949_130b_ca8b,
        events_hash: 0xce7d_e6c5_d539_29f4,
    },
    KitPin {
        kit: "kit10",
        name: "kit10_a",
        final_tick: 204,
        world_hash: 0x2ab0_a750_72b7_4c25,
        orders_hash: 0x8662_ba3a_2805_27cf,
        view_hash: 0xd740_1229_8c64_adeb,
        events_hash: 0xd2e1_e35b_7ca6_9a5c,
    },
    KitPin {
        kit: "kit10",
        name: "kit10_b",
        final_tick: 203,
        world_hash: 0xdd48_7a00_10ed_53dd,
        orders_hash: 0xba70_ccbb_d6fc_e9e0,
        view_hash: 0xb1e0_13ad_5741_f425,
        events_hash: 0x1f09_23e5_8dda_d256,
    },
    // END_KIT_COVERAGE_PINS
];

// ---------------------------------------------------------------------------
// Standard-gate entrypoint (`tools/gate`: group game_determinism, or `tools/pins.py`)
// ---------------------------------------------------------------------------

#[test]
fn full_coverage_determinism_pins() {
    let env_path = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let pin_file = env_path("DOTAOSS_COVERAGE_PIN_FILE").unwrap_or_else(default_manifest_path);
    let tape_dir = env_path("DOTAOSS_COVERAGE_TAPE_DIR");
    let dump_tape_dir = env_path("DOTAOSS_COVERAGE_DUMP_TAPE_DIR");
    let record_token = env_path("DOTAOSS_COVERAGE_RECORD_TOKEN");
    let record = std::env::var("DOTAOSS_COVERAGE_RECORD_PIN").as_deref() == Ok("1");
    let strict_verify = std::env::var("DOTAOSS_COVERAGE_VERIFY").as_deref() == Ok("1");
    let pin_filter = std::env::var("DOTAOSS_COVERAGE_PIN")
        .ok()
        .filter(|v| !v.is_empty());
    let dump_tick = std::env::var("DOTAOSS_COVERAGE_DUMP_TICK")
        .ok()
        .filter(|v| !v.is_empty())
        .map(|v| v.parse::<u32>().expect("DOTAOSS_COVERAGE_DUMP_TICK u32"));
    let stop_after_dump = std::env::var("DOTAOSS_COVERAGE_STOP_AFTER_DUMP").as_deref() == Ok("1");
    let behavioral_only = std::env::var("DOTAOSS_COVERAGE_BEHAVIORAL_ONLY").as_deref() == Ok("1");
    let print_behavioral = std::env::var("DOTAOSS_PRINT_BEHAVIORAL_PINS").as_deref() == Ok("1");

    // P2-6 & P2-D: In strict verify mode (standard gate & extended gate), refuse every filter,
    // record, or early-stop override so verification is unconditionally fail-closed.
    if strict_verify {
        assert!(
            !record,
            "DOTAOSS_COVERAGE_RECORD_PIN=1 is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
        assert!(
            pin_filter.is_none(),
            "DOTAOSS_COVERAGE_PIN is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
        assert!(
            !stop_after_dump,
            "DOTAOSS_COVERAGE_STOP_AFTER_DUMP=1 is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
        assert!(
            !behavioral_only,
            "DOTAOSS_COVERAGE_BEHAVIORAL_ONLY=1 is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
        assert!(
            !print_behavioral,
            "DOTAOSS_PRINT_BEHAVIORAL_PINS=1 is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
    }
    if stop_after_dump {
        assert!(
            dump_tick.is_some(),
            "DOTAOSS_COVERAGE_STOP_AFTER_DUMP=1 requires explicit DOTAOSS_COVERAGE_DUMP_TICK=<T>"
        );
    }

    let specs = build_hero_slice_specs();

    if record {
        assert!(
            pin_filter.is_none(),
            "DOTAOSS_COVERAGE_PIN cannot be set in record mode (must record full manifest)"
        );
        consume_record_token(record_token.as_deref())
            .expect("valid one-shot DOTAOSS_COVERAGE_RECORD_TOKEN");

        let (run1, _) =
            run_selected_pins(&specs, None, None, None, dump_tick, false).expect("record run 1");
        let (run2, _) =
            run_selected_pins(&specs, None, None, None, None, false).expect("record run 2");
        assert_eq!(run1.len(), run2.len());
        for (a, b) in run1.iter().zip(&run2) {
            assert_runs_bit_exact(a, b).expect("bit-exact self-determinism in record mode");
        }
        let coverage = build_aggregate_coverage(&run1).expect("zero-gap full coverage");
        let entries: Vec<PinManifestEntry> = run1
            .iter()
            .map(|o| outcome_to_manifest_entry(o, CHECKPOINT_INTERVAL))
            .collect();
        let agg_hash = fmt_hex_u64(aggregate_pins_hash(&entries));
        let doc = CoveragePinDocument {
            schema_version: PIN_SCHEMA_VERSION,
            checkpoint_interval: CHECKPOINT_INTERVAL,
            coverage,
            pins: entries,
        };
        save_manifest(&pin_file, &doc).expect("save coverage pin manifest");
        if let Some(dir) = dump_tape_dir.as_deref() {
            fs::create_dir_all(dir).expect("create dump tape dir");
            for o in &run1 {
                write_tape(&dir.join(format!("{}.bin", o.name)), &o.tape).expect("write tape");
            }
        }
        for o in &run1 {
            println!(
                "coverage_pin [record] {:<18} ticks={:<4} orders={:<4} world={} orders_hash={}",
                o.name,
                o.final_tick,
                o.total_orders,
                fmt_hex_u64(o.final_world_hash),
                fmt_hex_u64(o.final_orders_hash)
            );
        }
        println!(
            "coverage_summary heroes={}/{} cast={}/{} bought={}/{} used={} neutral_artifacts={} neutral_enchantments={} gameplay_items={} legacy_items={} retired={} objectives={}",
            doc.coverage.heroes_count,
            HERO_COUNT,
            doc.coverage.heroes_cast_count,
            HERO_COUNT,
            doc.coverage.items_bought_count,
            sold_items().count(),
            doc.coverage.items_used_count,
            doc.coverage.neutral_artifacts_count,
            doc.coverage.neutral_enchantments_count,
            doc.coverage.objective_and_gameplay_items_count,
            doc.coverage.legacy_unbuyable_items_count,
            doc.coverage.retired_items_count,
            doc.coverage.objectives_count,
        );
        println!("BEGIN_BEHAVIORAL_PINS");
        for o in &run1 {
            println!(
                "{}",
                format_behavioral_pin_entry(&o.name, o.final_view_hash, o.final_events_hash)
            );
        }
        println!("END_BEHAVIORAL_PINS");
        println!("COVERAGE-PINS-RECORDED {agg_hash}");
        return;
    }

    // Verify mode
    let doc = load_manifest(&pin_file).expect("load coverage determinism pin manifest");
    let (outcomes, tape_info) = run_selected_pins(
        &specs,
        pin_filter.as_deref(),
        tape_dir.as_deref(),
        Some(&doc),
        dump_tick,
        stop_after_dump,
    )
    .expect("run coverage pins");

    if let Some(dir) = dump_tape_dir.as_deref() {
        fs::create_dir_all(dir).expect("create dump tape dir");
        for o in &outcomes {
            write_tape(&dir.join(format!("{}.bin", o.name)), &o.tape).expect("dump tape");
        }
    }
    if outcomes.iter().any(|o| o.stopped_after_dump) {
        return;
    }

    let mut failures = Vec::new();
    for o in &outcomes {
        println!(
            "coverage_pin [verify] {:<18} ticks={:<4} orders={:<4} world={} orders_hash={} view={} events={}",
            o.name,
            o.final_tick,
            o.total_orders,
            fmt_hex_u64(o.final_world_hash),
            fmt_hex_u64(o.final_orders_hash),
            fmt_hex_u64(o.final_view_hash),
            fmt_hex_u64(o.final_events_hash),
        );
        if !behavioral_only {
            let Some(exp_pin) = doc.pins.iter().find(|p| p.name == o.name) else {
                failures.push(format!("pin {} missing from committed manifest", o.name));
                continue;
            };
            let (exp_tape, tape_warn) = tape_info.get(&o.name).map_or((None, None), |info| {
                (info.entries.as_deref(), info.warning.as_deref())
            });
            if let Err(report) = verify_pin_outcome(exp_pin, o, exp_tape, tape_warn) {
                failures.push(report);
            }
        }
        if !print_behavioral {
            match COVERAGE_BEHAVIORAL_PINS
                .iter()
                .find(|&&(name, _, _)| name == o.name)
            {
                None => failures.push(format!(
                    "behavioral pin missing for {} (view={}, events={})",
                    o.name,
                    fmt_hex_u64(o.final_view_hash),
                    fmt_hex_u64(o.final_events_hash)
                )),
                Some(&(_, exp_view, exp_events)) => {
                    if o.final_view_hash != exp_view || o.final_events_hash != exp_events {
                        failures.push(format!(
                            "BEHAVIORAL FINGERPRINT CHANGED for {}: view {} -> {}, events {} -> {}",
                            o.name,
                            fmt_hex_u64(exp_view),
                            fmt_hex_u64(o.final_view_hash),
                            fmt_hex_u64(exp_events),
                            fmt_hex_u64(o.final_events_hash),
                        ));
                    }
                }
            }
        }
    }
    if print_behavioral {
        println!("BEGIN_BEHAVIORAL_PINS");
        for o in &outcomes {
            println!(
                "{}",
                format_behavioral_pin_entry(&o.name, o.final_view_hash, o.final_events_hash)
            );
        }
        println!("END_BEHAVIORAL_PINS");
    }
    if !failures.is_empty() {
        panic!("{}", failures.join("\n"));
    }

    if let Some(single) = pin_filter {
        if behavioral_only {
            println!(
                "COVERAGE-BEHAVIORAL-PIN-VERIFIED {} {}",
                single,
                fmt_hex_u64(outcomes[0].final_view_hash)
            );
        } else {
            println!(
                "COVERAGE-PIN-VERIFIED {} {}",
                single,
                fmt_hex_u64(outcomes[0].final_world_hash)
            );
        }
        return;
    }

    // Full verify: zero-gap coverage + cross-check committed manifest coverage block (P2-2)!
    let cov = build_aggregate_coverage(&outcomes).expect("zero-gap full coverage");
    assert_eq!(
        doc.pins.len(),
        outcomes.len(),
        "committed pin count must match executed pin count"
    );
    assert_eq!(
        doc.coverage, cov,
        "committed manifest coverage block disagrees with recomputed run coverage"
    );

    // P2-9: Double-check bit-exact self-determinism on BOTH heroes_00 AND objectives_all!
    // Run sequentially on the calling thread (already dirtied by the main sweep) so any
    // thread-local or cross-match state carry-over surfaces deterministically.
    let rerun_opts = RunOptions {
        checkpoint_interval: doc.checkpoint_interval,
        expected_tape: None,
        dump_tick: None,
        stop_after_dump: false,
    };
    let rerun_hero = run_hero_slice(0, &specs[0], rerun_opts);
    assert_runs_bit_exact(&outcomes[0], &rerun_hero).expect("heroes_00 bit-exact self-determinism");
    let rerun_obj = run_objectives_pin(rerun_opts);
    let obj_outcome = outcomes
        .iter()
        .find(|o| o.name == "objectives_all")
        .expect("objectives_all outcome");
    assert_runs_bit_exact(obj_outcome, &rerun_obj)
        .expect("objectives_all bit-exact self-determinism");

    println!(
        "coverage_summary heroes={}/{} cast={}/{} bought={}/{} used={} neutral_artifacts={} neutral_enchantments={} gameplay_items={} legacy_items={} retired={} objectives={}",
        cov.heroes_count,
        HERO_COUNT,
        cov.heroes_cast_count,
        HERO_COUNT,
        cov.items_bought_count,
        sold_items().count(),
        cov.items_used_count,
        cov.neutral_artifacts_count,
        cov.neutral_enchantments_count,
        cov.objective_and_gameplay_items_count,
        cov.legacy_unbuyable_items_count,
        cov.retired_items_count,
        cov.objectives_count,
    );
    if behavioral_only {
        let beh_hash = fmt_hex_u64(aggregate_behavioral_hash(&outcomes));
        println!("COVERAGE-BEHAVIORAL-VERIFIED {beh_hash}");
    } else {
        let agg_hash = fmt_hex_u64(aggregate_pins_hash(&doc.pins));
        println!("COVERAGE-PINS-VERIFIED {agg_hash}");
    }
}

#[test]
fn per_kit_coverage_determinism_pins() {
    let strict_verify = std::env::var("DOTAOSS_COVERAGE_VERIFY").as_deref() == Ok("1");
    let record = std::env::var("DOTAOSS_COVERAGE_RECORD_PIN").as_deref() == Ok("1");
    let kit_record_token = std::env::var_os("DOTAOSS_KIT_RECORD_TOKEN")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let kit_filter = std::env::var("DOTAOSS_KIT_PIN")
        .ok()
        .filter(|v| !v.is_empty());
    let behavioral_only = std::env::var("DOTAOSS_COVERAGE_BEHAVIORAL_ONLY").as_deref() == Ok("1");
    let print_kit_pins = std::env::var("DOTAOSS_PRINT_KIT_PINS").as_deref() == Ok("1");

    if strict_verify {
        assert!(
            !record,
            "DOTAOSS_COVERAGE_RECORD_PIN=1 is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
        assert!(
            kit_filter.is_none(),
            "DOTAOSS_KIT_PIN is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
        assert!(
            !behavioral_only,
            "DOTAOSS_COVERAGE_BEHAVIORAL_ONLY=1 is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
        assert!(
            !print_kit_pins,
            "DOTAOSS_PRINT_KIT_PINS=1 is forbidden when DOTAOSS_COVERAGE_VERIFY=1"
        );
    }

    let all_specs = build_kit_slice_specs();
    let specs: Vec<KitSliceSpec> = match kit_filter.as_deref() {
        Some(f) => {
            assert!(
                !record,
                "DOTAOSS_KIT_PIN cannot be set in record mode (must record all 10 kits)"
            );
            let matched: Vec<_> = all_specs
                .into_iter()
                .filter(|s| s.kit == f || s.name == f)
                .collect();
            assert!(
                !matched.is_empty(),
                "unknown DOTAOSS_KIT_PIN {f:?}; expected kit01..kit10 or kitXX_a/b"
            );
            matched
        }
        None => all_specs,
    };

    if record {
        consume_record_token(kit_record_token.as_deref())
            .expect("valid one-shot DOTAOSS_KIT_RECORD_TOKEN");
    }

    let outcomes = run_kit_slices_parallel(&specs);
    if record || print_kit_pins {
        // Verify bit-exact self-determinism before emitting committed constants.
        let rerun = run_kit_slices_parallel(&specs);
        for (a, b) in outcomes.iter().zip(&rerun) {
            assert_runs_bit_exact(a, b).expect("per-kit slices must be bit-exact across runs");
        }
        println!("BEGIN_KIT_PINS");
        for (spec, o) in specs.iter().zip(&outcomes) {
            println!(
                "    KitPin {{\n        kit: {:?},\n        name: {:?},\n        final_tick: {},\n        world_hash: {},\n        orders_hash: {},\n        view_hash: {},\n        events_hash: {},\n    }},",
                spec.kit,
                o.name,
                o.final_tick,
                fmt_rust_hex_u64(o.final_world_hash),
                fmt_rust_hex_u64(o.final_orders_hash),
                fmt_rust_hex_u64(o.final_view_hash),
                fmt_rust_hex_u64(o.final_events_hash),
            );
        }
        println!("END_KIT_PINS");
        if record {
            let kit_agg = fmt_hex_u64(aggregate_kit_pins_hash(&outcomes));
            println!("KIT-PINS-RECORDED {kit_agg}");
        }
        return;
    }

    let mut failures = Vec::new();
    let mut all_spawned = BTreeSet::new();
    let mut all_moved = BTreeSet::new();
    let mut all_cast = BTreeSet::new();
    let mut all_acted = BTreeSet::new();

    for (spec, o) in specs.iter().zip(&outcomes) {
        all_spawned.extend(&o.cov.heroes_spawned);
        all_moved.extend(&o.cov.heroes_moved);
        all_cast.extend(&o.cov.heroes_cast);
        all_acted.extend(&o.cov.heroes_acted);

        let Some(exp) = KIT_COVERAGE_PINS.iter().find(|p| p.name == o.name) else {
            failures.push(format!(
                "missing committed KitPin for {} ({})",
                o.name, spec.kit
            ));
            continue;
        };
        assert_eq!(
            exp.kit, spec.kit,
            "committed KitPin kit bucket mismatch for {}",
            o.name
        );
        let world_diff = !behavioral_only
            && (o.final_tick != exp.final_tick
                || o.final_world_hash != exp.world_hash
                || o.final_orders_hash != exp.orders_hash);
        let behavior_diff =
            o.final_view_hash != exp.view_hash || o.final_events_hash != exp.events_hash;
        if world_diff || behavior_diff {
            failures.push(format!(
                "kit pin {} ({}) shifted: tick {}->{}, world {}->{}, orders {}->{}, view {}->{}, events {}->{}",
                o.name,
                spec.kit,
                exp.final_tick,
                o.final_tick,
                fmt_hex_u64(exp.world_hash),
                fmt_hex_u64(o.final_world_hash),
                fmt_hex_u64(exp.orders_hash),
                fmt_hex_u64(o.final_orders_hash),
                fmt_hex_u64(exp.view_hash),
                fmt_hex_u64(o.final_view_hash),
                fmt_hex_u64(exp.events_hash),
                fmt_hex_u64(o.final_events_hash),
            ));
        }
    }
    if !failures.is_empty() {
        panic!("{}", failures.join("\n"));
    }

    if kit_filter.is_none() {
        let all_heroes: BTreeSet<HeroId> = (0..HERO_COUNT).map(|i| HeroId(i as u16)).collect();
        for (label, seen) in [
            ("spawned", &all_spawned),
            ("moved", &all_moved),
            ("cast", &all_cast),
            ("acted", &all_acted),
        ] {
            assert_eq!(
                seen, &all_heroes,
                "per-kit slices must cover all {HERO_COUNT} heroes ({label})"
            );
        }
        if behavioral_only {
            let beh_hash = fmt_hex_u64(aggregate_behavioral_hash(&outcomes));
            println!("KIT-BEHAVIORAL-VERIFIED {beh_hash}");
        } else {
            let kit_agg = fmt_hex_u64(aggregate_kit_pins_hash(&outcomes));
            println!("KIT-PINS-VERIFIED {kit_agg}");
        }
    }
}

// ---------------------------------------------------------------------------
// Offline NON-IGNORED unit tests (run in tools/gate)
// ---------------------------------------------------------------------------

mod offline_tests {
    use super::*;

    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct ScratchDir(PathBuf);
    impl ScratchDir {
        fn new(label: &str) -> Self {
            let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "dotaoss_cov_det_{label}_{}_{seq}",
                std::process::id()
            ));
            if dir.exists() {
                fs::remove_dir_all(&dir).expect("clean stale scratch dir");
            }
            fs::create_dir_all(&dir).expect("mkdir scratch");
            Self(dir)
        }
    }
    impl Drop for ScratchDir {
        fn drop(&mut self) {
            if fs::remove_dir_all(&self.0).is_err() {}
        }
    }

    #[test]
    fn dwtape01_roundtrip_and_corruption_rejected() {
        let tmp = ScratchDir::new("tape");
        let path = tmp.0.join("pin.bin");
        let entries = vec![(0x11, 0xaa), (0x22, 0xbb), (0x33, 0xcc)];
        write_tape(&path, &entries).expect("write tape");
        let loaded = read_tape(&path).expect("read tape");
        assert_eq!(loaded.entries, entries);
        assert_eq!(loaded.final_world_hash, 0x33);
        assert_eq!(loaded.final_orders_hash, 0xcc);

        let mut bytes = fs::read(&path).expect("read raw");
        *bytes.last_mut().expect("non-empty") ^= 0x01;
        fs::write(&path, &bytes).expect("corrupt");
        let err = read_tape(&path).expect_err("corrupt tape must fail");
        assert!(err.contains("checksum"), "got: {err}");
    }

    #[test]
    fn record_token_fail_closed_and_consumed_once() {
        assert!(consume_record_token(None).is_err());
        let tmp = ScratchDir::new("token");
        let tok = tmp.0.join("once.tok");
        fs::write(&tok, b"1").expect("write token");
        consume_record_token(Some(&tok)).expect("first consume succeeds");
        assert!(!tok.exists(), "token must be deleted upon consumption");
        consume_record_token(Some(&tok)).expect_err("second consume must fail");
    }

    #[test]
    fn first_divergent_ticks_distinguishes_world_and_orders() {
        let a = [(1, 10), (2, 20), (3, 30), (4, 40)];
        let b_world = [(1, 10), (2, 20), (99, 30), (4, 40)];
        assert_eq!(first_divergent_ticks(&a, &b_world), (Some(2), None));

        let b_orders = [(1, 10), (2, 21), (99, 31), (4, 41)];
        assert_eq!(first_divergent_ticks(&a, &b_orders), (Some(2), Some(1)));

        assert_eq!(first_divergent_ticks(&a, &a), (None, None));
    }

    #[test]
    fn stable_key_hash_partitions_cover_every_hero_and_sold_item() {
        let specs = build_hero_slice_specs();
        let mut seen_heroes = BTreeSet::new();
        let mut seen_sold = BTreeSet::new();
        for s in &specs {
            let distinct: BTreeSet<_> = s.heroes.into_iter().collect();
            assert_eq!(
                distinct.len(),
                10,
                "slice {} must have 10 distinct heroes",
                s.name
            );
            seen_heroes.extend(s.heroes);
            for list in s.non_recipe_per_seat.iter().chain(s.recipe_per_seat.iter()) {
                seen_sold.extend(list.iter().copied());
            }
        }
        assert_eq!(seen_heroes.len(), HERO_COUNT);
        let expected_sold: BTreeSet<ItemId> = sold_items().collect();
        assert_eq!(seen_sold, expected_sold);
    }

    #[test]
    fn legacy_unbuyables_guard_passes_against_current_registry() {
        let sold: BTreeSet<ItemId> = sold_items().collect();
        let arts = all_neutral_artifacts();
        let enchs = all_neutral_enchantments();
        let legacy = validate_legacy_unbuyables(&sold, &arts, &enchs).expect("legacy guard");
        assert_eq!(legacy.len(), LEGACY_UNBUYABLE_KEYS.len());
    }

    #[test]
    fn manifest_rejects_unknown_fields_and_bad_schema_version() {
        let bad_ver = r#"{"schema_version":99,"checkpoint_interval":100,"coverage":{},"pins":[]}"#;
        assert!(parse_manifest_json(bad_ver).is_err());

        let unknown = r#"{"schema_version":1,"extra":true,"checkpoint_interval":100,"coverage":{},"pins":[]}"#;
        assert!(parse_manifest_json(unknown).is_err());
    }

    #[test]
    fn short_coverage_match_is_bit_exact_across_two_runs() {
        let specs = build_hero_slice_specs();
        let opts = RunOptions {
            checkpoint_interval: 10,
            expected_tape: None,
            dump_tick: None,
            stop_after_dump: false,
        };
        let run = || {
            let mut d = MatchDriver::new("mini_det", 0x1234_5678, 200, specs[0].heroes, opts);
            d.submit_cheat(SlotId::of::<0>(), None, Cheat::StartGame);
            for s in 0..10u8 {
                d.submit_cheat(
                    SlotId::new(s).expect("slot fits"),
                    None,
                    Cheat::Gold {
                        amount: dotaoss_proto::CheatGold::of::<5000>(),
                    },
                );
            }
            d.step_n(2);
            d.submit_order(
                SlotId::of::<0>(),
                None,
                Order::Buy {
                    item: ItemId::BOOTS,
                },
            );
            d.submit_order(
                SlotId::of::<0>(),
                None,
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(5000, 5000)),
                },
            );
            d.step_n(25);
            d.finish()
        };
        let a = run();
        let b = run();
        assert_runs_bit_exact(&a, &b).expect("short coverage slice must be bit-exact");
        assert!(a.cov.items_bought.contains(&ItemId::BOOTS));
    }

    #[test]
    fn behavioral_fingerprint_is_deterministic_and_sensitive_to_observable_shifts() {
        let specs = build_hero_slice_specs();
        let opts = RunOptions {
            checkpoint_interval: 10,
            expected_tape: None,
            dump_tick: None,
            stop_after_dump: false,
        };
        let run = |extra_gold: bool, move_x: i32| {
            let mut d = MatchDriver::new("beh_probe", 0x5555_0001, 200, specs[0].heroes, opts);
            d.submit_cheat(SlotId::of::<0>(), None, Cheat::StartGame);
            for s in 0..10u8 {
                d.submit_cheat(
                    SlotId::new(s).expect("slot fits"),
                    None,
                    Cheat::Gold {
                        amount: dotaoss_proto::CheatGold::of::<5000>(),
                    },
                );
            }
            if extra_gold {
                d.submit_cheat(
                    SlotId::of::<0>(),
                    None,
                    Cheat::Gold {
                        amount: dotaoss_proto::CheatGold::of::<1>(),
                    },
                );
            }
            d.step_n(2);
            d.submit_order(
                SlotId::of::<0>(),
                None,
                Order::Buy {
                    item: ItemId::BOOTS,
                },
            );
            d.submit_order(
                SlotId::of::<0>(),
                None,
                Order::Move {
                    target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(move_x, 5000)),
                },
            );
            d.step_n(15);
            d.finish()
        };

        let base_a = run(false, 5000);
        let base_b = run(false, 5000);
        assert_runs_bit_exact(&base_a, &base_b)
            .expect("behavioral fingerprint must be deterministic");
        assert_ne!(base_a.final_view_hash, FNV_OFFSET);
        assert_ne!(base_a.final_events_hash, FNV_OFFSET);

        let shifted_gold = run(true, 5000);
        assert_ne!(
            base_a.final_view_hash, shifted_gold.final_view_hash,
            "observable +1 gold shift must move view_hash"
        );

        let shifted_pos = run(false, 5200);
        assert_ne!(
            base_a.final_view_hash, shifted_pos.final_view_hash,
            "observable position shift must move view_hash"
        );

        // Mutating SideFacts (illusion owners or enemy ability bars) must also move view_hash.
        let view = WorldView::default();
        let clean_facts = SideFacts::default();
        let mut h_clean = FNV_OFFSET;
        fold_view_hash(&mut h_clean, 10, &view, &clean_facts);

        let mut mutated_images = SideFacts::default();
        mutated_images
            .images
            .push((EntityId::new(1, 1), EntityId::new(2, 1)));
        let mut h_images = FNV_OFFSET;
        fold_view_hash(&mut h_images, 10, &view, &mutated_images);
        assert_ne!(
            h_clean, h_images,
            "SideFacts illusion-owner mutation must move view_hash"
        );

        let mut mutated_bars = SideFacts::default();
        mutated_bars
            .enemy_bars
            .push((EntityId::new(1, 1), vec![AbilityId::BERSERKERS_CALL]));
        let mut h_bars = FNV_OFFSET;
        fold_view_hash(&mut h_bars, 10, &view, &mutated_bars);
        assert_ne!(
            h_clean, h_bars,
            "SideFacts enemy-bar mutation must move view_hash"
        );
    }

    #[test]
    fn per_kit_buckets_partition_all_heroes_without_cross_kit_leakage() {
        let specs = build_kit_slice_specs();
        assert_eq!(specs.len(), KIT_BUCKETS.len() * 2);

        let mut covered_heroes = BTreeSet::new();
        let mut by_kit: BTreeMap<&str, BTreeSet<HeroId>> = BTreeMap::new();
        for spec in &specs {
            let distinct: BTreeSet<HeroId> = spec.heroes.into_iter().collect();
            assert_eq!(
                distinct.len(),
                10,
                "kit slice {} must contain 10 distinct heroes",
                spec.name
            );
            for hero in spec.heroes {
                let key = hero_def(hero).expect("hero def").key;
                assert_eq!(
                    kit_name_for_hero_key(key),
                    Some(spec.kit),
                    "hero {key} leaked into kit slice {}",
                    spec.name
                );
                covered_heroes.insert(hero);
                by_kit.entry(spec.kit).or_default().insert(hero);
            }
        }
        assert_eq!(covered_heroes.len(), HERO_COUNT);
        // Verify kit buckets are pairwise disjoint.
        let kits: Vec<&str> = by_kit.keys().copied().collect();
        for i in 0..kits.len() {
            for j in (i + 1)..kits.len() {
                assert!(
                    by_kit[kits[i]].is_disjoint(&by_kit[kits[j]]),
                    "kits {} and {} overlap",
                    kits[i],
                    kits[j]
                );
            }
        }
    }
}
