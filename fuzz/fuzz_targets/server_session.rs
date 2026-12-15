//! Drive a seeded host with four ordered byte streams. In each piece
//! bits 0–1 select the peer, bit 2 selects raw bytes, and bit 3 holds
//! the following bytes and EOF until that peer receives MatchStart.
#![no_main]

use std::num::NonZeroU32;
use std::time::Duration;

use dotaoss_proto::{
    ClientMsg, MapId, PlayerId, SeatKey, ServerMsg, TickMode, WIRE_PREAMBLE_MAGIC, decode_payload,
    encode_frame_to_vec, encode_preamble,
};
use dotaoss_server::game_loop::{MemoryHost, ServerOpts};
use dotaoss_server::spectators::Spectators;
use libfuzzer_sys::fuzz_target;

/// The referee key the server is started with; the fuzzer finds it in the
/// seeds.
const REFEREE: [u8; 32] = [7; 32];
/// Pieces one input may send.
const MAX_PIECES: usize = 48;
const LOBBY: Duration = Duration::from_millis(30);
const STEP: Duration = Duration::from_millis(1);

fn opts() -> ServerOpts {
    ServerOpts {
        pick_time: Duration::from_millis(40),
        pick_penalty_time: Duration::from_millis(20),
        tactical_time: Duration::ZERO,
        same_heroes: false,
        ability_draft: false,
        chat: dotaoss_server::chat::ChatOpts::DEFAULT,
        mode: TickMode::Realtime,
        tick_rate: 1000,
        players: 2,
        replay: None,
        replay_max_bytes: None,
        meta: None,
        seed: Some(1),
        match_id: None,
        reserved: Vec::new(),
        referee_key: Some(SeatKey(REFEREE)),
        start_after: Some(LOBBY),
        max_connections: Some(8),
        map: MapId(0),
        rules: dotaoss_proto::RulePreset::SoloMid,
        cheats: true,
        lobby_cheats: false,
        immortal_structures: false,
        immortal_heroes: false,
        objectives: None,
        runes: None,
        dummy_seat: false,
        seated_start: false,
        ack_timeout_ticks: 2,
        idle_timeout: Some(Duration::from_secs(5)),
        order_delays: Vec::new(),
        messages_per_sec: NonZeroU32::new(1000).expect("nonzero"),
        max_spectators_per_seat: 2,
        spectators: Spectators::Open,
        heroes: None,
        abandon_unjoined: true,
        empty_after: Some(Duration::from_millis(50)),
        neutral_items: true,
    }
}

/// The bytes one piece puts on the wire.
fn wire(raw: bool, body: &[u8]) -> Option<Vec<u8>> {
    if raw {
        return Some(body.to_vec());
    }
    let mut msg = decode_payload::<ClientMsg>(body).ok()?;
    if let ClientMsg::Hello { key, .. } = &mut msg
        && key.as_ref().is_some_and(|key| key.0 != REFEREE)
    {
        *key = None;
    }
    encode_frame_to_vec(&msg).ok()
}

fn deliver(host: &mut MemoryHost, peer: PlayerId, mut input: &[u8]) {
    while !input.is_empty() {
        let before = input.len();
        if !host.input(peer, &mut input) {
            break;
        }
        assert!(input.len() < before, "a live stream must consume bytes");
    }
}

#[derive(Default)]
struct Script {
    lobby: Vec<u8>,
    playing: Option<Vec<u8>>,
}

fuzz_target!(|data: &[u8]| {
    let mut peers: [Script; 4] = Default::default();
    for piece in dotaoss_fuzz::frames(data).take(MAX_PIECES) {
        let Some((&head, body)) = piece.split_first() else {
            continue;
        };
        if let Some(bytes) = wire(head & 4 != 0, body) {
            let peer = &mut peers[usize::from(head & 3)];
            peer.playing
                .as_mut()
                .unwrap_or(&mut peer.lobby)
                .extend(bytes);
            if head & 8 != 0 {
                peer.playing.get_or_insert_with(Vec::new);
            }
        }
    }
    let mut host = MemoryHost::new(opts()).expect("valid seeded host");
    let mut waiting = Vec::new();
    for script in peers {
        if script.lobby.is_empty() {
            continue;
        }
        let Ok(peer) = host.connect() else { continue };
        let preamble = encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID);
        deliver(&mut host, peer, &preamble);
        deliver(&mut host, peer, &script.lobby);
        match script.playing {
            Some(bytes) => waiting.push((peer, bytes)),
            None => host.disconnect(peer),
        }
    }
    if host.advance(LOBBY).expect("lobby deadline").is_some() {
        return;
    }
    for (peer, bytes) in &waiting {
        while let Some(msg) = host.recv(*peer).expect("server frame") {
            if matches!(msg, ServerMsg::MatchStart { .. }) {
                deliver(&mut host, *peer, bytes);
                break;
            }
        }
    }
    if host
        .advance(STEP)
        .expect("play the submitted orders")
        .is_some()
    {
        return;
    }
    for (peer, _) in waiting {
        host.disconnect(peer);
    }
    // Empty seats expire after 50 ms. Even a paused host polls the empty
    // deadline every 100 ms. Cap the whole run in virtual time.
    for _ in 0..300 {
        if host.advance(STEP).expect("advance empty match").is_some() {
            return;
        }
    }
    panic!("host failed to end after every peer disconnected");
});
