//! Differential fuzzer for `Outbox` queuing, 8 MiB byte-budget enforcement, tick coalescing,
//! compression isolation for chat, and exact event preservation.
#![no_main]

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use dotaoss_proto::{
    Audience, Body, EntityId, EventKind, FrameReader, FullRecord, Heard, ItemId, Line,
    MAX_SKIPPED_TICKS, MatchInfo, PauseView, PickPhase, RulePreset, SeatOrder, ServerMsg,
    SideRecord, SlotId, SlotOrder, Speaker, Team, Tick, TickMode, Ticks, WorldView,
    encode_frame_to_vec,
};
use dotaoss_wire::server::{
    Linger, MAX_OUTBOX_BYTES, MAX_OUTBOX_CHANNEL_BYTES, Outbox, OutboxDriver, OutboxPoll, Parting,
};
use dotaoss_wire::{MonoTime, Unpacker};
use libfuzzer_sys::fuzz_target;

const MAX_OPS: usize = 96;
const MAX_QUEUE: usize = 1024;
const MAX_URGENT: usize = 8;

struct Cursor<'a> {
    data: &'a [u8],
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    fn u8(&mut self) -> Option<u8> {
        let (&first, rest) = self.data.split_first()?;
        self.data = rest;
        Some(first)
    }

    fn u16(&mut self) -> Option<u16> {
        let (chunk, rest) = self.data.split_at_checked(2)?;
        self.data = rest;
        Some(u16::from_le_bytes([chunk[0], chunk[1]]))
    }
}

fn make_event(seq: u32) -> EventKind {
    EventKind::ItemUsed {
        caster: Some(EntityId::new(seq, 1)),
        item: ItemId::BOOTS,
        at: None,
        target: None,
    }
}

fn large_valid_frame() -> &'static [u8] {
    static FRAME: OnceLock<Vec<u8>> = OnceLock::new();
    FRAME.get_or_init(|| {
        let info = MatchInfo {
            match_id: 1,
            map: dotaoss_core::DEMO_ID,
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 4,
            // 100k terrain runs (< MAX_TERRAIN_RUNS = 262,144) -> ~400 KiB valid decodable frame.
            terrain_rle: vec![(u16::MAX, 0x80); 100_000],
            opaque_cells: Vec::new(),
            mode: TickMode::Lockstep,
            picks: Vec::new(),
            shop: Vec::new(),
            fountains: [
                dotaoss_proto::Vec2::from_ints(500, 500),
                dotaoss_proto::Vec2::from_ints(3500, 3500),
            ],
            cheats: false,
            catalogue: 0,
            secret_shops: Vec::new(),
            neutral_items: false,
            rules: dotaoss_core::rules_for(dotaoss_core::DEMO_ID, RulePreset::HeroDemo),
        };
        encode_frame_to_vec(&ServerMsg::MatchStart {
            info: Box::new(info),
        })
        .expect("large MatchStart encodes")
    })
}

fn check_invariants(outbox: &Outbox, reader: &dotaoss_wire::server::OutboxReader) {
    assert!(
        reader.queue_len() <= MAX_QUEUE,
        "outbox queue_len {} exceeded {MAX_QUEUE}",
        reader.queue_len()
    );
    assert!(
        reader.urgent_len() <= MAX_URGENT,
        "outbox urgent_len {} exceeded {MAX_URGENT}",
        reader.urgent_len()
    );
    assert!(
        reader.lobby_count() <= 1,
        "outbox held {} lobby frames (> 1)",
        reader.lobby_count()
    );
    assert!(
        reader.max_skipped_len() <= MAX_SKIPPED_TICKS,
        "outbox max_skipped_len {} exceeded {MAX_SKIPPED_TICKS}",
        reader.max_skipped_len()
    );
    assert!(
        reader.queued_bytes() <= MAX_OUTBOX_BYTES,
        "outbox queued_bytes {} exceeded {MAX_OUTBOX_BYTES}",
        reader.queued_bytes()
    );
    assert_eq!(
        reader.queued_bytes(),
        reader.recomputed_bytes(),
        "outbox byte accounting drifted"
    );
    assert!(
        outbox.channel_bytes() <= MAX_OUTBOX_CHANNEL_BYTES,
        "outbox channel_bytes {} exceeded {MAX_OUTBOX_CHANNEL_BYTES}",
        outbox.channel_bytes()
    );
}

fn decode_wire_chunk(
    bytes: &[u8],
    frame_reader: &mut FrameReader,
    unpacker: &mut Unpacker,
    observed_events: &mut Vec<EventKind>,
    observed_chats: &mut usize,
) {
    let mut offset = 0usize;
    while offset < bytes.len() {
        let room = frame_reader.remaining_room().max(1);
        let take = (bytes.len() - offset).min(room);
        frame_reader
            .push(&bytes[offset..offset + take])
            .expect("server outbox emitted valid frame stream");
        offset += take;
        while let Some(top) = frame_reader
            .next_message::<ServerMsg>()
            .expect("server outbox emitted decodable frame")
        {
            match top {
                ServerMsg::Heard(_) => {
                    // Chat must ALWAYS arrive as an uncompressed top-level frame.
                    *observed_chats += 1;
                }
                other => {
                    if let Some(direct) = unpacker.take(other).expect("valid compressed batch") {
                        collect_events(&direct, observed_events, observed_chats, false);
                    }
                    while let Some(inner) = unpacker
                        .next_message()
                        .expect("valid inner compressed frame")
                    {
                        collect_events(&inner, observed_events, observed_chats, true);
                    }
                }
            }
        }
    }
}

fn collect_events(
    msg: &ServerMsg,
    observed_events: &mut Vec<EventKind>,
    observed_chats: &mut usize,
    from_compressed: bool,
) {
    match msg {
        ServerMsg::Heard(_) => {
            assert!(
                !from_compressed,
                "chat frame must never be packed inside ServerMsg::Compressed"
            );
            *observed_chats += 1;
        }
        ServerMsg::Tick(record) => {
            for skipped in &record.view.skipped_ticks {
                observed_events.extend(skipped.events.iter().cloned());
            }
            observed_events.extend(record.events.iter().cloned());
        }
        ServerMsg::Spectate(record) => {
            for skipped in &record.view.skipped_ticks {
                observed_events.extend(skipped.events.iter().cloned());
            }
            observed_events.extend(record.events.iter().cloned());
        }
        _ => {}
    }
}

fuzz_target!(|data: &[u8]| {
    if data.is_empty() {
        return;
    }
    let mut cursor = Cursor::new(data);
    let init = cursor.u8().unwrap_or(0);
    let (outbox, mut reader, _sent) = Outbox::pair(&Linger::SERVED);
    outbox.set_seated((init & 1) != 0);
    let use_spectate = (init & 2) != 0;

    let mut now = MonoTime::ZERO;
    let mut driver = OutboxDriver::new(now);
    let mut frame_reader = FrameReader::new();
    let mut unpacker = Unpacker::new();

    let mut expected_events: Vec<EventKind> = Vec::new();
    let mut observed_events: Vec<EventKind> = Vec::new();
    let mut expected_chats = 0usize;
    let mut observed_chats = 0usize;

    let mut next_tick = 1u32;
    let mut last_tick = 0u32;
    let mut next_event_seq = 1u32;
    let mut closed = false;
    let mut aborted_early = false;
    let mut hung_up = false;
    let mut large_pushes = 0usize;

    for _ in 0..MAX_OPS {
        let Some(op) = cursor.u8() else {
            break;
        };
        match op % 11 {
            0 => {
                // Push regular frame (small Orders within MAX_ORDERS_TOLD, or cached ~400 KiB
                // schema-valid MatchStart to exercise the 8 MiB outbox byte budget).
                let kind = cursor.u8().unwrap_or(0) % 6;
                if kind == 5 && large_pushes < 24 {
                    large_pushes += 1;
                    outbox.push(large_valid_frame().to_vec());
                } else {
                    let count = match kind {
                        0 => 0,
                        1 => 1,
                        2 => 8,
                        3 => 32,
                        _ => 64,
                    };
                    let msg = if count == 0 {
                        ServerMsg::Echo {
                            id: u32::from(cursor.u16().unwrap_or(1)),
                        }
                    } else {
                        ServerMsg::Orders {
                            tick: Tick::new(next_tick),
                            orders: vec![
                                SlotOrder::seat(SlotId::of::<0>(), SeatOrder::Glyph);
                                count
                            ],
                        }
                    };
                    if let Ok(frame) = encode_frame_to_vec(&msg) {
                        outbox.push(frame);
                    }
                }
            }
            1 => {
                // Push lobby state (latest-wins coalescing).
                let msg = ServerMsg::LobbyState {
                    slots: Vec::new(),
                    same_heroes: (op & 0x80) != 0,
                    pick: Box::new(PickPhase::Waiting),
                    heroes: Vec::new(),
                };
                if let Ok(frame) = encode_frame_to_vec(&msg) {
                    outbox.push_lobby(frame);
                }
            }
            2 => {
                // Push chat (never compressed).
                let text_len = usize::from(cursor.u8().unwrap_or(4) % 32);
                let msg = ServerMsg::Heard(Heard {
                    tick: None,
                    from: Speaker::Seat(SlotId::of::<0>()),
                    line: Line {
                        to: Audience::All,
                        body: Body::Text("a".repeat(text_len)),
                    },
                });
                if let Ok(frame) = encode_frame_to_vec(&msg) {
                    if !closed && !outbox.is_aborted() {
                        expected_chats += 1;
                    }
                    outbox.push_chat(frame);
                }
            }
            3 => {
                // Push urgent probe echo.
                let id = u32::from(cursor.u16().unwrap_or(1));
                if let Ok(frame) = encode_frame_to_vec(&ServerMsg::Echo { id }) {
                    outbox.push_urgent(frame);
                }
            }
            4 => {
                // Enable deflate compression.
                outbox.compress();
            }
            5 => {
                // Push advancing tick with unique traceable events and optional workshop frame.
                let event_count = usize::from(cursor.u8().unwrap_or(1) % 6);
                let has_workshop = (op & 0x80) != 0;
                let mut events = Vec::with_capacity(event_count);
                for _ in 0..event_count {
                    events.push(make_event(next_event_seq));
                    next_event_seq = next_event_seq.saturating_add(1);
                }
                let tick = Tick::new(next_tick);
                last_tick = next_tick;
                next_tick = next_tick.saturating_add(1);
                let msg = if use_spectate {
                    ServerMsg::Spectate(Box::new(FullRecord {
                        tick,
                        view: WorldView {
                            tick,
                            ..WorldView::default()
                        },
                        events: events.clone(),
                    }))
                } else {
                    let mut rec = SideRecord::empty(Team::Radiant);
                    rec.tick = tick;
                    rec.view.tick = tick;
                    rec.view.viewer = Some(Team::Radiant);
                    rec.events = events.clone();
                    ServerMsg::Tick(Box::new(rec))
                };
                let workshop = has_workshop
                    .then(|| {
                        encode_frame_to_vec(&ServerMsg::OrderRejected {
                            seq: tick.index(),
                            reason: dotaoss_proto::RejectReason::NotReady,
                        })
                        .ok()
                    })
                    .flatten();
                if let Ok(frame) = encode_frame_to_vec(&msg) {
                    if !closed && !outbox.is_aborted() {
                        expected_events.extend(events.iter().cloned());
                    }
                    outbox.push_tick(frame, tick, Arc::from(events), workshop, false);
                }
            }
            6 => {
                // Push pause update on current tick (carries zero events).
                if last_tick > 0 {
                    let tick = Tick::new(last_tick);
                    let pause = Some(PauseView {
                        paused_by: Some(SlotId::of::<0>()),
                        resume_countdown: Ticks::ZERO,
                        unpause_lock: Ticks::new(30),
                    });
                    let msg = if use_spectate {
                        ServerMsg::Spectate(Box::new(FullRecord {
                            tick,
                            view: WorldView {
                                tick,
                                pause,
                                ..WorldView::default()
                            },
                            events: Vec::new(),
                        }))
                    } else {
                        let mut rec = SideRecord::empty(Team::Radiant);
                        rec.tick = tick;
                        rec.view.tick = tick;
                        rec.view.viewer = Some(Team::Radiant);
                        rec.view.pause = pause;
                        ServerMsg::Tick(Box::new(rec))
                    };
                    if let Ok(frame) = encode_frame_to_vec(&msg) {
                        outbox.push_tick(frame, tick, Arc::from([]), None, true);
                    }
                }
            }
            7 => {
                // Toggle seated/spectator budget policy.
                outbox.set_seated((op & 0x80) != 0);
            }
            8 => {
                // Drain sim->I/O channel into OutboxCore without writing yet (builds queue pressure).
                reader.drain_for_fuzz();
            }
            9 => {
                // Poll writer to emit bytes and advance clock.
                let ms = u64::from(cursor.u16().unwrap_or(10) % 6000);
                now = now.saturating_add(Duration::from_millis(ms));
                if !hung_up {
                    match driver.poll(&mut reader, now) {
                        OutboxPoll::Bytes(bytes) => {
                            decode_wire_chunk(
                                &bytes,
                                &mut frame_reader,
                                &mut unpacker,
                                &mut observed_events,
                                &mut observed_chats,
                            );
                        }
                        OutboxPoll::Wait => {}
                        OutboxPoll::HangUp(_) => {
                            hung_up = true;
                        }
                        OutboxPoll::Abort => {
                            aborted_early = true;
                            hung_up = true;
                        }
                    }
                }
            }
            _ => {
                // Close or Abort.
                if (op & 0x80) != 0 {
                    aborted_early = true;
                    outbox.abort();
                } else {
                    closed = true;
                    outbox.close(Parting::MatchOver);
                }
            }
        }

        reader.drain_for_fuzz();
        check_invariants(&outbox, &reader);
        if outbox.is_aborted() {
            assert_eq!(reader.queued_bytes(), 0);
            assert_eq!(reader.queue_len(), 0);
            assert_eq!(reader.urgent_len(), 0);
        }
    }

    // Drain remaining frames cleanly when not aborted and verify exact event/chat preservation.
    if !closed && !outbox.is_aborted() {
        outbox.close(Parting::MatchOver);
    }
    if !hung_up {
        for _ in 0..4096 {
            match driver.poll(&mut reader, now) {
                OutboxPoll::Bytes(bytes) => {
                    decode_wire_chunk(
                        &bytes,
                        &mut frame_reader,
                        &mut unpacker,
                        &mut observed_events,
                        &mut observed_chats,
                    );
                    check_invariants(&outbox, &reader);
                }
                OutboxPoll::Wait => break,
                OutboxPoll::HangUp(_) => {
                    hung_up = true;
                    break;
                }
                OutboxPoll::Abort => {
                    aborted_early = true;
                    break;
                }
            }
        }
    }

    if !aborted_early && !outbox.is_aborted() && hung_up {
        assert_eq!(
            observed_events, expected_events,
            "coalesced/compressed outbox lost, duplicated, or reordered tick events"
        );
        assert_eq!(
            observed_chats, expected_chats,
            "outbox lost or duplicated uncompressed chat frames"
        );
    }
});
