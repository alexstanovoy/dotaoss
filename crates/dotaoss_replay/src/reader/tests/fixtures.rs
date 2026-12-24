use std::io::{self, Cursor, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_proto::{
    FullRecord, HeroId, MapId, MatchInfo, Pick, PlayerView, REPLAY_PREAMBLE_MAGIC, ReplayRecord,
    ServerMsg, SlotId, Team, Tick, TickMode, Ticks, Vec2, WorldView, encode_frame_to_vec,
    encode_preamble,
};

pub fn match_start(tick_rate: u16) -> ReplayRecord {
    ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(MatchInfo {
            match_id: 1,
            map: MapId(0),
            tick_rate,
            trees: Vec::new(),
            terrain_cells: 1,
            terrain_rle: vec![(1, 0x80)],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: vec![Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            }],
            shop: Vec::new(),
            fountains: [Vec2::ZERO, Vec2::ZERO],
            secret_shops: Vec::new(),
            neutral_items: false,
            cheats: false,
            catalogue: dotaoss_core::Catalogue::FULL.items(),
            rules: dotaoss_proto::MatchRules {
                pregame_ticks: Ticks::new(900),
                shop_range: 0,
                objectives: dotaoss_proto::ObjectiveSet::NONE,
                runes: dotaoss_proto::RuneSet::NONE,
                universal_shop: false,
                ..dotaoss_core::rules_for(MapId(0), dotaoss_proto::RulePreset::Default)
            },
        }),
    })
}

pub fn snapshot(tick: u32) -> ReplayRecord {
    let tick = Tick::new(tick);
    ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord {
        tick,
        view: WorldView {
            tick,
            players: vec![PlayerView {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
                unit: None,
                level: 1,
                xp: 0,
                gold: None,
                stash: None,
                kit: None,
                kills: 0,
                deaths: 0,
                assists: 0,
                respawn_left: Ticks::ZERO,
                creep_score: Some(dotaoss_proto::CreepScore {
                    last_hits: 0,
                    denies: 0,
                }),
                seen_at: Some(tick),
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
                death_time: None,
                neutral_offer: None,
            }],
            ..Default::default()
        },
        events: Vec::new(),
    })))
}

/// The records framed as they are, with no header in front.
pub fn frames(records: &[ReplayRecord]) -> Vec<u8> {
    records
        .iter()
        .flat_map(|record| encode_frame_to_vec(record).unwrap())
        .collect()
}

/// This build's raw 40-byte preamble: what a replay file starts with.
pub fn header() -> Vec<u8> {
    encode_preamble(REPLAY_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).to_vec()
}

/// A replay file of the records: this build's header, then the records.
pub fn wire(records: &[ReplayRecord]) -> Vec<u8> {
    let mut bytes = header();
    bytes.extend(frames(records));
    bytes
}

pub struct CountedRead {
    pub source: Cursor<Vec<u8>>,
    pub bytes: Arc<AtomicUsize>,
    pub calls: Arc<AtomicUsize>,
    pub limit: usize,
    pub fragment: usize,
}

impl Read for CountedRead {
    fn read(&mut self, target: &mut [u8]) -> io::Result<usize> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let left = self
            .limit
            .saturating_sub(self.bytes.load(Ordering::Relaxed));
        if left == 0 {
            return Err(io::Error::other("read crossed the permitted replay prefix"));
        }
        let count = target.len().min(left).min(self.fragment);
        let count = self.source.read(&mut target[..count])?;
        self.bytes.fetch_add(count, Ordering::Relaxed);
        Ok(count)
    }
}

pub fn counted(
    source: Vec<u8>,
    fragment: usize,
) -> (CountedRead, Arc<AtomicUsize>, Arc<AtomicUsize>) {
    let bytes = Arc::new(AtomicUsize::new(0));
    let calls = Arc::new(AtomicUsize::new(0));
    let reader = CountedRead {
        source: Cursor::new(source),
        bytes: bytes.clone(),
        calls: calls.clone(),
        limit: usize::MAX,
        fragment,
    };
    (reader, bytes, calls)
}

pub fn message(record: ReplayRecord) -> ServerMsg {
    match record {
        ReplayRecord::Msg(message) => message,
        ReplayRecord::Orders { tick, orders } => ServerMsg::Orders { tick, orders },
        ReplayRecord::Heard(heard) => ServerMsg::Heard(heard),
        ReplayRecord::Leave { .. }
        | ReplayRecord::SeatName { .. }
        | ReplayRecord::Camera { .. }
        | ReplayRecord::Keyframe { .. }
        | ReplayRecord::SideFacts(_)
        | ReplayRecord::InferredOrders { .. }
        | ReplayRecord::Quickbuy { .. } => {
            panic!("a recording fact is no live message")
        }
    }
}
