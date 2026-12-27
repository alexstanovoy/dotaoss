use std::io::{self, Cursor, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dotaoss_proto::{
    FullRecord, HeroId, MapEdition, MapId, MatchInfo, OwnPlayerView, Pick, PlayerView,
    ReplayHeader, ReplayRecord, ServerMsg, SlotId, Team, Tick, TickMode, Ticks, WorldView,
    encode_frame_to_vec, encode_replay_header,
};

pub fn match_start(tick_rate: u16) -> ReplayRecord {
    ReplayRecord::Msg(ServerMsg::MatchStart {
        info: Box::new(MatchInfo {
            match_id: 1,
            map: MapId(0),
            map_edition: MapEdition::From7023,
            tick_rate,
            mode: TickMode::Lockstep,
            picks: vec![Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::PUDGE,
            }],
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
                kills: 0,
                deaths: 0,
                assists: 0,
                respawn_left: Ticks::ZERO,
                seen_at: Some(tick),
                bought_back_at: None,
                abandoned: false,
                connected: true,
                own: Some(OwnPlayerView::default()),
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

/// This build's raw 56-byte replay header: what a replay file starts with.
pub fn header() -> Vec<u8> {
    encode_replay_header(ReplayHeader::current(dotaoss_core::BUILD_ID)).to_vec()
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
        | ReplayRecord::Camera { .. }
        | ReplayRecord::Keyframe { .. }
        | ReplayRecord::SideFacts(_)
        | ReplayRecord::InferredOrders { .. }
        | ReplayRecord::Quickbuy { .. }
        | ReplayRecord::LobbyClock { .. }
        | ReplayRecord::DraftFacts(_) => {
            panic!("a recording fact is no live message")
        }
    }
}
