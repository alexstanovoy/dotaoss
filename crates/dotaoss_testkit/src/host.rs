//! Host-side server/wire testing helpers isolated behind `feature = "host"`.

use std::io;
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::time::Duration;

use dotaoss_core::{BUILD_ID, DOTA_ID, rules};
use dotaoss_proto::{
    ClientMsg, HeroId, PlayerId, Role, RulePreset, SeatKey, ServerMsg, SlotId, TickMode,
    WIRE_PREAMBLE_MAGIC, encode_frame_to_vec, encode_preamble,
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
        chat: ChatOpts::DEFAULT,
    }
}

/// Encode the current build's 40-byte preamble followed by one or more [`ClientMsg`] frames.
pub fn encode_session_bytes(messages: &[ClientMsg]) -> Vec<u8> {
    let mut out = encode_preamble(WIRE_PREAMBLE_MAGIC, BUILD_ID).to_vec();
    for msg in messages {
        out.extend_from_slice(&encode_frame_to_vec(msg).expect("client message encodes"));
    }
    out
}

/// Connect a peer on `host`, send the valid preamble and `Hello`, and drain all immediate replies.
pub fn connect_and_hello(
    host: &mut MemoryHost,
    peer_ip: Option<IpAddr>,
    role: Role,
    name: &str,
    key: Option<SeatKey>,
    agent: Option<&str>,
) -> io::Result<(PlayerId, Vec<ServerMsg>)> {
    let id = host.connect_from(peer_ip)?;
    let mut hello = ClientMsg::hello(role, name, key);
    if let (ClientMsg::Hello { agent: slot, .. }, Some(ver)) = (&mut hello, agent) {
        *slot = Some(ver.to_owned());
    }
    let bytes = encode_session_bytes(&[hello]);
    let mut slice = bytes.as_slice();
    while !slice.is_empty() {
        if !host.input(id, &mut slice) {
            break;
        }
    }
    let replies = drain_replies(host, id);
    Ok((id, replies))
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

/// Convenience helper for seating two bots, picking `hero`, readying, and advancing into `Playing`.
pub fn seat_two_bots(host: &mut MemoryHost, hero: HeroId) -> ([PlayerId; 2], [SeatKey; 2]) {
    let mut ids = [PlayerId(0); 2];
    let mut keys = [SeatKey([0; 32]); 2];
    for i in 0..2 {
        let (id, replies) =
            connect_and_hello(host, None, Role::Bot, &format!("bot{i}"), None, None)
                .expect("connect bot");
        let (_, rejoin) = extract_welcome(&replies).expect("welcome");
        assert!(send_msg(host, id, &ClientMsg::PickHero { hero }));
        assert!(send_msg(host, id, &ClientMsg::SetReady(true)));
        ids[i] = id;
        keys[i] = rejoin;
    }
    assert!(host.advance(Duration::ZERO).expect("enter match").is_none());
    (ids, keys)
}

/// Construct a `NonZeroU32` rate cleanly in tests.
pub const fn rate(per_sec: u32) -> NonZeroU32 {
    match NonZeroU32::new(per_sec) {
        Some(n) => n,
        None => panic!("rate must be nonzero"),
    }
}
