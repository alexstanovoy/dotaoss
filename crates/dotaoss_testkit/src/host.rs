//! Host-side server/wire testing helpers isolated behind `feature = "host"`.

use std::time::Duration;

use dotaoss_core::{DOTA_ID, rules};
use dotaoss_proto::{
    ClientMsg, PlayerId, RulePreset, SeatKey, ServerMsg, SlotId, TickMode, encode_frame_to_vec,
};

pub use dotaoss_server::OrderDelay;
pub use dotaoss_server::chat::{ChatOpts, SeatChat};
pub use dotaoss_server::game_loop::{
    LOBBY_BROADCAST_INTERVAL, MatchEnd, MemoryHost, ServerOpts, check_opts,
};
pub use dotaoss_server::lobby::{ReservedSeat, VersionSource};
pub use dotaoss_server::outside::{LimitClock, ManualClock, Outside, StopRequest, TimeLimit};
pub use dotaoss_server::spectators::Spectators;
pub use dotaoss_wire as wire;
pub use dotaoss_wire::MonoTime;
pub use dotaoss_wire::memory::{FaultPipe, Link, encode_deflate_bomb_frame};
pub use dotaoss_wire::server::{
    Breach, DEFAULT_MESSAGES_PER_SEC, HELLO_DEADLINE, MAX_QUEUED_CLIENT_MESSAGES,
    MAX_QUEUED_MESSAGES_PER_PEER, MAX_WATCHERS_PER_GROUP, NetEvent,
};

/// Build default deterministic [`ServerOpts`] for in-memory host tests (seeded, no files).
pub fn default_opts(seed: u64) -> ServerOpts {
    ServerOpts {
        mode: TickMode::Realtime,
        tick_rate: 30,
        players: 2,
        replay: None,
        replay_max_bytes: None,
        meta: None,
        seed: Some(seed),
        match_id: None,
        reserved: Vec::new(),
        referee_key: None,
        start_after: None,
        max_connections: None,
        map: DOTA_ID,
        rules: RulePreset::SoloMid,
        cheats: false,
        lobby_cheats: false,
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        objectives: None,
        runes: None,
        dummy_seat: false,
        seated_start: false,
        ack_timeout_ticks: 30,
        idle_timeout: Some(Duration::from_secs(5)),
        order_delays: Vec::new(),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        max_spectators_per_seat: 7,
        spectators: Spectators::Off,
        heroes: None,
        abandon_unjoined: false,
        empty_after: None,
        pick_time: Duration::from_secs(rules::PICK_SECS),
        pick_penalty_time: Duration::from_secs(rules::PICK_PENALTY_SECS),
        tactical_time: Duration::ZERO,
        same_heroes: true,
        ability_draft: false,
        chat: ChatOpts::DEFAULT,
    }
}

/// Send one [`ClientMsg`] frame over an already-preamble-authenticated peer on `host`.
pub fn send_msg(host: &mut MemoryHost, peer: PlayerId, msg: &ClientMsg) -> bool {
    let frame = encode_frame_to_vec(msg).expect("client message encodes");
    let mut slice = frame.as_slice();
    let mut ok = true;
    while !slice.is_empty() {
        ok = host.input(peer, &mut slice);
        if !ok {
            break;
        }
    }
    ok
}

/// Drain every immediately available [`ServerMsg`] from `peer` on `host`.
pub fn drain_replies(host: &mut MemoryHost, peer: PlayerId) -> Vec<ServerMsg> {
    let mut out = Vec::new();
    while let Ok(Some(msg)) = host.recv(peer) {
        out.push(msg);
    }
    out
}

/// Extract `(slot, rejoin_key)` from a slice of replies containing `ServerMsg::Welcome`.
pub fn extract_welcome(replies: &[ServerMsg]) -> Option<(Option<SlotId>, SeatKey)> {
    replies.iter().find_map(|msg| match *msg {
        ServerMsg::Welcome { slot, rejoin, .. } => Some((slot, rejoin)),
        _ => None,
    })
}
