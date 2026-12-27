//! Deterministic 5v5 Workshop bot match world-hash pin, `DWTAPE01` per-tick
//! `(world_hash, orders_hash)` tape, and exact-first-tick divergence reporting.
//!
//! Offline unit tests always run in `tools/gate`.
//! The ignored 5v5 top-2 Workshop test runs via `tools/pins.py`: a prefix in `tools/gate extended`, whole in `tools/gate full`.

#[path = "support/mod.rs"]
mod support;

use dotaoss_world::LocalMatchKits as _;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use dotaoss_bot_sdk::{
    BotSession,
    orders::{Delivery, delivery},
};
use dotaoss_client::{MatchStatic, SessionOptions};
use dotaoss_lua::{BotSeat, Keys, Limits, LuaTeam, ModuleBank, ModuleName};
use dotaoss_proto::{HeroId, OutgoingOrder, Pick, ServerMsg, SlotId, Team, encode_frame_to_vec};
use dotaoss_world::{
    Event as GameEvent,
    local::{LocalMatch, LocalMessage},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(all(feature = "native", target_os = "linux"))]
use {
    dotaoss_client::Lobby,
    dotaoss_core::{Catalogue, DOTA_ID, rules_for},
    dotaoss_lua::SCRIPT_LIMITS,
    dotaoss_lua::native::{
        DEFAULT_INITIALIZATION_FUEL, HeroSelection, NativeConfig, NativeTeam, load_modules,
    },
    dotaoss_proto::{LobbySlot, Role, RulePreset, TickMode},
    dotaoss_world::{MatchConfig, OrderDelay},
    std::collections::BTreeSet,
};

const PIN_SCHEMA_VERSION: u32 = 1;
const PACK_DIGEST_DOMAIN: &[u8] = b"dotaoss-workshop-pack-sha256/v1\n";
const TAPE_MAGIC: &[u8; 8] = b"DWTAPE01";
const TAPE_VERSION: u32 = 1;
const TAPE_HEADER_LEN: usize = 40;
const TAPE_ENTRY_LEN: usize = 16;
const MAX_PACK_ENTRIES: usize = 16_384;
const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
const DIVERGENCE_BANNER: &str = "DETERMINISM PIN CHANGED — REPORT OLD->NEW HASH, FIRST DIVERGENT TICK, AND ROOT CAUSE TO OWNER BEFORE RE-PINNING!";

static ATOMIC_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

type FlatOrder = (usize, OutgoingOrder);

fn fnv_update(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash = (*hash ^ u64::from(b)).wrapping_mul(FNV_PRIME);
    }
}

fn fmt_hex_u64(v: u64) -> String {
    format!("0x{v:016x}")
}

fn parse_hex_u64(raw: &str) -> Result<u64, String> {
    let hex = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .ok_or_else(|| format!("expected 0x-prefixed hex hash, got {raw:?}"))?;
    if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("invalid hex hash {raw:?}"));
    }
    u64::from_str_radix(hex, 16).map_err(|e| format!("invalid hex hash {raw:?}: {e}"))
}

/// Validates and consumes the one-shot token file required for `DOTAOSS_WORKSHOP_RECORD_PIN=1`
/// so a leaked shell environment variable can never silently re-record the committed pin.
fn consume_record_token(path: Option<&Path>) -> Result<(), String> {
    let Some(p) = path.filter(|p| !p.as_os_str().is_empty()) else {
        return Err(
            "DOTAOSS_WORKSHOP_RECORD_PIN=1 requires a one-shot token file in \
             DOTAOSS_WORKSHOP_RECORD_TOKEN (use `tools/pins.py record workshop`; \
             refusing to silently re-record)"
                .to_owned(),
        );
    };
    let meta = fs::symlink_metadata(p).map_err(|e| {
        format!(
            "DOTAOSS_WORKSHOP_RECORD_TOKEN {} is missing or unreadable ({e}); \
             one-shot token already consumed or invalid (refusing to record)",
            p.display()
        )
    })?;
    if !meta.file_type().is_file() {
        return Err(format!(
            "DOTAOSS_WORKSHOP_RECORD_TOKEN {} must be a regular file (refusing to record)",
            p.display()
        ));
    }
    fs::remove_file(p).map_err(|e| {
        format!(
            "failed consuming one-shot DOTAOSS_WORKSHOP_RECORD_TOKEN {}: {e}",
            p.display()
        )
    })
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {e}", parent.display()))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("tmp");
    let seq = ATOMIC_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{name}.tmp.{}.{seq}", std::process::id()));
    if let Err(e) = fs::write(&tmp, bytes).and_then(|()| fs::rename(&tmp, path)) {
        drop(fs::remove_file(&tmp));
        return Err(format!("atomic write {}: {e}", path.display()));
    }
    Ok(())
}

fn hash_picks(picks: &[Pick]) -> u64 {
    let mut h = FNV_OFFSET;
    fnv_update(&mut h, b"dotaoss-workshop-picks/v1");
    fnv_update(&mut h, &(picks.len() as u32).to_le_bytes());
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

fn fold_tick_orders(hash: &mut u64, tick: u32, seat_orders: &[Vec<OutgoingOrder>]) {
    for (seat, orders) in seat_orders.iter().enumerate() {
        if orders.is_empty() {
            continue;
        }
        fnv_update(hash, &tick.to_le_bytes());
        fnv_update(hash, &[seat as u8]);
        fnv_update(hash, &(orders.len() as u32).to_le_bytes());
        for order in orders {
            let enc = encode_frame_to_vec(&order.clone().message()).expect("order encodes");
            fnv_update(hash, &(enc.len() as u32).to_le_bytes());
            fnv_update(hash, &enc);
        }
    }
}

// ---------------------------------------------------------------------------
// Canonical pack content digest (bounded recursion, matches native/files.rs)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct PackDigest {
    lua_file_count: usize,
    content_digest: String,
}

fn compute_pack_digest(root: &Path) -> Result<PackDigest, String> {
    let meta = fs::symlink_metadata(root).map_err(|e| format!("stat {}: {e}", root.display()))?;
    if !meta.file_type().is_dir() {
        return Err(format!("pack path {} is not a directory", root.display()));
    }
    let (mut files, mut seen) = (Vec::new(), 0usize);
    collect_lua_files(root, "", 0, &mut seen, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut hasher = Sha256::new();
    hasher.update(PACK_DIGEST_DOMAIN);
    for (rel, full) in &files {
        let bytes = fs::read(full).map_err(|e| format!("read {}: {e}", full.display()))?;
        hasher.update((rel.len() as u64).to_le_bytes());
        hasher.update(rel.as_bytes());
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    hasher.update((files.len() as u64).to_le_bytes());
    let mut hex = String::with_capacity(64);
    for b in hasher.finalize() {
        write!(&mut hex, "{b:02x}").expect("hex");
    }
    Ok(PackDigest {
        lua_file_count: files.len(),
        content_digest: format!("sha256:{hex}"),
    })
}

fn collect_lua_files(
    dir: &Path,
    prefix: &str,
    depth: usize,
    seen: &mut usize,
    out: &mut Vec<(String, PathBuf)>,
) -> Result<(), String> {
    if depth > ModuleName::MAX_COMPONENTS {
        return Err(format!(
            "pack depth limit ({}) exceeded",
            ModuleName::MAX_COMPONENTS
        ));
    }
    for entry in fs::read_dir(dir).map_err(|e| format!("readdir {}: {e}", dir.display()))? {
        *seen += 1;
        if *seen > MAX_PACK_ENTRIES {
            return Err(format!("pack entry limit ({MAX_PACK_ENTRIES}) exceeded"));
        }
        let entry = entry.map_err(|e| format!("dirent: {e}"))?;
        let os_name = entry.file_name();
        let Some(name) = os_name.to_str() else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let ft = fs::symlink_metadata(&path)
            .map_err(|e| format!("stat {}: {e}", path.display()))?
            .file_type();
        let rel = if prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        if ft.is_symlink() {
            return Err(format!("symbolic link forbidden in bot pack: {rel}"));
        }
        if ft.is_dir() {
            collect_lua_files(&path, &rel, depth + 1, seen, out)?;
        } else if ft.is_file() && name.ends_with(".lua") {
            out.push((rel, path));
        }
    }
    Ok(())
}

fn verify_pack_digest(side: &str, exp: &PackMeta, dir: &Path) -> Result<PackDigest, String> {
    let act = compute_pack_digest(dir)?;
    if act.lua_file_count != exp.lua_file_count || act.content_digest != exp.content_digest {
        return Err(format!(
            "{side} pack content digest mismatch for '{}' ({}): expected {}/{}, got {}/{} at {}",
            exp.name,
            exp.commit,
            exp.lua_file_count,
            exp.content_digest,
            act.lua_file_count,
            act.content_digest,
            dir.display()
        ));
    }
    Ok(act)
}

// ---------------------------------------------------------------------------
// Pin JSON schema (deny_unknown_fields + checkpoint bounds checks)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PinDocument {
    schema_version: u32,
    radiant: PackMeta,
    dire: PackMeta,
    #[serde(rename = "match")]
    match_cfg: MatchPinConfig,
    pin: PinResult,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PackMeta {
    name: String,
    repo: String,
    commit: String,
    subdir: String,
    lua_file_count: usize,
    content_digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RandomKeysPin {
    radiant_hash: [u64; 2],
    radiant_random: u64,
    dire_hash: [u64; 2],
    dire_random: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MatchPinConfig {
    map: String,
    rules: String,
    seed: u64,
    random_keys: RandomKeysPin,
    no_duplicate_heroes: bool,
    neutral_items: bool,
    fuel_per_call: u64,
    fuel_per_tick: u64,
    initialization_fuel: u64,
    max_ticks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PinCheckpoint {
    tick: u32,
    world_hash: String,
    orders_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PinResult {
    drafted_heroes: Vec<String>,
    final_tick: u32,
    winner: String,
    final_world_hash: String,
    final_orders_hash: String,
    total_orders: u64,
    checkpoint_interval: u32,
    checkpoints: Vec<PinCheckpoint>,
}

fn load_pin_file(path: &Path) -> Result<PinDocument, String> {
    parse_pin_json(&fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?)
}

fn parse_pin_json(raw: &str) -> Result<PinDocument, String> {
    let doc: PinDocument =
        serde_json::from_str(raw).map_err(|e| format!("invalid workshop pin JSON: {e}"))?;
    if doc.schema_version != PIN_SCHEMA_VERSION {
        return Err(format!(
            "unsupported workshop pin schema_version {}: expected {PIN_SCHEMA_VERSION}",
            doc.schema_version
        ));
    }
    if doc.pin.checkpoint_interval == 0 {
        return Err("workshop pin checkpoint_interval must be non-zero".to_owned());
    }
    let mut prev_tick = 0u32;
    for cp in &doc.pin.checkpoints {
        if cp.tick <= prev_tick || cp.tick > doc.pin.final_tick {
            return Err(format!(
                "invalid workshop pin checkpoint tick {} (prev={prev_tick}, final={})",
                cp.tick, doc.pin.final_tick
            ));
        }
        let _ = (
            parse_hex_u64(&cp.world_hash)?,
            parse_hex_u64(&cp.orders_hash)?,
        );
        prev_tick = cp.tick;
    }
    let _ = (
        parse_hex_u64(&doc.pin.final_world_hash)?,
        parse_hex_u64(&doc.pin.final_orders_hash)?,
    );
    Ok(doc)
}

fn save_pin_file(path: &Path, doc: &PinDocument) -> Result<(), String> {
    let mut out = serde_json::to_string_pretty(doc).map_err(|e| format!("serialize pin: {e}"))?;
    out.push('\n');
    write_atomic(path, out.as_bytes())
}

#[cfg(all(feature = "native", target_os = "linux"))]
fn parse_rule_preset(name: &str) -> Result<RulePreset, String> {
    match name {
        "default" => Ok(RulePreset::Default),
        "solo_mid" => Ok(RulePreset::SoloMid),
        "hero_demo" => Ok(RulePreset::HeroDemo),
        "captains_mode" => Ok(RulePreset::CaptainsMode),
        other => Err(format!("unsupported workshop pin rule preset {other:?}")),
    }
}

fn winner_label(v: Option<Team>) -> String {
    match v {
        Some(Team::Radiant) => "radiant",
        Some(Team::Dire) => "dire",
        Some(Team::Neutral) => "draw",
        Some(Team::Demo) => "demo",
        None => "none",
    }
    .to_owned()
}

// ---------------------------------------------------------------------------
// DWTAPE01 binary tape (40-byte header + FNV-1a checksum + (world, orders) pairs)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
struct Tape {
    final_world_hash: u64,
    final_orders_hash: u64,
    entries: Vec<(u64, u64)>,
}

fn write_tape(path: &Path, entries: &[(u64, u64)]) -> Result<(), String> {
    let mut body = Vec::with_capacity(entries.len() * TAPE_ENTRY_LEN);
    for &(w, o) in entries {
        body.extend_from_slice(&w.to_le_bytes());
        body.extend_from_slice(&o.to_le_bytes());
    }
    let (fw, fo) = entries.last().copied().unwrap_or((0, 0));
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
            "corrupt tape {}: invalid header/magic",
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

fn validate_tape_against_pin(pin: &PinResult, tape: &Tape) -> Result<(), String> {
    if tape.entries.len() != pin.final_tick as usize + 1 {
        return Err(format!(
            "tape length {} != {}",
            tape.entries.len(),
            pin.final_tick as usize + 1
        ));
    }
    if tape.final_world_hash != parse_hex_u64(&pin.final_world_hash)?
        || tape.final_orders_hash != parse_hex_u64(&pin.final_orders_hash)?
    {
        return Err("tape header final hashes disagree with committed pin".to_owned());
    }
    for cp in &pin.checkpoints {
        let Some(&(gw, go)) = tape.entries.get(cp.tick as usize) else {
            return Err(format!("checkpoint tick {} exceeds tape length", cp.tick));
        };
        if gw != parse_hex_u64(&cp.world_hash)? || go != parse_hex_u64(&cp.orders_hash)? {
            return Err(format!("tape disagrees with pin at checkpoint {}", cp.tick));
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
// Match runner, lazy tick tracing & divergence capture
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct PrevTrace {
    tick: u32,
    orders_hash: u64,
    orders: Vec<FlatOrder>,
}

#[derive(Clone, Debug)]
struct LiveDivergence {
    tick: u32,
    prev: Option<PrevTrace>,
    cur_orders_hash: u64,
    cur_orders: Vec<FlatOrder>,
    cur_events: Vec<GameEvent>,
}

#[derive(Clone, Debug)]
struct RunOutcome {
    drafted_heroes: Vec<String>,
    final_tick: u32,
    winner: String,
    final_world_hash: u64,
    final_orders_hash: u64,
    total_orders: u64,
    #[cfg_attr(
        not(all(feature = "native", target_os = "linux")),
        allow(dead_code, reason = "read only by Linux native workshop test")
    )]
    side_orders: [u64; 2],
    #[cfg_attr(
        not(all(feature = "native", target_os = "linux")),
        allow(dead_code, reason = "read only by Linux native workshop test")
    )]
    side_lua_failures: [u64; 2],
    tape: Vec<(u64, u64)>,
    checkpoints: Vec<PinCheckpoint>,
    live_divergence: Option<LiveDivergence>,
    #[cfg_attr(
        not(all(feature = "native", target_os = "linux")),
        allow(dead_code, reason = "read only by Linux native workshop test")
    )]
    stopped_after_dump: bool,
}

#[derive(Clone, Copy, Debug)]
struct RunOptions<'a> {
    checkpoint_interval: u32,
    expected_tape: Option<&'a [(u64, u64)]>,
    dump_tick: Option<u32>,
    stop_after_dump: bool,
}

struct MatchTracer<'a> {
    opts: RunOptions<'a>,
    drafted_heroes: Vec<String>,
    tape: Vec<(u64, u64)>,
    checkpoints: Vec<PinCheckpoint>,
    live_divergence: Option<LiveDivergence>,
    prev: Option<PrevTrace>,
}

impl<'a> MatchTracer<'a> {
    fn new(opts: RunOptions<'a>, picks: &[Pick], max_ticks: u32) -> Self {
        let drafted_heroes = picks
            .iter()
            .map(|p| dotaoss_core::hero_def(p.hero).expect("hero").key.to_owned())
            .collect();
        Self {
            opts,
            drafted_heroes,
            tape: Vec::with_capacity(max_ticks as usize + 2),
            checkpoints: Vec::new(),
            live_divergence: None,
            prev: None,
        }
    }

    fn record_opening(&mut self, picks_h: u64, open_h: u64, oh: u64) -> Option<u32> {
        self.tape.push((picks_h, oh));
        if self
            .opts
            .expected_tape
            .is_some_and(|e| e.first().map(|x| x.0) != Some(picks_h))
        {
            self.live_divergence = Some(LiveDivergence {
                tick: 0,
                prev: None,
                cur_orders_hash: oh,
                cur_orders: Vec::new(),
                cur_events: Vec::new(),
            });
        }
        if self.opts.dump_tick == Some(0) {
            println!(
                "WORKSHOP_TICK_DUMP [draft] tick=0 world_hash={} drafted_heroes={:?}",
                fmt_hex_u64(picks_h),
                self.drafted_heroes
            );
            if self.opts.stop_after_dump {
                return Some(0);
            }
        }
        self.tape.push((open_h, oh));
        if self.live_divergence.is_none()
            && self
                .opts
                .expected_tape
                .is_some_and(|e| e.get(1).map(|x| x.0) != Some(open_h))
        {
            self.live_divergence = Some(LiveDivergence {
                tick: 1,
                prev: None,
                cur_orders_hash: oh,
                cur_orders: Vec::new(),
                cur_events: Vec::new(),
            });
        }
        if self.opts.dump_tick == Some(1) {
            print_tick_dump("opening", 1, open_h, oh, &[], &[]);
            if self.opts.stop_after_dump {
                return Some(1);
            }
        } else if self.opts.dump_tick == Some(2) {
            print_tick_dump("T-1", 1, open_h, oh, &[], &[]);
        }
        self.prev = Some(PrevTrace {
            tick: 1,
            orders_hash: oh,
            orders: Vec::new(),
        });
        None
    }

    fn record_step(
        &mut self,
        tick: u32,
        wh: u64,
        oh: u64,
        orders: &[Vec<OutgoingOrder>],
        events: &[GameEvent],
    ) -> bool {
        let diverged = self.live_divergence.is_none()
            && self
                .opts
                .expected_tape
                .is_some_and(|e| e.get(tick as usize).map(|x| x.0) != Some(wh));
        let (dump_prev, dump_cur) = (
            self.opts.dump_tick == Some(tick + 1),
            self.opts.dump_tick == Some(tick),
        );
        if diverged || dump_prev || dump_cur {
            let flat: Vec<_> = orders
                .iter()
                .enumerate()
                .flat_map(|(s, v)| v.iter().map(move |o| (s, o.clone())))
                .collect();
            if diverged {
                self.live_divergence = Some(LiveDivergence {
                    tick,
                    prev: self.prev.clone(),
                    cur_orders_hash: oh,
                    cur_orders: flat.clone(),
                    cur_events: events.to_vec(),
                });
            }
            if dump_prev {
                print_tick_dump("T-1", tick, wh, oh, &flat, events);
            } else if dump_cur {
                print_tick_dump("T", tick, wh, oh, &flat, events);
            }
        }
        if self.live_divergence.is_none() && self.opts.expected_tape.is_some() {
            let flat = orders
                .iter()
                .enumerate()
                .flat_map(|(s, v)| v.iter().map(move |o| (s, o.clone())))
                .collect();
            self.prev = Some(PrevTrace {
                tick,
                orders_hash: oh,
                orders: flat,
            });
        }
        self.tape.push((wh, oh));
        if tick.is_multiple_of(self.opts.checkpoint_interval) {
            self.checkpoints.push(PinCheckpoint {
                tick,
                world_hash: fmt_hex_u64(wh),
                orders_hash: fmt_hex_u64(oh),
            });
        }
        self.opts.stop_after_dump && dump_cur
    }

    fn finish(
        self,
        tick: u32,
        winner: String,
        side_orders: [u64; 2],
        side_lua_failures: [u64; 2],
        stopped: bool,
    ) -> RunOutcome {
        let (final_world_hash, final_orders_hash) = self.tape.last().copied().unwrap_or((0, 0));
        RunOutcome {
            drafted_heroes: self.drafted_heroes,
            final_tick: tick,
            winner,
            final_world_hash,
            final_orders_hash,
            total_orders: side_orders[0] + side_orders[1],
            side_orders,
            side_lua_failures,
            tape: self.tape,
            checkpoints: self.checkpoints,
            live_divergence: self.live_divergence,
            stopped_after_dump: stopped,
        }
    }
}

fn sessions_from_opening(opening: Vec<Vec<ServerMsg>>, heroes: &[HeroId]) -> Vec<BotSession> {
    opening
        .into_iter()
        .enumerate()
        .map(|(i, msgs)| {
            let ServerMsg::MatchStart { info } = &msgs[0] else {
                panic!("expected MatchStart for slot {i}");
            };
            let statics = MatchStatic::new(info).expect("statics");
            let mut s = BotSession::seat(
                statics,
                SlotId::new(i as u8).expect("slot"),
                heroes.get(i).copied(),
                SessionOptions::default(),
            )
            .expect("seat");
            for m in msgs.into_iter().skip(1) {
                s.ingest(m, &mut ()).expect("ingest opening");
            }
            s
        })
        .collect()
}

/// Applies the host order-delivery filter (`dotaoss_bot_sdk::orders::delivery`) and issues orders
/// with error propagation (matching refeed/gym unchecked issue semantics).
fn submit_team_turn_orders(
    sessions: &mut [BotSession],
    base: usize,
    turn: dotaoss_lua::TeamTurn,
    buf: &mut [Vec<OutgoingOrder>],
) -> Result<u64, String> {
    let mut emitted = 0u64;
    for (local_idx, bot) in turn.bots.into_iter().enumerate() {
        let seat = base + local_idx;
        assert_eq!(
            bot.slot,
            SlotId::new(seat as u8).expect("slot"),
            "turn bot slot matches seat"
        );
        buf[seat].clear();
        for issued in bot.orders {
            if delivery(&sessions[seat], issued.clone()) == Delivery::Send {
                let out = support::try_issue(&mut sessions[seat], issued.clone())
                    .map_err(|e| format!("seat {seat} issue {issued:?}: {e}"))?;
                buf[seat].push(out);
                emitted += 1;
            }
        }
        let _ = sessions[seat].end_turn();
    }
    Ok(emitted)
}

fn ingest_step_streams(sessions: &mut [BotSession], streams: &[Vec<LocalMessage>]) {
    for (session, msgs) in sessions.iter_mut().zip(streams) {
        for msg in msgs {
            match msg {
                LocalMessage::Tick(rec) => {
                    session
                        .ingest_shared_tick(Arc::clone(rec), &mut ())
                        .expect("tick");
                }
                LocalMessage::Wire(w) => {
                    session.ingest((**w).clone(), &mut ()).expect("wire");
                }
            }
        }
    }
}

fn print_tick_dump(
    label: &str,
    tick: u32,
    wh: u64,
    oh: u64,
    orders: &[FlatOrder],
    events: &[GameEvent],
) {
    println!(
        "WORKSHOP_TICK_DUMP [{label}] tick={tick} world_hash={} orders_hash={} orders={} events={}",
        fmt_hex_u64(wh),
        fmt_hex_u64(oh),
        orders.len(),
        events.len()
    );
    for (seat, order) in orders {
        println!("  order seat={seat} {order:?}");
    }
    for ev in events {
        println!("  event {ev:?}");
    }
}

#[cfg(all(feature = "native", target_os = "linux"))]
fn build_match_config(cfg: &MatchPinConfig, picks: Vec<Pick>) -> Result<MatchConfig, String> {
    if cfg.map != "dota" {
        return Err(format!("unsupported workshop pin map {:?}", cfg.map));
    }
    let mut master_key = [0u8; 32];
    master_key[..8].copy_from_slice(&cfg.seed.to_le_bytes());
    Ok(MatchConfig {
        match_id: 1,
        master_key,
        stream: 1,
        picks,
        map: DOTA_ID,
        rules: rules_for(DOTA_ID, parse_rule_preset(&cfg.rules)?),
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: cfg.neutral_items,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        catalogue: Catalogue::FULL,
        economy_events: Vec::new(),
    })
}

fn drive_match_loop<F>(
    mut local: LocalMatch,
    mut sessions: Vec<BotSession>,
    picks: &[Pick],
    max_ticks: u32,
    opts: RunOptions<'_>,
    mut think_both: F,
) -> Result<RunOutcome, String>
where
    F: FnMut(&BotSession, &BotSession) -> Result<[(dotaoss_lua::TeamTurn, u64); 2], String>,
{
    let team_size = picks.len() / 2;
    let mut tracer = MatchTracer::new(opts, picks, max_ticks);
    let mut orders_hash = FNV_OFFSET;
    let (mut side_orders, mut side_failures) = ([0u64; 2], [0u64; 2]);

    assert_eq!(local.tick(), 1, "LocalMatch opens at tick 1");
    if let Some(t) = tracer.record_opening(hash_picks(picks), local.hash(), orders_hash) {
        return Ok(tracer.finish(
            t,
            winner_label(local.victor()),
            side_orders,
            side_failures,
            true,
        ));
    }
    let mut step_orders: Vec<Vec<OutgoingOrder>> = vec![Vec::new(); picks.len()];
    while local.victor().is_none() && local.tick() < max_ticks {
        let turns = think_both(&sessions[0], &sessions[team_size])?;
        for (side, (turn, failures)) in turns.into_iter().enumerate() {
            side_failures[side] += failures;
            side_orders[side] +=
                submit_team_turn_orders(&mut sessions, side * team_size, turn, &mut step_orders)?;
        }
        let next_tick = local.tick() + 1;
        fold_tick_orders(&mut orders_hash, next_tick, &step_orders);
        let refs: Vec<&[OutgoingOrder]> = step_orders.iter().map(Vec::as_slice).collect();
        let step = local
            .step_shared(&refs, &[])
            .map_err(|e| format!("step_shared {next_tick}: {e}"))?;
        let tick = local.tick();
        assert_eq!(tick, next_tick);
        let stop = tracer.record_step(tick, local.hash(), orders_hash, &step_orders, &step.events);
        ingest_step_streams(&mut sessions, &step.streams);
        local.recycle_streams(step.streams);
        if stop {
            return Ok(tracer.finish(
                tick,
                winner_label(local.victor()),
                side_orders,
                side_failures,
                true,
            ));
        }
    }
    Ok(tracer.finish(
        local.tick(),
        winner_label(local.victor()),
        side_orders,
        side_failures,
        false,
    ))
}

#[cfg(all(feature = "native", target_os = "linux"))]
fn draft_side(
    team: Team,
    dir: &Path,
    keys: Keys,
    cfg: &MatchPinConfig,
    slots: &mut [LobbySlot],
) -> Result<NativeTeam, String> {
    const FALLBACK: [HeroId; 10] = [
        HeroId::SVEN,
        HeroId::LINA,
        HeroId::CRYSTAL_MAIDEN,
        HeroId::AXE,
        HeroId::ZEUS,
        HeroId::PUDGE,
        HeroId::SHADOW_FIEND,
        HeroId::JUGGERNAUT,
        HeroId::LION,
        HeroId::SNIPER,
    ];
    let limits = SCRIPT_LIMITS
        .with_fuel_per_call(cfg.fuel_per_call)
        .with_fuel_per_tick(cfg.fuel_per_tick);
    let bank = load_modules(dir, None, limits).map_err(|e| format!("load {team:?}: {e}"))?;
    let base = if team == Team::Radiant { 0 } else { 5 };
    let seats = (base..base + 5)
        .map(|i| BotSeat {
            slot: SlotId::new(i as u8).expect("slot"),
            hero: FALLBACK[i],
        })
        .collect();
    let lobby = Lobby {
        slots: slots.to_vec(),
        heroes: dotaoss_core::HEROES.iter().map(|h| h.id).collect(),
        same_heroes: !cfg.no_duplicate_heroes,
        pick: dotaoss_proto::PickPhase::Selecting {
            left: dotaoss_proto::GameSpan::from_millis(75_000),
        },
        ..Lobby::default()
    };
    let mut ncfg = NativeConfig::new(team, seats, keys);
    ncfg.limits = limits;
    ncfg.initialization_fuel = cfg.initialization_fuel;
    ncfg.hero_selection = HeroSelection::Pack;
    ncfg.selection_lobby = Some((DOTA_ID, parse_rule_preset(&cfg.rules)?, lobby));
    ncfg.declared_bot_slots = (0..10).map(|s| SlotId::new(s).expect("slot")).collect();
    ncfg.deterministic = true;
    let native = NativeTeam::new(ncfg, bank).map_err(|e| format!("NativeTeam {team:?}: {e}"))?;
    for (offset, seat) in native.seats().iter().enumerate() {
        slots[base + offset].hero = Some(seat.hero);
        slots[base + offset].ready = true;
    }
    Ok(native)
}

#[cfg(all(feature = "native", target_os = "linux"))]
fn run_workshop_5v5(
    rad_dir: &Path,
    dire_dir: &Path,
    cfg: &MatchPinConfig,
    opts: RunOptions<'_>,
) -> Result<RunOutcome, String> {
    let mut slots: Vec<LobbySlot> = (0..10)
        .map(|i| LobbySlot {
            slot: SlotId::new(i as u8).expect("slot"),
            team: if i < 5 { Team::Radiant } else { Team::Dire },
            name: format!("bot{i}"),
            role: Some(Role::Bot),
            hero: None,
            ready: false,
        })
        .collect();
    let rk = Keys {
        hash: cfg.random_keys.radiant_hash,
        random: cfg.random_keys.radiant_random,
    };
    let dk = Keys {
        hash: cfg.random_keys.dire_hash,
        random: cfg.random_keys.dire_random,
    };
    let mut rad = draft_side(Team::Radiant, rad_dir, rk, cfg, &mut slots)?;
    let mut dire = draft_side(Team::Dire, dire_dir, dk, cfg, &mut slots)?;
    let picks: Vec<Pick> = rad
        .seats()
        .iter()
        .map(|s| Pick {
            slot: s.slot,
            team: Team::Radiant,
            hero: s.hero,
        })
        .chain(dire.seats().iter().map(|s| Pick {
            slot: s.slot,
            team: Team::Dire,
            hero: s.hero,
        }))
        .collect();
    if cfg.no_duplicate_heroes && picks.iter().map(|p| p.hero).collect::<BTreeSet<_>>().len() != 10
    {
        return Err("duplicate hero drafted with no_duplicate_heroes=true".to_owned());
    }
    let (local, opening) = LocalMatch::new(
        &build_match_config(cfg, picks.clone())?,
        &[OrderDelay::NONE],
    )
    .map_err(|e| format!("LocalMatch::new: {e}"))?;
    let heroes: Vec<HeroId> = picks.iter().map(|p| p.hero).collect();
    let sessions = sessions_from_opening(opening, &heroes);

    drive_match_loop(local, sessions, &picks, cfg.max_ticks, opts, |rs, ds| {
        // Each NativeTeam owns a Lua worker thread; this scope overlaps Dire's capture_request
        // + blocking wait with Radiant's, then merges results in fixed [Radiant, Dire] order.
        let (r_res, d_res) = std::thread::scope(|s| {
            let h = s.spawn(|| dire.think(ds));
            (rad.think(rs), h.join().expect("dire think panicked"))
        });
        let (rt, dt) = (
            r_res.map_err(|e| format!("Radiant think: {e}"))?,
            d_res.map_err(|e| format!("Dire think: {e}"))?,
        );
        let (rf, df) = (rt.failure_count(), dt.failure_count());
        Ok([(rt, rf), (dt, df)])
    })
}

// ---------------------------------------------------------------------------
// Verification & divergence reporting
// ---------------------------------------------------------------------------

struct CheckpointAudit {
    prev_matching: u32,
    first_divergent: Option<(u32, String, bool)>,
    reasons: Vec<String>,
}

fn check_pin_fields(pin: &PinResult, actual: &RunOutcome) -> Result<Vec<String>, String> {
    let mut r = Vec::new();
    if actual.drafted_heroes != pin.drafted_heroes {
        r.push(format!(
            "drafted_heroes: {:?} -> {:?}",
            pin.drafted_heroes, actual.drafted_heroes
        ));
    }
    if actual.final_tick != pin.final_tick {
        r.push(format!(
            "final_tick: {} -> {}",
            pin.final_tick, actual.final_tick
        ));
    }
    if actual.winner != pin.winner {
        r.push(format!("winner: {:?} -> {:?}", pin.winner, actual.winner));
    }
    if actual.final_world_hash != parse_hex_u64(&pin.final_world_hash)? {
        r.push(format!(
            "final_world_hash: {} -> {}",
            pin.final_world_hash,
            fmt_hex_u64(actual.final_world_hash)
        ));
    }
    if actual.final_orders_hash != parse_hex_u64(&pin.final_orders_hash)? {
        r.push(format!(
            "final_orders_hash: {} -> {}",
            pin.final_orders_hash,
            fmt_hex_u64(actual.final_orders_hash)
        ));
    }
    if actual.total_orders != pin.total_orders {
        r.push(format!(
            "total_orders: {} -> {}",
            pin.total_orders, actual.total_orders
        ));
    }
    Ok(r)
}

fn check_checkpoints(pin: &PinResult, actual: &RunOutcome) -> Result<CheckpointAudit, String> {
    let (mut prev_matching, mut first_divergent, mut reasons) = (0u32, None, Vec::new());
    for (idx, exp) in pin.checkpoints.iter().enumerate() {
        let (ew, eo) = (
            parse_hex_u64(&exp.world_hash)?,
            parse_hex_u64(&exp.orders_hash)?,
        );
        match actual.checkpoints.get(idx) {
            Some(act)
                if act.tick == exp.tick
                    && parse_hex_u64(&act.world_hash)? == ew
                    && parse_hex_u64(&act.orders_hash)? == eo =>
            {
                if first_divergent.is_none() {
                    prev_matching = exp.tick;
                }
            }
            Some(act) if first_divergent.is_none() => {
                let od = parse_hex_u64(&act.orders_hash)? != eo;
                let d = format!(
                    "world {} -> {}, orders {} -> {} (actual_tick={})",
                    exp.world_hash, act.world_hash, exp.orders_hash, act.orders_hash, act.tick
                );
                reasons.push(format!("checkpoint tick {}: {d}", exp.tick));
                first_divergent = Some((exp.tick, d, od));
            }
            None if first_divergent.is_none() => {
                let d = format!("missing checkpoint (expected {})", exp.world_hash);
                reasons.push(format!("checkpoint tick {}: {d}", exp.tick));
                first_divergent = Some((exp.tick, d, true));
            }
            _ => {}
        }
    }
    if first_divergent.is_none() && actual.checkpoints.len() != pin.checkpoints.len() {
        reasons.push(format!(
            "checkpoint count: {} -> {}",
            pin.checkpoints.len(),
            actual.checkpoints.len()
        ));
    }
    Ok(CheckpointAudit {
        prev_matching,
        first_divergent,
        reasons,
    })
}

fn write_live_trace_dump(report: &mut String, div: &LiveDivergence) {
    if let Some(prev) = &div.prev {
        writeln!(
            report,
            "\n  orders issued at tick T-1 ({}) [{} orders, orders_hash={}]:",
            prev.tick,
            prev.orders.len(),
            fmt_hex_u64(prev.orders_hash)
        )
        .expect("fmt");
        for (seat, o) in &prev.orders {
            writeln!(report, "    seat={seat} {o:?}").expect("fmt");
        }
    }
    writeln!(
        report,
        "\n  orders issued at tick T ({}) [{} orders, orders_hash={}]:",
        div.tick,
        div.cur_orders.len(),
        fmt_hex_u64(div.cur_orders_hash)
    )
    .expect("fmt");
    for (seat, o) in &div.cur_orders {
        writeln!(report, "    seat={seat} {o:?}").expect("fmt");
    }
    writeln!(
        report,
        "\n  match events at tick T ({}) [{} events]:",
        div.tick,
        div.cur_events.len()
    )
    .expect("fmt");
    for ev in &div.cur_events {
        writeln!(report, "    {ev:?}").expect("fmt");
    }
}

fn write_tape_divergence(
    report: &mut String,
    exp: &[(u64, u64)],
    actual: &RunOutcome,
    tw: Option<usize>,
    to: Option<usize>,
) {
    let Some(t) = tw else {
        if let Some(o) = to {
            writeln!(
                report,
                "\nWORLD HASHES MATCHED, BUT orders_hash DIVERGED AT T_orders = {o}"
            )
            .expect("fmt");
        }
        return;
    };
    let h_at = |s: &[(u64, u64)], i: usize| {
        s.get(i)
            .map_or_else(|| "<eof>".to_owned(), |e| fmt_hex_u64(e.0))
    };
    writeln!(report, "\nEXACT FIRST DIVERGENT TICK: T = {t}").expect("fmt");
    if t > 0 {
        writeln!(
            report,
            "  tick T-1 ({}): expected={} actual={} (MATCHED)",
            t - 1,
            h_at(exp, t - 1),
            h_at(&actual.tape, t - 1)
        )
        .expect("fmt");
    }
    writeln!(
        report,
        "  tick T   ({t}): expected={} actual={} (DIVERGED)",
        h_at(exp, t),
        h_at(&actual.tape, t)
    )
    .expect("fmt");
    match to {
        None => writeln!(report, "  orders_hash: IDENTICAL across all ticks").expect("fmt"),
        Some(o) if o <= t => writeln!(
            report,
            "  orders_hash: DIVERGED AT OR BEFORE T (first orders_hash mismatch at tick {o})"
        )
        .expect("fmt"),
        Some(o) => writeln!(
            report,
            "  orders_hash: MATCHED through T (first orders_hash mismatch later at tick {o})"
        )
        .expect("fmt"),
    }
    if let Some(div) = &actual.live_divergence
        && div.tick as usize == t
    {
        write_live_trace_dump(report, div);
    }
}

fn verify_run_against_pin(
    pin: &PinResult,
    actual: &RunOutcome,
    expected_tape: Option<&[(u64, u64)]>,
    tape_warning: Option<&str>,
) -> Result<(), String> {
    let mut reasons = check_pin_fields(pin, actual)?;
    let cp = check_checkpoints(pin, actual)?;
    reasons.extend(cp.reasons);
    let tape_diff = expected_tape.map(|e| first_divergent_ticks(e, &actual.tape));

    if reasons.is_empty() {
        if let Some(warn) = tape_warning {
            return Err(format!(
                "LOCAL TAPE STALE/CORRUPT (committed pin MATCHED {} / {}): {warn}\n\
                 Regenerate only the local tape via verify mode + DOTAOSS_WORKSHOP_DUMP_TAPE=<tape_path>.",
                pin.final_world_hash, pin.final_orders_hash
            ));
        }
        if let (Some(exp), Some((tw, to))) = (expected_tape, tape_diff)
            && (tw.is_some() || to.is_some())
        {
            let mut report = format!(
                "MID-INTERVAL TAPE DIVERGENCE (committed pin MATCHED {} / {}, checksum-valid tape differed at world={tw:?} orders={to:?}):",
                pin.final_world_hash, pin.final_orders_hash
            );
            write_tape_divergence(&mut report, exp, actual, tw, to);
            writeln!(
                &mut report,
                "\nInspect ticks T-1/T above; if this local tape is from an outdated run, regenerate only the tape via verify mode + DOTAOSS_WORKSHOP_DUMP_TAPE=<tape_path>."
            )
            .expect("fmt");
            return Err(report);
        }
        return Ok(());
    }

    let mut report = format!(
        "\n==============================================================================\n{DIVERGENCE_BANNER}\n==============================================================================\n\
         final_world_hash:  {} -> {}\nfinal_orders_hash: {} -> {}\nfinal_tick: {} -> {}, winner: {} -> {}, total_orders: {} -> {}\n",
        pin.final_world_hash,
        fmt_hex_u64(actual.final_world_hash),
        pin.final_orders_hash,
        fmt_hex_u64(actual.final_orders_hash),
        pin.final_tick,
        actual.final_tick,
        pin.winner,
        actual.winner,
        pin.total_orders,
        actual.total_orders
    );
    if let (Some(exp), Some((tw, to))) = (expected_tape, tape_diff) {
        write_tape_divergence(&mut report, exp, actual, tw, to);
    } else {
        if let Some(w) = tape_warning {
            writeln!(&mut report, "\nNOTE: local tape unavailable ({w})").expect("fmt");
        }
        if let Some((ct, d, od)) = &cp.first_divergent {
            writeln!(&mut report, "\nDIVERGENCE CHECKPOINT WINDOW (no valid tape): ({}, {ct}]\n  first divergent checkpoint: {d}\n  orders_hash diverged by tick {ct}: {od}", cp.prev_matching).expect("fmt");
        }
    }
    writeln!(&mut report, "\nMismatch details:").expect("fmt");
    for m in &reasons {
        writeln!(&mut report, "  - {m}").expect("fmt");
    }
    Err(report)
}

fn assert_runs_bit_exact(a: &RunOutcome, b: &RunOutcome) -> Result<(), String> {
    let (tw, to) = first_divergent_ticks(&a.tape, &b.tape);
    if a.drafted_heroes != b.drafted_heroes
        || a.winner != b.winner
        || a.final_tick != b.final_tick
        || a.total_orders != b.total_orders
        || tw.is_some()
        || to.is_some()
    {
        return Err(format!(
            "self-determinism failure: world={tw:?} orders={to:?}"
        ));
    }
    Ok(())
}

fn outcome_to_pin_result(o: &RunOutcome, checkpoint_interval: u32) -> PinResult {
    PinResult {
        drafted_heroes: o.drafted_heroes.clone(),
        final_tick: o.final_tick,
        winner: o.winner.clone(),
        final_world_hash: fmt_hex_u64(o.final_world_hash),
        final_orders_hash: fmt_hex_u64(o.final_orders_hash),
        total_orders: o.total_orders,
        checkpoint_interval,
        checkpoints: o.checkpoints.clone(),
    }
}

// ---------------------------------------------------------------------------
// Top-2 5v5 Workshop test modes (fails loudly on non-Linux)
// ---------------------------------------------------------------------------

#[cfg(all(feature = "native", target_os = "linux"))]
fn default_match_cfg(max_ticks: u32) -> MatchPinConfig {
    MatchPinConfig {
        map: "dota".to_owned(),
        rules: "default".to_owned(),
        seed: 42,
        random_keys: RandomKeysPin {
            radiant_hash: [17, 19],
            radiant_random: 1_001,
            dire_hash: [23, 29],
            dire_random: 2_002,
        },
        no_duplicate_heroes: true,
        neutral_items: true,
        fuel_per_call: SCRIPT_LIMITS.fuel_per_call,
        fuel_per_tick: SCRIPT_LIMITS.fuel_per_tick,
        initialization_fuel: DEFAULT_INITIALIZATION_FUEL,
        max_ticks,
    }
}

#[cfg(all(feature = "native", target_os = "linux"))]
fn print_summary(label: &str, o: &RunOutcome) {
    println!(
        "workshop_determinism [{label}] final_tick={} winner={} world_hash={} orders_hash={} total_orders={} (R={} D={}) lua_failures=(R={} D={})\n  drafted_heroes={:?}",
        o.final_tick,
        o.winner,
        fmt_hex_u64(o.final_world_hash),
        fmt_hex_u64(o.final_orders_hash),
        o.total_orders,
        o.side_orders[0],
        o.side_orders[1],
        o.side_lua_failures[0],
        o.side_lua_failures[1],
        o.drafted_heroes,
    );
}

#[cfg(all(feature = "native", target_os = "linux"))]
fn run_record_mode(
    rad: &Path,
    dire: &Path,
    pin_file: &Path,
    tape: Option<&Path>,
    dump: Option<u32>,
    record_token: Option<&Path>,
) {
    consume_record_token(record_token).expect("valid one-shot DOTAOSS_WORKSHOP_RECORD_TOKEN");
    let mut doc = load_pin_file(pin_file).expect("load pin metadata");
    if let Ok(raw) = std::env::var("DOTAOSS_WORKSHOP_MAX_TICKS")
        && !raw.is_empty()
    {
        doc.match_cfg.max_ticks = raw.parse().expect("DOTAOSS_WORKSHOP_MAX_TICKS u32");
    }
    let (rd, dd) = (
        compute_pack_digest(rad).expect("rad digest"),
        compute_pack_digest(dire).expect("dire digest"),
    );
    (doc.radiant.lua_file_count, doc.radiant.content_digest) =
        (rd.lua_file_count, rd.content_digest);
    (doc.dire.lua_file_count, doc.dire.content_digest) = (dd.lua_file_count, dd.content_digest);
    let opts = RunOptions {
        checkpoint_interval: doc.pin.checkpoint_interval,
        expected_tape: None,
        dump_tick: dump,
        stop_after_dump: false,
    };
    let (r1, r2) = (
        run_workshop_5v5(rad, dire, &doc.match_cfg, opts).expect("record run 1"),
        run_workshop_5v5(rad, dire, &doc.match_cfg, opts).expect("record run 2"),
    );
    print_summary("record-run1", &r1);
    print_summary("record-run2", &r2);
    assert_runs_bit_exact(&r1, &r2).expect("self-determinism");
    assert!(
        r1.side_orders[0] > 0 && r1.side_orders[1] > 0,
        "both teams must emit orders"
    );
    doc.pin = outcome_to_pin_result(&r1, doc.pin.checkpoint_interval);
    save_pin_file(pin_file, &doc).expect("save pin JSON");
    if let Some(tf) = tape {
        write_tape(tf, &r1.tape).expect("write tape");
    }
    println!("WORKSHOP-PIN-RECORDED {}", doc.pin.final_world_hash);
}

/// The pin of the same match ended at `ticks`, one of its checkpoints. How many orders were given
/// until then is not pinned: the hash of the orders is.
fn pin_of_prefix(pin: &PinResult, ticks: u32) -> Result<PinResult, String> {
    let end = pin
        .checkpoints
        .iter()
        .position(|checkpoint| checkpoint.tick == ticks)
        .ok_or_else(|| {
            format!(
                "DOTAOSS_WORKSHOP_VERIFY_TICKS={ticks} is no checkpoint of the pin (every {} ticks up to {})",
                pin.checkpoint_interval, pin.final_tick
            )
        })?;
    let last = &pin.checkpoints[end];
    Ok(PinResult {
        final_tick: ticks,
        winner: winner_label(None),
        final_world_hash: last.world_hash.clone(),
        final_orders_hash: last.orders_hash.clone(),
        checkpoints: pin.checkpoints[..=end].to_vec(),
        ..pin.clone()
    })
}

/// Plays the match up to `ticks` and compares every checkpoint on the way with the pin.
#[cfg(all(feature = "native", target_os = "linux"))]
fn run_prefix_mode(rad: &Path, dire: &Path, pin_file: &Path, ticks: u32) {
    let mut doc = load_pin_file(pin_file).expect("load pin JSON");
    verify_pack_digest("radiant", &doc.radiant, rad).expect("radiant digest");
    verify_pack_digest("dire", &doc.dire, dire).expect("dire digest");
    let mut pin = pin_of_prefix(&doc.pin, ticks).expect("a checkpoint");
    doc.match_cfg.max_ticks = ticks;
    let opts = RunOptions {
        checkpoint_interval: pin.checkpoint_interval,
        expected_tape: None,
        dump_tick: None,
        stop_after_dump: false,
    };
    let actual = run_workshop_5v5(rad, dire, &doc.match_cfg, opts).expect("verify run");
    print_summary("verify-prefix", &actual);
    pin.total_orders = actual.total_orders;
    if let Err(report) = verify_run_against_pin(&pin, &actual, None, None) {
        panic!("{report}");
    }
    println!(
        "WORKSHOP-PREFIX-VERIFIED {ticks} {}",
        fmt_hex_u64(actual.final_world_hash)
    );
}

#[cfg(all(feature = "native", target_os = "linux"))]
fn run_verify_mode(
    rad: &Path,
    dire: &Path,
    pin_file: &Path,
    tape: Option<&Path>,
    dump_tape: Option<&Path>,
    dump_tick: Option<u32>,
    stop: bool,
) {
    let doc = load_pin_file(pin_file).expect("load pin JSON");
    verify_pack_digest("radiant", &doc.radiant, rad).expect("radiant digest");
    verify_pack_digest("dire", &doc.dire, dire).expect("dire digest");
    // Explicit missing tape -> hard error (P1-4); stale/corrupt existing tape -> distinct message if pin matches (P2-17).
    let (expected_tape, tape_warn) = match tape {
        Some(p) => {
            assert!(
                p.is_file(),
                "DOTAOSS_WORKSHOP_TAPE_FILE missing or unreadable: {}",
                p.display()
            );
            match read_tape(p) {
                Ok(t) => match validate_tape_against_pin(&doc.pin, &t) {
                    Ok(()) => (Some(t.entries), None),
                    Err(e) => (None, Some(e)),
                },
                Err(e) => (None, Some(e)),
            }
        }
        None => (None, None),
    };
    let opts = RunOptions {
        checkpoint_interval: doc.pin.checkpoint_interval,
        expected_tape: expected_tape.as_deref(),
        dump_tick,
        stop_after_dump: stop,
    };
    let actual = run_workshop_5v5(rad, dire, &doc.match_cfg, opts).expect("verify run");
    print_summary("verify", &actual);
    if let Some(dp) = dump_tape {
        write_tape(dp, &actual.tape).expect("dump tape");
    }
    if actual.stopped_after_dump {
        return;
    }
    if let Err(report) = verify_run_against_pin(
        &doc.pin,
        &actual,
        expected_tape.as_deref(),
        tape_warn.as_deref(),
    ) {
        panic!("{report}");
    }
    println!(
        "WORKSHOP-PIN-VERIFIED {}",
        fmt_hex_u64(actual.final_world_hash)
    );
}

#[cfg(feature = "native")]
#[test]
#[ignore = "extended gate: requires cloned workshop bot packs via tools/pins.py"]
fn workshop_top2_5v5_determinism_pin() {
    #[cfg(not(target_os = "linux"))]
    panic!("workshop_top2_5v5_determinism_pin requires Linux (openat2 sandboxed pack loader)");

    #[cfg(target_os = "linux")]
    {
        let env_path = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let rad = env_path("DOTAOSS_WORKSHOP_PACK_RADIANT").expect("DOTAOSS_WORKSHOP_PACK_RADIANT");
        let dire = env_path("DOTAOSS_WORKSHOP_PACK_DIRE").expect("DOTAOSS_WORKSHOP_PACK_DIRE");
        let (pin, tape, dump_tape, record_token) = (
            env_path("DOTAOSS_WORKSHOP_PIN_FILE"),
            env_path("DOTAOSS_WORKSHOP_TAPE_FILE"),
            env_path("DOTAOSS_WORKSHOP_DUMP_TAPE"),
            env_path("DOTAOSS_WORKSHOP_RECORD_TOKEN"),
        );
        let record = std::env::var("DOTAOSS_WORKSHOP_RECORD_PIN").as_deref() == Ok("1");
        let dump_tick = std::env::var("DOTAOSS_WORKSHOP_DUMP_TICK")
            .ok()
            .filter(|v| !v.is_empty())
            .map(|v| v.parse::<u32>().expect("DOTAOSS_WORKSHOP_DUMP_TICK u32"));
        let stop = std::env::var("DOTAOSS_WORKSHOP_STOP_AFTER_DUMP").as_deref() == Ok("1");
        let prefix = std::env::var("DOTAOSS_WORKSHOP_VERIFY_TICKS")
            .ok()
            .filter(|v| !v.is_empty())
            .map(|v| v.parse::<u32>().expect("DOTAOSS_WORKSHOP_VERIFY_TICKS u32"));

        if let Some(ticks) = prefix {
            assert!(!record, "a prefix is verified, never recorded");
            run_prefix_mode(
                &rad,
                &dire,
                pin.as_deref().expect("PIN_FILE required"),
                ticks,
            );
        } else if record {
            run_record_mode(
                &rad,
                &dire,
                pin.as_deref().expect("PIN_FILE required"),
                tape.as_deref(),
                dump_tick,
                record_token.as_deref(),
            );
        } else if let Some(pf) = pin.as_deref() {
            run_verify_mode(
                &rad,
                &dire,
                pf,
                tape.as_deref(),
                dump_tape.as_deref(),
                dump_tick,
                stop,
            );
        } else {
            let ticks = std::env::var("DOTAOSS_WORKSHOP_MAX_TICKS")
                .ok()
                .filter(|v| !v.is_empty())
                .map_or(3_600, |v| v.parse().expect("u32"));
            let opts = RunOptions {
                checkpoint_interval: 300,
                expected_tape: None,
                dump_tick,
                stop_after_dump: false,
            };
            let (r1, r2) = (
                run_workshop_5v5(&rad, &dire, &default_match_cfg(ticks), opts).expect("self-det 1"),
                run_workshop_5v5(&rad, &dire, &default_match_cfg(ticks), opts).expect("self-det 2"),
            );
            print_summary("self-det-1", &r1);
            print_summary("self-det-2", &r2);
            if let Some(dp) = dump_tape.as_deref() {
                write_tape(dp, &r1.tape).expect("dump tape");
            }
            assert_runs_bit_exact(&r1, &r2).expect("self-determinism bit-exact");
        }
    }
}

// ---------------------------------------------------------------------------
// Offline NON-IGNORED unit tests (always run in tools/gate)
// ---------------------------------------------------------------------------

mod offline_tests {
    use super::*;

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    // Identical tree & expected SHA-256 asserted in tools/test_bisect_workshop_determinism.py.
    const SHARED_FIXTURE: &[(&str, &[u8])] = &[
        ("a-b.lua", b"return 'dash'\n"),
        ("a/b.lua", b"return 'slash'\n"),
        ("a-b/c.lua", b"return 'nested'\n"),
        ("empty.lua", b""),
        ("README.md", b"ignored non-lua\n"),
        ("Upper.LUA", b"ignored wrong case\n"),
        (".hidden/secret.lua", b"ignored hidden dir\n"),
        ("sub/.dotfile.lua", b"ignored hidden file\n"),
    ];
    const SHARED_DIGEST: &str =
        "sha256:57256d9a2447145bde0ba6fd62e8c89601335913cea694d7b8086347b1dd88b6";

    struct ScratchDir(PathBuf);
    impl ScratchDir {
        fn new(label: &str) -> Self {
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "dotaoss_workshop_det_{label}_{}_{seq}",
                std::process::id()
            ));
            if dir.exists() {
                fs::remove_dir_all(&dir).expect("clean scratch");
            }
            fs::create_dir_all(&dir).expect("mkdir scratch");
            Self(dir)
        }
    }
    impl Drop for ScratchDir {
        fn drop(&mut self) {
            drop(fs::remove_dir_all(&self.0));
        }
    }

    #[test]
    fn record_mode_requires_and_consumes_one_shot_token_file() {
        let s = ScratchDir::new("record_token");
        // Missing, empty, nonexistent, or directory paths are refused loudly.
        assert!(
            consume_record_token(None)
                .expect_err("missing token")
                .contains("DOTAOSS_WORKSHOP_RECORD_TOKEN")
        );
        assert!(
            consume_record_token(Some(Path::new("")))
                .expect_err("empty token")
                .contains("DOTAOSS_WORKSHOP_RECORD_TOKEN")
        );
        let missing = s.0.join("does_not_exist");
        assert!(
            consume_record_token(Some(&missing))
                .expect_err("nonexistent token")
                .contains("missing or unreadable")
        );
        assert!(
            consume_record_token(Some(&s.0))
                .expect_err("dir token")
                .contains("regular file")
        );

        // Existing regular file succeeds once, is immediately removed, and a second call fails.
        let tok = s.0.join("one_shot.tok");
        fs::write(&tok, b"record").expect("write token");
        consume_record_token(Some(&tok)).expect("first consume succeeds");
        assert!(!tok.exists(), "token file must be deleted on consume");
        assert!(
            consume_record_token(Some(&tok))
                .expect_err("reused token must fail")
                .contains("missing or unreadable")
        );
    }

    #[test]
    fn shared_rust_python_canonical_digest_fixture() {
        let s = ScratchDir::new("shared_digest");
        for &(rel, bytes) in SHARED_FIXTURE {
            let dst = s.0.join(rel);
            if let Some(p) = dst.parent() {
                fs::create_dir_all(p).expect("mkdir");
            }
            fs::write(&dst, bytes).expect("write");
        }
        let d = compute_pack_digest(&s.0).expect("digest");
        assert_eq!(
            (d.lua_file_count, d.content_digest.as_str()),
            (4, SHARED_DIGEST)
        );
    }

    #[test]
    fn a_prefix_of_the_pin_ends_at_one_of_its_checkpoints() {
        let at = |tick: u32| PinCheckpoint {
            tick,
            world_hash: fmt_hex_u64(u64::from(tick)),
            orders_hash: fmt_hex_u64(u64::from(tick) + 1),
        };
        let whole = PinResult {
            drafted_heroes: vec!["npc_dota_hero_sven".to_owned()],
            final_tick: 900,
            winner: "radiant".to_owned(),
            final_world_hash: at(900).world_hash,
            final_orders_hash: at(900).orders_hash,
            total_orders: 99,
            checkpoint_interval: 300,
            checkpoints: vec![at(300), at(600), at(900)],
        };
        let prefix = pin_of_prefix(&whole, 600).expect("a checkpoint");
        assert_eq!(prefix.checkpoints, [at(300), at(600)]);
        assert_eq!((prefix.final_tick, prefix.winner.as_str()), (600, "none"));
        assert_eq!(prefix.final_world_hash, at(600).world_hash);
        assert_eq!(prefix.final_orders_hash, at(600).orders_hash);
        assert_eq!(prefix.drafted_heroes, whole.drafted_heroes);
        for ticks in [0, 301, 1200] {
            let refused = pin_of_prefix(&whole, ticks).expect_err("no checkpoint");
            assert!(
                refused.contains("is no checkpoint of the pin (every 300 ticks up to 900)"),
                "{refused}"
            );
        }
    }

    #[test]
    fn pin_json_round_trip_deny_unknown_fields_and_digest_rejection() {
        let s = ScratchDir::new("pin_digest");
        let pack = s.0.join("pack");
        fs::create_dir_all(pack.join("sub")).expect("mkdir");
        fs::create_dir_all(pack.join(".git")).expect("mkdir .git");
        fs::write(pack.join("bot_generic.lua"), b"function Think() end\n").expect("w1");
        fs::write(pack.join("sub/helper.lua"), b"return { x = 1 }\n").expect("w2");
        fs::write(pack.join("README.md"), b"ignored").expect("w3");
        fs::write(pack.join(".git/ignored.lua"), b"ignored").expect("w4");

        let d = compute_pack_digest(&pack).expect("digest");
        assert_eq!(d.lua_file_count, 2);
        let raw = format!(
            r#"{{"schema_version":1,"radiant":{{"name":"r","repo":"https://example.invalid/r.git","commit":"{}","subdir":"","lua_file_count":2,"content_digest":"{}"}},"dire":{{"name":"d","repo":"https://example.invalid/d.git","commit":"{}","subdir":"","lua_file_count":2,"content_digest":"{}"}},"match":{{"map":"dota","rules":"default","seed":42,"random_keys":{{"radiant_hash":[1,2],"radiant_random":3,"dire_hash":[4,5],"dire_random":6}},"no_duplicate_heroes":true,"neutral_items":true,"fuel_per_call":100000000,"fuel_per_tick":600000000,"initialization_fuel":4000000,"max_ticks":600}},"pin":{{"drafted_heroes":["npc_dota_hero_sven"],"final_tick":600,"winner":"none","final_world_hash":"0x123456789abcdef0","final_orders_hash":"0xfedcba9876543210","total_orders":99,"checkpoint_interval":300,"checkpoints":[{{"tick":300,"world_hash":"0x000000000000aaaa","orders_hash":"0x000000000000bbbb"}},{{"tick":600,"world_hash":"0x123456789abcdef0","orders_hash":"0xfedcba9876543210"}}]}}}}"#,
            "1".repeat(40),
            d.content_digest,
            "2".repeat(40),
            d.content_digest,
        );
        let doc = parse_pin_json(&raw).expect("parse valid pin");
        let pf = s.0.join("pin.json");
        save_pin_file(&pf, &doc).expect("save");
        assert_eq!(load_pin_file(&pf).expect("reload"), doc);

        assert!(
            parse_pin_json(&raw.replace("\"schema_version\":1", "\"schema_version\":99"))
                .expect_err("bad ver")
                .contains("schema_version 99")
        );
        assert!(
            parse_pin_json(
                &raw.replace("{\"schema_version\":1", "{\"rogue\":1,\"schema_version\":1")
            )
            .expect_err("unknown")
            .contains("unknown field")
        );
        assert!(
            parse_pin_json(&raw.replace("\"tick\":600", "\"tick\":999"))
                .expect_err("oob cp")
                .contains("checkpoint tick 999")
        );

        verify_pack_digest("radiant", &doc.radiant, &pack).expect("matches");
        fs::write(pack.join("sub/helper.lua"), b"return { x = 2 }\n").expect("mutate");
        assert!(
            verify_pack_digest("radiant", &doc.radiant, &pack)
                .expect_err("mutated")
                .contains("content digest mismatch")
        );
    }

    #[test]
    fn tape_v1_round_trip_checksum_and_first_divergent_tick() {
        let s = ScratchDir::new("tape_rt");
        let tp = s.0.join("tape.bin");
        let entries = vec![(0x10, 0xA0), (0x20, 0xA1), (0x30, 0xA2), (0x40, 0xA3)];
        write_tape(&tp, &entries).expect("write");
        let loaded = read_tape(&tp).expect("read");
        assert_eq!(
            (
                &loaded.entries,
                first_divergent_ticks(&entries, &loaded.entries)
            ),
            (&entries, (None, None))
        );

        let mut d0 = entries.clone();
        d0[0].0 ^= 1;
        assert_eq!(first_divergent_ticks(&entries, &d0), (Some(0), None));

        let mut db = entries.clone();
        db[1].1 ^= 1;
        db[2].0 ^= 0x80;
        assert_eq!(first_divergent_ticks(&entries, &db), (Some(2), Some(1)));
        assert_eq!(
            first_divergent_ticks(&entries, &entries[..3]),
            (Some(3), Some(3))
        );

        let mut raw = fs::read(&tp).expect("raw");
        *raw.last_mut().expect("non-empty") ^= 1;
        let corrupt = s.0.join("corrupt.bin");
        fs::write(&corrupt, raw).expect("write corrupt");
        assert!(
            read_tape(&corrupt)
                .expect_err("checksum")
                .contains("checksum mismatch")
        );
    }

    fn run_synthetic(rad_lua: &[u8], dire_lua: &[u8], opts: RunOptions<'_>) -> RunOutcome {
        let (local, opening) = support::opening(&[Team::Radiant, Team::Dire]);
        let picks = vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::SHADOW_FIEND,
            },
        ];
        let sessions =
            sessions_from_opening(opening, &[HeroId::SHADOW_FIEND, HeroId::SHADOW_FIEND]);
        let make_lua = |team, slot, hash, random, src: &[u8]| {
            let mut bank = ModuleBank::new(Limits::DEFAULT);
            bank.prepare_workshop();
            bank.insert("bot_generic", src).expect("insert");
            let mut lua = LuaTeam::new_with_initialization_fuel(
                team,
                &[BotSeat {
                    slot,
                    hero: HeroId::SHADOW_FIEND,
                }],
                Limits::DEFAULT,
                2_000_000,
                Keys { hash, random },
                false,
            )
            .expect("lua");
            lua.set_modules(bank).expect("modules");
            lua.load_pack().expect("pack");
            lua
        };
        let mut r = make_lua(Team::Radiant, SlotId::of::<0>(), [11, 13], 101, rad_lua);
        let mut d = make_lua(Team::Dire, SlotId::of::<1>(), [17, 19], 202, dire_lua);
        drive_match_loop(local, sessions, &picks, 40, opts, |rs, ds| {
            let (rt, dt) = (r.think(rs).expect("r"), d.think(ds).expect("d"));
            assert_eq!(rt.failure_count() + dt.failure_count(), 0);
            Ok([(rt, 0), (dt, 0)])
        })
        .expect("synthetic")
    }

    #[test]
    fn synthetic_inline_lua_record_verify_stale_tape_and_exact_tick_perturbation() {
        let s = ScratchDir::new("synthetic_det");
        let tp = s.0.join("synthetic.bin");
        let base_r = br#"local t=0; function Think() t=t+1; if t==5 then GetBot():Action_MoveToLocation(Vector(-5000,-5000,0)) elseif t==20 then GetBot():Action_MoveToLocation(Vector(-4000,-4000,0)) end end"#;
        let pert_r = br#"local t=0; function Think() t=t+1; if t==5 then GetBot():Action_MoveToLocation(Vector(-5000,-5000,0)) elseif t==20 then GetBot():Action_MoveToLocation(Vector(-3200,-4800,0)) end end"#;
        let dire_s = br#"local t=0; function Think() t=t+1; if t==8 then GetBot():Action_MoveToLocation(Vector(4500,4500,0)) end end"#;

        let rec = RunOptions {
            checkpoint_interval: 10,
            expected_tape: None,
            dump_tick: None,
            stop_after_dump: false,
        };
        let (r1, r2) = (
            run_synthetic(base_r, dire_s, rec),
            run_synthetic(base_r, dire_s, rec),
        );
        assert_runs_bit_exact(&r1, &r2).expect("bit-exact");
        let pin = outcome_to_pin_result(&r1, 10);
        write_tape(&tp, &r1.tape).expect("write tape");
        let loaded = read_tape(&tp).expect("read tape");
        validate_tape_against_pin(&pin, &loaded).expect("tape matches pin");

        let ver = RunOptions {
            checkpoint_interval: 10,
            expected_tape: Some(&loaded.entries),
            dump_tick: None,
            stop_after_dump: false,
        };
        let verified = run_synthetic(base_r, dire_s, ver);
        verify_run_against_pin(&pin, &verified, Some(&loaded.entries), None).expect("verify pass");

        let stale = verify_run_against_pin(&pin, &verified, None, Some("checksum mismatch"))
            .expect_err("stale");
        assert!(stale.contains("LOCAL TAPE STALE/CORRUPT") && !stale.contains(DIVERGENCE_BANNER));

        let pert = run_synthetic(pert_r, dire_s, ver);
        assert_eq!(
            first_divergent_ticks(&loaded.entries, &pert.tape),
            (Some(21), Some(21))
        );
        let report =
            verify_run_against_pin(&pin, &pert, Some(&loaded.entries), None).expect_err("fail");
        assert!(report.contains(DIVERGENCE_BANNER));
        assert!(report.contains("EXACT FIRST DIVERGENT TICK: T = 21"));
        let t_prev = report
            .lines()
            .find(|l| l.contains("tick T-1 (20):"))
            .expect("T-1 line");
        assert!(t_prev.contains("(MATCHED)"), "T-1 line: {t_prev}");
        assert!(report.contains("first orders_hash mismatch at tick 21"));
        let (_, after_ord) = report
            .split_once("orders issued at tick T (21)")
            .expect("orders T");
        let (orders_t, _) = after_ord
            .split_once("match events at tick T (21)")
            .expect("events T");
        assert!(
            orders_t.contains("seat=0")
                && orders_t.contains("6016.00000")
                && orders_t.contains("4416.00000"),
            "{orders_t}"
        );

        let no_tape = verify_run_against_pin(&pin, &pert, None, None).expect_err("no tape fail");
        assert!(no_tape.contains("DIVERGENCE CHECKPOINT WINDOW (no valid tape): (20, 30]"));

        // P2-1 regression: checksum-valid, checkpoint-consistent tape differing at a mid-interval tick
        // must print neutral header + T-1/T trace dump + tape-only DUMP_TAPE hint (never claiming
        // "NOT a determinism regression" or suggesting RECORD=1).
        let mut mid_entries = loaded.entries.clone();
        mid_entries[15].0 ^= 0x55;
        let mid_tp = s.0.join("mid_valid.bin");
        write_tape(&mid_tp, &mid_entries).expect("write mid tape");
        let mid_loaded = read_tape(&mid_tp).expect("read mid tape");
        validate_tape_against_pin(&pin, &mid_loaded)
            .expect("mid tape passes pin/checkpoint checks");
        let mid_run = run_synthetic(
            base_r,
            dire_s,
            RunOptions {
                checkpoint_interval: 10,
                expected_tape: Some(&mid_loaded.entries),
                dump_tick: None,
                stop_after_dump: false,
            },
        );
        let mid_err = verify_run_against_pin(&pin, &mid_run, Some(&mid_loaded.entries), None)
            .expect_err("mid-interval tape divergence must fail");
        assert!(
            !mid_err.contains("NOT a determinism regression"),
            "must not claim NOT a determinism regression:\n{mid_err}"
        );
        assert!(
            mid_err.contains("EXACT FIRST DIVERGENT TICK: T = 15"),
            "must include exact tick header:\n{mid_err}"
        );
        assert!(
            mid_err.contains("orders issued at tick T (15)"),
            "must include live T-1/T trace dump:\n{mid_err}"
        );
        assert!(
            mid_err.contains("DOTAOSS_WORKSHOP_DUMP_TAPE"),
            "must include tape-only regeneration command:\n{mid_err}"
        );
        assert!(
            !mid_err.contains("RECORD=1"),
            "must not recommend RECORD=1 for tape-only regeneration:\n{mid_err}"
        );
    }
}
