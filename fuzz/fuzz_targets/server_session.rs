//! The real host consumes up to four in-memory byte streams, including
//! raw fragments and framed messages. Each stream ends at EOF. No port,
//! SIGPIPE handler or reader threads in the harness.
//!
//! In each piece, bits 0–1 select the peer and bit 2 selects raw bytes.
//! Bit 3 delays the following bytes and EOF until MatchStart.
#![no_main]

use std::io::{self, Cursor};
use std::num::NonZeroU32;
use std::sync::mpsc;
use std::time::Duration;

use bota_proto::{
    ClientMsg, MapId, PlayerId, SeatKey, ServerMsg, TickMode, decode_payload, encode_frame_to_vec,
};
use bota_server::game_loop::{MatchEnd, ServerOpts, run_with};
use bota_server::net::{FrameSink, FrameSource, FrameStream, Listeners, ReadEnd, Split};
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

/// A finite stream may have one barrier, after a complete lobby frame.
/// Both halves still go through the production length and payload checks.
#[derive(Default)]
struct Script {
    lobby: Vec<u8>,
    playing: Option<Vec<u8>>,
}

impl FrameStream for Script {
    fn split(self: Box<Self>, id: PlayerId, timeout: Option<Duration>) -> io::Result<Split> {
        let first = Box::new(Cursor::new(self.lobby)).split(id, timeout)?;
        let Some(playing) = self.playing else {
            return Ok(first);
        };
        let second = Box::new(Cursor::new(playing)).split(id, timeout)?;
        let (signal, ready) = mpsc::channel();
        Ok(Split {
            source: Box::new(Input {
                source: first.source,
                after: Some((ready, second.source)),
            }),
            sink: Box::new(Output {
                stream: Default::default(),
                signal: Some(signal),
            }),
            socket: None,
        })
    }
}

struct Input {
    source: Box<dyn FrameSource>,
    after: Option<(mpsc::Receiver<()>, Box<dyn FrameSource>)>,
}

impl FrameSource for Input {
    fn next_frame(&mut self) -> Result<Vec<u8>, ReadEnd> {
        match self.source.next_frame() {
            Err(ReadEnd::Gone) if self.after.is_some() => {
                let (ready, next) = self.after.take().ok_or(ReadEnd::Gone)?;
                ready.recv().map_err(|_| ReadEnd::Gone)?;
                self.source = next;
                self.source.next_frame()
            }
            result => result,
        }
    }
}

struct Output {
    stream: bota_wire::client::Stream,
    signal: Option<mpsc::Sender<()>>,
}

impl FrameSink for Output {
    fn send_frames(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        let mut input = bytes.as_slice();
        while self.signal.is_some() {
            match self.stream.next(&mut input)? {
                Some(ServerMsg::MatchStart { .. }) => {
                    if let Some(signal) = self.signal.take() {
                        let _ = signal.send(());
                    }
                }
                Some(_) => {}
                None => break,
            }
        }
        Ok(())
    }

    fn hang_up(&mut self) {
        self.signal = None;
    }
    fn shut_read(&mut self) {
        self.signal = None;
    }
}

fuzz_target!(|data: &[u8]| {
    let mut peers: [Script; 4] = Default::default();
    for piece in bota_fuzz::frames(data).take(MAX_PIECES) {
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
    let streams = peers
        .into_iter()
        .filter(|peer| !peer.lobby.is_empty())
        .map(|peer| Box::new(peer) as Box<dyn FrameStream>)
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
