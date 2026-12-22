//! Differential fuzzer for `Outbox`: the limits of its channel and of its queue, the byte
//! accounting, the first tick kept whole, everything else told once and in order, and chat kept
//! out of the compressed stream.
#![no_main]

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use dotaoss_proto::{
    Audience, Body, EntityId, EventKind, FrameReader, FullRecord, Heard, ItemId, Line,
    MAX_SKIPPED_TICKS, MatchInfo, PauseView, PickPhase, RulePreset, SeatOrder, ServerMsg,
    SideRecord, SkippedTick, SlotId, SlotOrder, Speaker, Team, Tick, TickMode, Ticks, WorldView,
    encode_frame_to_vec,
};
use dotaoss_wire::server::{
    Linger, MAX_OUTBOX_BYTES, MAX_OUTBOX_CHANNEL_BYTES, Outbox, OutboxDriver, OutboxPoll,
    OutboxReader, Parting,
};
use dotaoss_wire::{MonoTime, Unpacker};
use libfuzzer_sys::fuzz_target;

const MAX_OPS: usize = 96;
const MAX_QUEUE: usize = 1024;
const MAX_URGENT: usize = 8;
/// Large frames made in one run at most: enough to pass the byte budget.
const MAX_LARGE_FRAMES: usize = 24;
/// Ticks and frames pushed in a row in one run at most: enough to fill the channel or the queue,
/// and for a peer to fall behind for good.
const MAX_IN_A_ROW: usize = 2 * (MAX_SKIPPED_TICKS + 2);
/// Marks the id of an answer to a probe, which may be left out, unlike the frames counted by it.
const ANSWER: u32 = 1 << 31;

struct Cursor<'a> {
    data: &'a [u8],
}

impl Cursor<'_> {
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

fn frame(msg: &ServerMsg) -> Vec<u8> {
    encode_frame_to_vec(msg).expect("a message of the server encodes")
}

/// About 400 KiB of a message the peer decodes.
fn large_frame() -> &'static [u8] {
    static FRAME: OnceLock<Vec<u8>> = OnceLock::new();
    FRAME.get_or_init(|| {
        let info = MatchInfo {
            match_id: 1,
            map: dotaoss_core::DEMO_ID,
            tick_rate: 30,
            trees: Vec::new(),
            terrain_cells: 4,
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
        frame(&ServerMsg::MatchStart {
            info: Box::new(info),
        })
    })
}

/// A tick as a full record or as one side's, for the pause update of its tick when `pause` is set.
fn tick_message(
    full: bool,
    tick: Tick,
    events: Vec<EventKind>,
    pause: Option<PauseView>,
) -> ServerMsg {
    if full {
        return ServerMsg::Spectate(Box::new(FullRecord {
            tick,
            view: WorldView {
                tick,
                pause,
                ..WorldView::default()
            },
            events,
        }));
    }
    let mut record = SideRecord::empty(Team::Radiant);
    record.tick = tick;
    record.view.tick = tick;
    record.view.viewer = Some(Team::Radiant);
    record.view.pause = pause;
    record.events = events;
    ServerMsg::Tick(Box::new(record))
}

/// What a peer was sent, or what it was told: the ticks and their events, the chat lines and the
/// frames that must arrive.
#[derive(Default)]
struct Told {
    ticks: Vec<(Tick, Vec<EventKind>)>,
    chats: usize,
    frames: u32,
}

/// The other end of the connection: reads the frames as they come and unpacks them.
#[derive(Default)]
struct Peer {
    frames: FrameReader,
    unpacker: Unpacker,
    told: Told,
}

impl Peer {
    fn read(&mut self, mut bytes: &[u8]) {
        // The large frame is told by its bytes, as to decode it each time takes most of a run.
        while let Some(rest) = bytes.strip_prefix(large_frame()) {
            bytes = rest;
        }
        while !bytes.is_empty() {
            let room = self.frames.remaining_room().max(1).min(bytes.len());
            let (chunk, rest) = bytes.split_at(room);
            bytes = rest;
            self.frames.push(chunk).expect("a valid stream of frames");
            while let Some(message) = self.frames.next_message().expect("a decodable frame") {
                self.unpack(message);
            }
        }
    }

    fn unpack(&mut self, message: ServerMsg) {
        if let Some(plain) = self.unpacker.take(message).expect("a valid batch") {
            self.hear(plain, false);
        }
        while let Some(packed) = self.unpacker.next_message().expect("a valid packed frame") {
            self.hear(packed, true);
        }
    }

    fn hear(&mut self, message: ServerMsg, packed: bool) {
        match message {
            ServerMsg::Heard(_) => {
                assert!(!packed, "a chat line was compressed");
                self.told.chats += 1;
            }
            ServerMsg::Echo { id } if id & ANSWER == 0 => {
                assert_eq!(
                    id, self.told.frames,
                    "a frame was lost or told out of order"
                );
                self.told.frames += 1;
            }
            ServerMsg::Tick(record) => {
                self.see(record.tick, record.view.skipped_ticks, record.events);
            }
            ServerMsg::Spectate(record) => {
                self.see(record.tick, record.view.skipped_ticks, record.events);
            }
            _ => {}
        }
    }

    fn see(&mut self, tick: Tick, skipped: Vec<SkippedTick>, events: Vec<EventKind>) {
        let ticks = &mut self.told.ticks;
        let pause_update = ticks.last().is_some_and(|(last, _)| *last == tick);
        if pause_update {
            assert!(
                skipped.is_empty() && events.is_empty(),
                "a tick was told twice"
            );
            return;
        }
        assert!(
            !ticks.is_empty() || skipped.is_empty(),
            "the first tick took the place of others"
        );
        ticks.extend(
            skipped
                .into_iter()
                .map(|skipped| (skipped.tick, skipped.events)),
        );
        ticks.push((tick, events));
    }
}

/// How the writer ended.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    HungUp,
    Aborted,
}

/// One connection's outbox, what went in, and the peer that reads what comes out.
struct Run {
    outbox: Outbox,
    reader: OutboxReader,
    driver: OutboxDriver,
    now: MonoTime,
    full_records: bool,
    pushed: Told,
    peer: Peer,
    closed: bool,
    end: Option<End>,
    events: u32,
    large_frames: usize,
    in_a_row: usize,
}

impl Run {
    fn new(full_records: bool) -> Self {
        let (outbox, reader, _sent) = Outbox::pair(&Linger::SERVED);
        Self {
            outbox,
            reader,
            driver: OutboxDriver::new(MonoTime::ZERO),
            now: MonoTime::ZERO,
            full_records,
            pushed: Told::default(),
            peer: Peer::default(),
            closed: false,
            end: None,
            events: 0,
            large_frames: 0,
            in_a_row: 0,
        }
    }

    fn step(&mut self, op: u8, cursor: &mut Cursor<'_>) {
        let flag = op & 0x80 != 0;
        match (op & 0x7F) % 11 {
            0 => self.push_frame(cursor),
            1 => self.outbox.push_lobby(frame(&ServerMsg::LobbyState {
                slots: Vec::new(),
                same_heroes: flag,
                pick: Box::new(PickPhase::Waiting),
                heroes: Vec::new(),
            })),
            2 => self.push_chat(usize::from(cursor.u8().unwrap_or(4) % 32)),
            3 => self.outbox.push_urgent(frame(&ServerMsg::Echo {
                id: ANSWER | u32::from(cursor.u16().unwrap_or(1)),
            })),
            4 => self.outbox.compress(),
            5 => self.push_tick(u32::from(cursor.u8().unwrap_or(1) % 6), flag),
            6 => self.push_pause_update(),
            7 => {
                let left = MAX_IN_A_ROW - self.in_a_row;
                let count = left.min(usize::from(cursor.u16().unwrap_or(2)));
                self.in_a_row += count;
                for _ in 0..count {
                    if flag {
                        self.push_counted();
                    } else {
                        self.push_tick(0, false);
                    }
                }
            }
            8 => {
                self.reader.drain_for_fuzz();
                self.check_drained();
            }
            9 => {
                let wait = u64::from(cursor.u16().unwrap_or(10) % 6000);
                self.now = self.now.saturating_add(Duration::from_millis(wait));
                self.write();
            }
            _ if flag => self.outbox.abort(),
            _ => {
                self.closed = true;
                self.outbox.close(Parting::MatchOver);
            }
        }
        self.check();
    }

    /// Whether what is pushed now is owed to the peer.
    fn owed(&self) -> bool {
        !self.closed && !self.outbox.is_aborted()
    }

    fn push_counted(&mut self) {
        let id = self.pushed.frames;
        self.pushed.frames += u32::from(self.owed());
        self.outbox.push(frame(&ServerMsg::Echo { id }));
    }

    fn push_frame(&mut self, cursor: &mut Cursor<'_>) {
        let orders = match cursor.u8().unwrap_or(0) % 6 {
            0 => return self.push_counted(),
            1 => 1,
            2 => 8,
            3 => 32,
            5 => {
                if let Some(large) = self.large_frame() {
                    self.outbox.push(large);
                }
                return;
            }
            _ => 64,
        };
        self.outbox.push(frame(&ServerMsg::Orders {
            tick: Tick::ZERO,
            orders: vec![SlotOrder::seat(SlotId::of::<0>(), SeatOrder::Glyph); orders],
        }));
    }

    fn large_frame(&mut self) -> Option<Vec<u8>> {
        let left = self.large_frames < MAX_LARGE_FRAMES;
        self.large_frames += usize::from(left);
        left.then(|| large_frame().to_vec())
    }

    fn push_chat(&mut self, length: usize) {
        self.pushed.chats += usize::from(self.owed());
        self.outbox.push_chat(frame(&ServerMsg::Heard(Heard {
            tick: None,
            from: Speaker::Seat(SlotId::of::<0>()),
            line: Line {
                to: Audience::All,
                body: Body::Text("a".repeat(length)),
            },
        })));
    }

    /// Pushes the next tick with events no other has, and a large observation if asked.
    fn push_tick(&mut self, events: u32, observed: bool) {
        if !self.owed() {
            return;
        }
        let tick = self
            .pushed
            .ticks
            .last()
            .map_or(1, |(last, _)| last.index() + 1);
        let tick = Tick::new(tick);
        let events: Vec<EventKind> = (0..events)
            .map(|nth| EventKind::ItemUsed {
                caster: Some(EntityId::new(self.events + nth, 1)),
                item: ItemId::BOOTS,
                at: None,
                target: None,
            })
            .collect();
        self.events += events.len() as u32;
        let observation = observed.then(|| self.large_frame()).flatten();
        self.pushed.ticks.push((tick, events.clone()));
        self.outbox.push_tick(
            frame(&tick_message(self.full_records, tick, events.clone(), None)),
            tick,
            Arc::from(events),
            observation,
            false,
        );
    }

    fn push_pause_update(&mut self) {
        let Some(&(tick, _)) = self.pushed.ticks.last() else {
            return;
        };
        let pause = PauseView {
            paused_by: Some(SlotId::of::<0>()),
            resume_countdown: Ticks::ZERO,
            unpause_lock: Ticks::new(30),
        };
        let update = tick_message(self.full_records, tick, Vec::new(), Some(pause));
        self.outbox
            .push_tick(frame(&update), tick, Arc::from([]), None, true);
    }

    /// Lets the writer put one batch on the wire. False once it has nothing to send.
    fn write(&mut self) -> bool {
        if self.end.is_some() {
            return false;
        }
        match self.driver.poll(&mut self.reader, self.now) {
            OutboxPoll::Bytes(bytes) => {
                self.peer.read(&bytes);
                return true;
            }
            OutboxPoll::Wait => {}
            OutboxPoll::HangUp(_) => self.end = Some(End::HungUp),
            OutboxPoll::Abort => self.end = Some(End::Aborted),
        }
        self.check_drained();
        false
    }

    fn check(&self) {
        let reader = &self.reader;
        assert!(reader.queue_len() <= MAX_QUEUE);
        assert!(reader.urgent_len() <= MAX_URGENT);
        assert!(reader.lobby_count() <= 1);
        assert!(reader.max_skipped_len() <= MAX_SKIPPED_TICKS);
        assert!(reader.queued_bytes() <= MAX_OUTBOX_BYTES);
        assert_eq!(reader.queued_bytes(), reader.recomputed_bytes());
        assert!(self.outbox.channel_bytes() <= MAX_OUTBOX_CHANNEL_BYTES);
    }

    /// Everything pushed has gone from the channel to the queue, or nowhere.
    fn check_drained(&self) {
        let reader = &self.reader;
        assert_eq!(self.outbox.channel_bytes(), 0);
        if self.outbox.is_aborted() {
            assert_eq!(reader.queued_bytes(), 0);
            assert_eq!(reader.queue_len(), 0);
            assert_eq!(reader.urgent_len(), 0);
        }
    }

    /// Lets everything queued out and compares what the peer was told with what was pushed.
    fn finish(mut self) {
        self.outbox.close(Parting::MatchOver);
        while self.write() {
            self.check();
        }
        let (told, pushed) = (&self.peer.told, &self.pushed);
        // The first tick among them, whole: what a peer is told is never less than what came
        // before it, even on a connection that is dropped.
        assert!(
            pushed.ticks.starts_with(&told.ticks),
            "a tick or an event was lost, told twice or out of order"
        );
        assert!(told.chats <= pushed.chats);
        assert!(told.frames <= pushed.frames);
        if self.end == Some(End::HungUp) && !self.outbox.is_aborted() {
            assert_eq!(told.ticks.len(), pushed.ticks.len(), "a tick never came");
            assert_eq!(told.chats, pushed.chats, "a chat line never came");
            assert_eq!(told.frames, pushed.frames, "a frame never came");
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let mut cursor = Cursor { data };
    let Some(full_records) = cursor.u8() else {
        return;
    };
    let mut run = Run::new(full_records & 1 != 0);
    for _ in 0..MAX_OPS {
        let Some(op) = cursor.u8() else {
            break;
        };
        run.step(op, &mut cursor);
    }
    run.finish();
});
