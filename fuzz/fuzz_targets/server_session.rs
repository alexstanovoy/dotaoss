//! The real host consumes up to four in-memory byte streams, including
//! raw fragments and framed messages. Each stream ends at EOF. No port,
//! SIGPIPE handler or reader threads in the harness.
//!
//! In each piece, bits 0–1 select the peer and bit 2 selects raw bytes.
//! Keep the corpus format compatible with the session seed generator.
#![no_main]

use std::io::Cursor;
use std::num::NonZeroU32;
use std::time::Duration;

use bota_proto::{ClientMsg, MapId, SeatKey, TickMode, decode_payload, encode_frame_to_vec};
use bota_server::game_loop::{MatchEnd, ServerOpts, run_with};
use bota_server::net::{FrameStream, Listeners};
use bota_server::outside::{Outside, StopRequest, TimeLimit};
use bota_server::spectators::Spectators;
use libfuzzer_sys::fuzz_target;

/// The referee key the server is started with; the fuzzer finds it in the
/// seeds.
const REFEREE: [u8; 32] = [7; 32];
/// Pieces one input may send.
const MAX_PIECES: usize = 48;

fn opts() -> ServerOpts {
    ServerOpts {
        pick_time: Duration::from_millis(40),
        pick_penalty_time: Duration::from_millis(20),
        tactical_time: Duration::ZERO,
        same_heroes: false,
        chat: bota_server::chat::ChatOpts::DEFAULT,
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
        start_after: Some(Duration::from_millis(30)),
        max_connections: Some(8),
        map: MapId(0),
        rules: bota_proto::RulePreset::SoloMid,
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

fuzz_target!(|data: &[u8]| {
    let mut peers: [Vec<u8>; 4] = std::array::from_fn(|_| Vec::new());
    for piece in bota_fuzz::frames(data).take(MAX_PIECES) {
        let Some((&head, body)) = piece.split_first() else {
            continue;
        };
        if let Some(bytes) = wire(head & 4 != 0, body) {
            peers[usize::from(head & 3)].extend_from_slice(&bytes);
        }
    }
    let streams = peers
        .into_iter()
        .filter(|input| !input.is_empty())
        .map(|input| Box::new(Cursor::new(input)) as Box<dyn FrameStream>)
        .collect();
    let listeners = Listeners::in_memory(streams).expect("four peers fit");
    let guard = TimeLimit::new(Duration::from_secs(20), Duration::ZERO);
    let end = run_with(listeners, opts(), Outside::new(guard, StopRequest::NEVER))
        .expect("the match ends cleanly after EOF");
    assert!(
        !matches!(end, MatchEnd::Aborted { .. }),
        "the server never ended"
    );
});
