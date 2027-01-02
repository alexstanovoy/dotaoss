//! What the determinism pin and the bench of whole Workshop matches share: the digest of a pack, the draft and the match of
//! two packs, and the ledger of what their bots order. The crate that takes this module in has `support` at its root.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dotaoss_bot_sdk::{
    BotSession,
    orders::{Delivery, delivery},
};
use dotaoss_client_sdk::{MatchStatic, SessionOptions, SharedTeamView};
use dotaoss_lua::{ModuleName, TeamTurn};
use dotaoss_proto::{
    HeroId, OutgoingOrder, ServerMsg, SideRecord, SlotId, encode_frame_to_vec, limits::MAX_SEATS,
};
use dotaoss_world::local::LocalMessage;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[cfg(all(feature = "native", target_os = "linux"))]
use {
    dotaoss_client_sdk::Lobby,
    dotaoss_core::{Catalogue, DOTA_ID, rules_for},
    dotaoss_lua::native::{DEFAULT_INITIALIZATION_FUEL, HeroSelection, NativeConfig, NativeTeam},
    dotaoss_lua::{BotSeat, Keys, Limits, ModuleBank, SCRIPT_LIMITS},
    dotaoss_proto::{LobbySlot, Pick, Role, RulePreset, Team, TickMode},
    dotaoss_world::{LocalMatchKits as _, MatchConfig, OrderDelay, local::LocalMatch},
    std::collections::BTreeSet,
};

use crate::support;

const PACK_DIGEST_DOMAIN: &[u8] = b"dotaoss-workshop-pack-sha256/v1\n";
const MAX_PACK_ENTRIES: usize = 16_384;
pub const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

pub fn fnv_update(hash: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *hash = (*hash ^ u64::from(b)).wrapping_mul(FNV_PRIME);
    }
}

pub fn fold_tick_orders(hash: &mut u64, tick: u32, seat_orders: &[Vec<OutgoingOrder>]) {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackDigest {
    pub lua_file_count: usize,
    pub content_digest: String,
}

pub fn compute_pack_digest(root: &Path) -> Result<PackDigest, String> {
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RandomKeysPin {
    pub radiant_hash: [u64; 2],
    pub radiant_random: u64,
    pub dire_hash: [u64; 2],
    pub dire_random: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchPinConfig {
    pub map: String,
    pub rules: String,
    pub seed: u64,
    pub random_keys: RandomKeysPin,
    pub no_duplicate_heroes: bool,
    pub neutral_items: bool,
    pub fuel_per_call: u64,
    pub fuel_per_tick: u64,
    pub initialization_fuel: u64,
    pub max_ticks: u32,
}

#[cfg(all(feature = "native", target_os = "linux"))]
impl MatchPinConfig {
    /// What the scripts of a side may use.
    pub fn limits(&self) -> Limits {
        SCRIPT_LIMITS
            .with_fuel_per_call(self.fuel_per_call)
            .with_fuel_per_tick(self.fuel_per_tick)
    }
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

#[cfg(all(feature = "native", target_os = "linux"))]
pub fn default_match_cfg(max_ticks: u32) -> MatchPinConfig {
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

pub fn sessions_from_opening(opening: Vec<Vec<ServerMsg>>, heroes: &[HeroId]) -> Vec<BotSession> {
    let Some(ServerMsg::MatchStart { info }) = opening.first().and_then(|msgs| msgs.first()) else {
        panic!("expected MatchStart for slot 0");
    };
    let statics = MatchStatic::new(info).expect("statics");
    let mut sessions: Vec<BotSession> = (0..opening.len())
        .map(|i| {
            assert!(
                matches!(opening[i].first(), Some(ServerMsg::MatchStart { info: other }) if other == info),
                "expected matching MatchStart for slot {i}"
            );
            BotSession::seat(
                Arc::clone(&statics),
                SlotId::new(i as u8).expect("slot"),
                heroes.get(i).copied(),
                SessionOptions::default(),
            )
            .expect("seat")
        })
        .collect();
    // Fold opening streams, sharing one validated SharedTeamView + TeamMemory per side.
    let mut side_records: [Option<Arc<SideRecord>>; 2] = [None, None];
    let local_streams: Vec<Vec<LocalMessage>> = opening
        .into_iter()
        .map(|msgs| {
            msgs.into_iter()
                .skip(1)
                .map(|msg| match msg {
                    ServerMsg::Tick(record) => {
                        if let Some(side) = dotaoss_core::side_index(record.team) {
                            match &mut side_records[side] {
                                Some(shared) if shared.as_ref() == record.as_ref() => {
                                    LocalMessage::Tick(Arc::clone(shared))
                                }
                                Some(_) => LocalMessage::Tick(Arc::new(*record)),
                                slot @ None => {
                                    let shared = Arc::new(*record);
                                    *slot = Some(Arc::clone(&shared));
                                    LocalMessage::Tick(shared)
                                }
                            }
                        } else {
                            LocalMessage::Tick(Arc::new(*record))
                        }
                    }
                    other => LocalMessage::wire(other),
                })
                .collect()
        })
        .collect();
    ingest_step_streams(&mut sessions, &local_streams);
    sessions
}

/// Applies the host order-delivery filter (`dotaoss_bot_sdk::orders::delivery`) and issues orders
/// with error propagation (matching refeed/gym unchecked issue semantics).
pub fn submit_team_turn_orders(
    sessions: &mut [BotSession],
    base: usize,
    turn: TeamTurn,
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

pub fn ingest_step_streams(sessions: &mut [BotSession], streams: &[Vec<LocalMessage>]) {
    let mut cursors = [0usize; MAX_SEATS];
    let mut dirty_sides = [false; 2];
    let seat_count = sessions.len().min(streams.len());
    loop {
        for seat in 0..seat_count {
            while let Some(LocalMessage::Wire(wire)) = streams[seat].get(cursors[seat]) {
                let msg = (**wire).clone();
                let sync_needed = matches!(
                    msg,
                    ServerMsg::Heard(_) | ServerMsg::WorkshopCastability(_)
                );
                sessions[seat].ingest(msg, &mut ()).expect("wire");
                if sync_needed
                    && let Some(side) = dotaoss_core::side_index(sessions[seat].team())
                {
                    dirty_sides[side] = true;
                }
                cursors[seat] += 1;
            }
        }
        let mut groups: [(usize, *const SideRecord, [usize; MAX_SEATS], usize); 2] =
            [(0, std::ptr::null(), [0; MAX_SEATS], 0); 2];
        let mut group_count = 0usize;
        let mut extra_ticks: Vec<(usize, Arc<SideRecord>)> = Vec::new();
        for seat in 0..seat_count {
            let Some(LocalMessage::Tick(record)) = streams[seat].get(cursors[seat]) else {
                continue;
            };
            let ptr = Arc::as_ptr(record);
            if let Some(group) = groups[..group_count].iter_mut().find(|g| g.1 == ptr) {
                group.2[group.3] = seat;
                group.3 += 1;
            } else if group_count < groups.len() {
                let mut seats = [0; MAX_SEATS];
                seats[0] = seat;
                groups[group_count] = (seat, ptr, seats, 1);
                group_count += 1;
            } else {
                extra_ticks.push((seat, Arc::clone(record)));
            }
        }
        if group_count == 0 && extra_ticks.is_empty() {
            break;
        }
        for &(first_seat, _, ref seat_buf, len) in &groups[..group_count] {
            if let Some(LocalMessage::Tick(record)) = streams[first_seat].get(cursors[first_seat]) {
                let shared =
                    SharedTeamView::new(sessions[first_seat].statics(), Arc::clone(record))
                        .expect("shared team view");
                BotSession::fold_shared_team_view(sessions, &seat_buf[..len], &shared)
                    .expect("shared team fold");
                if let Some(side) = dotaoss_core::side_index(shared.team()) {
                    dirty_sides[side] = false;
                }
            }
            for &seat in &seat_buf[..len] {
                cursors[seat] += 1;
            }
        }
        for (seat, record) in extra_ticks {
            let shared = SharedTeamView::new(sessions[seat].statics(), record)
                .expect("shared team view");
            BotSession::fold_shared_team_view(sessions, &[seat], &shared)
                .expect("shared team fold");
            cursors[seat] += 1;
        }
    }
    for (side, &dirty) in dirty_sides.iter().enumerate() {
        if dirty {
            let mut side_seats = [0usize; MAX_SEATS];
            let mut len = 0usize;
            for (seat, session) in sessions.iter().enumerate() {
                if dotaoss_core::side_index(session.team()) == Some(side) {
                    side_seats[len] = seat;
                    len += 1;
                }
            }
            BotSession::sync_shared_team_memory(sessions, &side_seats[..len]);
        }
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

#[cfg(all(feature = "native", target_os = "linux"))]
fn draft_side(
    team: Team,
    bank: ModuleBank,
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
    let limits = cfg.limits();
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

/// Two teams that drafted their heroes, and the match that they are about to play.
#[cfg(all(feature = "native", target_os = "linux"))]
pub struct Duel {
    pub teams: [NativeTeam; 2],
    pub picks: Vec<Pick>,
    pub local: LocalMatch,
    pub sessions: Vec<BotSession>,
}

/// Lets the scripts of both sides draft, the Radiant's first, and opens their match.
#[cfg(all(feature = "native", target_os = "linux"))]
pub fn open_duel([radiant, dire]: [ModuleBank; 2], cfg: &MatchPinConfig) -> Result<Duel, String> {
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
    let rad = draft_side(Team::Radiant, radiant, rk, cfg, &mut slots)?;
    let dire = draft_side(Team::Dire, dire, dk, cfg, &mut slots)?;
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
    Ok(Duel {
        teams: [rad, dire],
        picks,
        local,
        sessions,
    })
}

/// A tick's turn of both teams, each with how many of its callbacks failed.
#[allow(dead_code, reason = "used by the sohai_vs_sohai bench target")]
#[cfg(all(feature = "native", target_os = "linux"))]
pub fn think_both(
    teams: &mut [NativeTeam; 2],
    rs: &BotSession,
    ds: &BotSession,
) -> Result<[(TeamTurn, u64); 2], String> {
    think_both_teams(teams, &[rs], &[ds])
}

/// A tick's turn of both teams across all of each side's seat sessions.
#[cfg(all(feature = "native", target_os = "linux"))]
pub fn think_both_teams(
    [rad, dire]: &mut [NativeTeam; 2],
    rs: &[&BotSession],
    ds: &[&BotSession],
) -> Result<[(TeamTurn, u64); 2], String> {
    // Each NativeTeam owns a Lua worker thread; this scope overlaps Dire's capture_request
    // + blocking wait with Radiant's, then merges results in fixed [Radiant, Dire] order.
    let (r_res, d_res) = std::thread::scope(|s| {
        let h = s.spawn(|| dire.think_team(ds));
        (rad.think_team(rs), h.join().expect("dire think panicked"))
    });
    let (rt, dt) = (
        r_res.map_err(|e| format!("Radiant think: {e}"))?,
        d_res.map_err(|e| format!("Dire think: {e}"))?,
    );
    let (rf, df) = (rt.failure_count(), dt.failure_count());
    Ok([(rt, rf), (dt, df)])
}
