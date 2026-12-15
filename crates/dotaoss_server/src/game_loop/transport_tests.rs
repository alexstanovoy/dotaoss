//! Drive the match clock and transport independently of the host scheduler.

use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::SyncSender;

use dotaoss_client::{Ingested, IssuedOrder, Seat, Seated, SessionOptions};
use dotaoss_proto::{FrameReader, Order, SkippedTick, Target};

use super::*;
use crate::net::{FrameSink, FrameSource, ReadEnd, Split, test_socket_pair};

const IDLE: Duration = Duration::from_secs(2);
const HANG_GUARD: Duration = Duration::from_secs(120);
const KEYS: [SeatKey; 2] = [SeatKey([1; 32]), SeatKey([2; 32])];
const HERO: HeroId = HeroId::SHADOW_FIEND;

fn server(mode: TickMode, tick_rate: u16, idle: Option<Duration>) -> Server {
    let opts = ServerOpts {
        mode,
        tick_rate,
        idle_timeout: idle,
        rules: dotaoss_proto::RulePreset::SoloMid,
        ack_timeout_ticks: 900,
        ..crate::net::tests::realtime(5)
    };
    let secrets = draw_secrets(opts.seed, None).unwrap();
    configured_server(
        opts,
        secrets,
        ReplayWriter::disabled(),
        channel(),
        Outside::default(),
        AdmissionDeadlines::default(),
        TestHooks::default(),
    )
}

fn peer(server: &mut Server) -> PlayerId {
    let id = server.allocate_player_id().unwrap();
    let conn = Connection::without_writer(id, &server.connection_terms());
    server.conns.push(conn);
    id
}

fn hello(name: &str, key: SeatKey) -> ClientMsg {
    ClientMsg::hello(Role::Bot, name, Some(key))
}

fn lobby_send(server: &mut Server, id: PlayerId, msg: ClientMsg) {
    let event = server.conn(id).unwrap().test_input(msg);
    server.hear_in_lobby(event);
}

fn ready(server: &mut Server, id: PlayerId) {
    lobby_send(
        server,
        id,
        ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(HERO)),
    );
    lobby_send(
        server,
        id,
        ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(true)),
    );
}

fn messages(bytes: &[u8]) -> Vec<ServerMsg> {
    let mut reader = FrameReader::new();
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let take = rest.len().min(reader.remaining_room());
        reader.push(&rest[..take]).expect("push");
        rest = &rest[take..];
        while let Some(msg) = reader.next_message().expect("a complete frame") {
            out.push(msg);
        }
    }
    out
}

fn output(server: &Server, id: PlayerId) -> Vec<ServerMsg> {
    let conn = server.conn(id).unwrap();
    std::iter::from_fn(|| conn.test_output())
        .flat_map(|bytes| messages(&bytes))
        .collect()
}

fn seated(msg: &ServerMsg) -> Option<Seated> {
    seated_with_rejoin(msg).map(|(seated, _)| seated)
}

fn seated_with_rejoin(msg: &ServerMsg) -> Option<(Seated, SeatKey)> {
    match *msg {
        ServerMsg::Welcome {
            player_id,
            slot: Some(slot),
            tick_rate,
            mode,
            rejoin,
        } => Some((
            Seated {
                player: player_id,
                slot,
                tick_rate,
                mode,
                hero: Some(HERO),
                rejoin: Some(rejoin),
            },
            rejoin,
        )),
        _ => None,
    }
}

struct Match {
    server: Server,
    cfg: MatchConfig,
    game: WorldMatch,
    inbox: Inbox,
    pace: Pace,
    replay: ReplayWriter,
}

impl Match {
    fn start(mut server: Server) -> Self {
        assert!(server.run_pick_clock(server.clock.now()));
        let Lobby::Match(cfg) = server.close_lobby() else {
            panic!("both seats are ready");
        };
        cfg.validate().unwrap();
        let mut game =
            WorldMatch::from_config(&cfg, &server.opts.order_delays, server.opts.chat.seats)
                .expect("valid match");
        server.sync_match_seats(&mut game);
        let mut replay = ReplayWriter::disabled();
        let (pace, inbox) = server.begin_match(&cfg, &mut replay);
        Self {
            server,
            cfg: *cfg,
            game,
            inbox,
            pace,
            replay,
        }
    }

    fn two_seats(mode: TickMode, rate: u16) -> (Self, [PlayerId; 2]) {
        let mut server = server(mode, rate, None);
        let ids = KEYS.map(|key| {
            let id = peer(&mut server);
            lobby_send(&mut server, id, hello("player", key));
            ready(&mut server, id);
            id
        });
        (Self::start(server), ids)
    }

    fn event(&mut self, event: NetEvent) {
        assert!(!self.server.match_event(
            event,
            &mut self.game,
            &self.cfg,
            &mut self.inbox,
            &mut self.replay
        ));
    }

    fn input(&mut self, id: PlayerId, msg: ClientMsg) {
        self.event(self.server.conn(id).unwrap().test_input(msg));
    }

    fn elapsed(&self) -> Duration {
        self.pace.period * sim_tick(&self.game)
    }

    fn step(&mut self) {
        let next = sim_tick(&self.game) + 1;
        self.pace.now = Some(self.pace.started + self.pace.period * next);
        // A lockstep regression would try to wait out the ack timeout. A realtime regression
        // would try to wait beyond the next scheduled tick. Neither is allowed on this clock.
        assert!(
            self.server
                .gather_input(
                    &mut self.game,
                    &self.cfg,
                    &mut self.inbox,
                    &self.pace,
                    &mut self.replay
                )
                .is_none()
        );
        self.server
            .advance_match_tick(&mut self.game, &mut self.inbox, &mut self.replay);
        assert_eq!(sim_tick(&self.game), next);
    }

    fn finish(&mut self) -> Team {
        let winner = self.game.victor().expect("the world decided the match");
        self.server
            .finish_match(&self.game, &self.cfg, &mut self.replay, winner, None);
        winner
    }
}

fn ticks(msgs: Vec<ServerMsg>) -> Vec<u32> {
    msgs.into_iter()
        .filter_map(|msg| match msg {
            ServerMsg::Tick(rec) => Some(rec.tick.index()),
            ServerMsg::Spectate(rec) => Some(rec.tick.index()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_stalled_client_slows_neither_the_tick_nor_the_other_player() {
    let (mut game, [slow, steady]) = Match::two_seats(TickMode::Realtime, 30);
    let (mut reference, [reference_slow, reference_steady]) =
        Match::two_seats(TickMode::Realtime, 30);
    const BEFORE: u32 = 60;
    const HELD: u32 = 90;
    let mut expected = Vec::new();
    for tick in 1..=BEFORE + HELD {
        // Both matches receive exactly the same orders. The control reads both outboxes each
        // tick to establish what the stalled client should get when it catches up.
        if tick == BEFORE + 1 {
            for (game, id) in [(&mut game, slow), (&mut reference, reference_slow)] {
                game.input(
                    id,
                    ClientMsg::Order {
                        seq: 1,
                        unit: None,
                        seen: Some(dotaoss_proto::Tick::new(BEFORE)),
                        queue: false,
                        order: Order::Buy {
                            item: dotaoss_proto::ItemId::HEALING_SALVE,
                        },
                    },
                );
            }
        }
        game.step();
        reference.step();
        assert_eq!(ticks(output(&game.server, steady)), [tick]);
        output(&reference.server, reference_steady);
        if tick <= BEFORE {
            assert_eq!(ticks(output(&game.server, slow)), [tick]);
        }
        for msg in output(&reference.server, reference_slow) {
            if let ServerMsg::Tick(rec) = msg
                && rec.tick.index() > BEFORE
            {
                expected.push(SkippedTick {
                    tick: rec.tick,
                    events: rec.events,
                });
            }
        }
    }
    // The slow connection's first read after unblocking contains all the replaced ticks.
    let resumed = output(&game.server, slow);
    let rec = resumed
        .iter()
        .find_map(|msg| match msg {
            ServerMsg::Tick(rec) => Some(rec),
            _ => None,
        })
        .unwrap();
    let view = rec.tick.index();
    let skipped = &rec.view.skipped_ticks;
    assert_eq!(view, BEFORE + HELD);
    assert_eq!(
        skipped
            .iter()
            .map(|entry| entry.tick.index())
            .collect::<Vec<_>>(),
        (BEFORE + 1..view).collect::<Vec<_>>()
    );
    let last = expected.pop().unwrap();
    assert!(
        expected.iter().any(|tick| !tick.events.is_empty()),
        "the held ticks carry a shop event"
    );
    assert_eq!(*skipped, expected);
    assert_eq!(rec.tick, last.tick);
    assert_eq!(rec.events, last.events);
    game.step();
    assert_eq!(ticks(output(&game.server, slow)), [view + 1]);
}

/// A FIFO wire with deterministic latency and jitter, serialized at a byte rate. One batch
/// can be in flight downstream, so withholding delivery puts pressure on the real outbox.
#[derive(Default)]
struct Line {
    waiting: VecDeque<(Duration, Vec<u8>)>,
    last: Duration,
    latency: Duration,
    jitter_ms: u64,
    packet: u64,
    bytes_per_sec: Option<u64>,
}

impl Line {
    fn far() -> Self {
        Self {
            latency: Duration::from_millis(150),
            jitter_ms: 60,
            bytes_per_sec: Some(200_000),
            ..Self::default()
        }
    }

    fn send(&mut self, now: Duration, bytes: Vec<u8>) {
        let jitter = Duration::from_millis(self.packet.wrapping_mul(19) % (self.jitter_ms + 1));
        self.packet += 1;
        let serialization = self.bytes_per_sec.map_or(Duration::ZERO, |cap| {
            Duration::from_nanos((bytes.len() as u64 * 1_000_000_000).div_ceil(cap))
        });
        self.last = self.last.max(now + self.latency + jitter) + serialization;
        self.waiting.push_back((self.last, bytes));
    }

    fn receive(&mut self, now: Duration) -> Option<Vec<u8>> {
        (self.waiting.front()?.0 <= now).then(|| self.waiting.pop_front().unwrap().1)
    }
}

struct Bot {
    id: PlayerId,
    up: Line,
    down: Line,
    stalls: bool,
    seat: Option<Seat>,
    outcome: Option<Team>,
    skipped: usize,
}

impl Bot {
    fn exchange(&mut self, game: &mut Match, now: Duration) {
        if self.outcome.is_some() {
            return;
        }
        let playing = game.game.victor().is_none();
        if playing {
            while let Some(bytes) = self.up.receive(now) {
                let msg =
                    dotaoss_proto::decode_payload(&bytes[dotaoss_proto::LEN_PREFIX..]).unwrap();
                game.input(self.id, msg);
            }
        }
        if self.stalls && now.as_millis() % 5_000 >= 3_000 {
            return;
        }
        let conn = game
            .server
            .conn(self.id)
            .expect("the same connection holds throughout");
        loop {
            if self.down.waiting.is_empty() {
                let Some(bytes) = conn.test_output() else {
                    break;
                };
                self.down.send(now, bytes);
            }
            let Some(bytes) = self.down.receive(now) else {
                break;
            };
            for msg in messages(&bytes) {
                if self.seat.is_none() {
                    if let Some(seated) = seated(&msg) {
                        self.seat = Some(Seat::new(seated, SessionOptions::default()));
                    } else {
                        continue;
                    }
                }
                if let ServerMsg::Tick(rec) = &msg {
                    self.skipped += rec.view.skipped_ticks.len();
                }
                let seat = self.seat.as_mut().unwrap();
                let reply = match seat.ingest(msg, &mut ()).expect("a sound stream") {
                    Ingested::Tick { .. } if playing => {
                        let session = seat.session_mut().unwrap();
                        if session.own_hero().is_none() {
                            continue;
                        }
                        let enemy = dotaoss_core::fountain_pos(session.map(), session.enemy());
                        let order = IssuedOrder::hero(Order::Attack {
                            target: Target::Pos(enemy),
                        });
                        let mut ready = session.seated().unwrap();
                        let seen = ready.latest();
                        let mut outgoing = None;
                        ready
                            .issue(order, seen, |sent| {
                                outgoing = Some(sent.message());
                                Ok::<_, core::convert::Infallible>(())
                            })
                            .unwrap();
                        outgoing
                    }
                    Ingested::Over { winner, .. } => {
                        self.outcome = Some(winner);
                        return;
                    }
                    _ => None,
                };
                if let Some(reply) = reply {
                    self.up.send(now, encode_frame_to_vec(&reply).unwrap());
                }
            }
        }
    }
}

#[test]
fn a_match_over_slow_jittery_capped_and_stalling_lines_plays_to_its_normal_end() {
    let (mut game, [far, stalling]) = Match::two_seats(TickMode::Realtime, 120);
    let mut bots = [
        Bot {
            id: far,
            up: Line::far(),
            down: Line::far(),
            stalls: false,
            seat: None,
            outcome: None,
            skipped: 0,
        },
        Bot {
            id: stalling,
            up: Line::default(),
            down: Line {
                latency: Duration::from_millis(50),
                ..Line::default()
            },
            stalls: true,
            seat: None,
            outcome: None,
            skipped: 0,
        },
    ];
    while game.game.victor().is_none() {
        let now = game.elapsed();
        for bot in &mut bots {
            bot.exchange(&mut game, now);
        }
        game.step();
    }
    let winner = game.finish();
    let final_time = game.elapsed();
    for frame in 0..(120 * 10) {
        let now = final_time + game.pace.period * frame;
        for bot in &mut bots {
            bot.exchange(&mut game, now);
        }
        if bots.iter().all(|bot| bot.outcome.is_some()) {
            break;
        }
    }
    assert_eq!(bots.each_ref().map(|bot| bot.outcome), [Some(winner); 2]);
    assert_ne!(
        bots[0].seat.as_ref().unwrap().session().unwrap().slot(),
        bots[1].seat.as_ref().unwrap().session().unwrap().slot()
    );
    assert!(
        bots[1].skipped >= 2 * 120,
        "the downstream stalls exercised backpressure"
    );
    assert_eq!(game.server.conns.len(), 2, "no line broke");
}

enum Read {
    Frame(Vec<u8>),
    Advance(Duration, SyncSender<()>),
}

struct ControlledSource {
    commands: Receiver<Read>,
    idle: Option<Duration>,
    silent_for: Duration,
}

impl FrameSource for ControlledSource {
    fn read_preamble(&mut self) -> Result<[u8; dotaoss_proto::PREAMBLE_LEN], ReadEnd> {
        Ok(dotaoss_proto::encode_preamble(
            dotaoss_proto::WIRE_PREAMBLE_MAGIC,
            BUILD_ID,
        ))
    }

    fn next_frame(&mut self) -> Result<Vec<u8>, ReadEnd> {
        loop {
            match self.commands.recv().map_err(|_| ReadEnd::Gone)? {
                Read::Frame(frame) => {
                    self.silent_for = Duration::ZERO;
                    return Ok(frame);
                }
                Read::Advance(by, advanced) => {
                    self.silent_for += by;
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "test driver may have dropped the notification channel on teardown"
                    )]
                    let _ = advanced.send(());
                    if self.idle.is_some_and(|idle| self.silent_for >= idle) {
                        return Err(ReadEnd::Gone);
                    }
                }
            }
        }
    }
}

struct RecordingSink(Sender<Vec<u8>>);

impl FrameSink for RecordingSink {
    fn send_preamble(&mut self, _bytes: [u8; dotaoss_proto::PREAMBLE_LEN]) -> io::Result<()> {
        Ok(())
    }

    fn send_frames(&mut self, bytes: Vec<u8>) -> io::Result<()> {
        self.0
            .send(bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::BrokenPipe, error))
    }

    fn hang_up(&mut self) {}
    fn shut_read(&mut self) {}
}

struct ControlledStream(Receiver<Read>, Sender<Vec<u8>>);

impl FrameStream for ControlledStream {
    fn split(self: Box<Self>, _: PlayerId, idle: Option<Duration>) -> io::Result<Split> {
        let (_, socket) = test_socket_pair();
        Ok(Split {
            source: Box::new(ControlledSource {
                commands: self.0,
                idle,
                silent_for: Duration::ZERO,
            }),
            sink: Box::new(RecordingSink(self.1)),
            socket,
        })
    }
}

fn deliver(server: &Server, tx: &Sender<Read>, msg: ClientMsg) -> NetEvent {
    tx.send(Read::Frame(encode_frame_to_vec(&msg).unwrap()))
        .unwrap();
    server
        .rx
        .recv_timeout(HANG_GUARD)
        .expect("the connection read the client frame")
}

fn until<T>(rx: &Receiver<Vec<u8>>, pick: impl Fn(&ServerMsg) -> Option<T>) -> T {
    loop {
        let bytes = rx
            .recv_timeout(HANG_GUARD)
            .expect("the connection wrote the server frame");
        if let Some(result) = messages(&bytes).iter().find_map(&pick) {
            return result;
        }
    }
}

#[test]
fn a_half_open_connection_is_released_and_its_client_comes_back() {
    let mut server = server(TickMode::Realtime, 30, Some(IDLE));
    let (commands, source) = channel();
    let (sink, downstream) = channel();
    server.adopt(Box::new(ControlledStream(source, sink)));
    let returning = server.conns[0].id;
    let event = deliver(&server, &commands, hello("returning", KEYS[0]));
    server.hear_in_lobby(event);
    let (welcome, rejoin) = until(&downstream, seated_with_rejoin);
    let mut seat = Seat::new(welcome, SessionOptions::default());
    ready(&mut server, returning);
    let watcher = peer(&mut server);
    lobby_send(&mut server, watcher, hello("watcher", KEYS[1]));
    ready(&mut server, watcher);
    let mut game = Match::start(server);
    game.step();
    // The old connection makes it into the match before the black hole begins.
    loop {
        let bytes = downstream.recv_timeout(HANG_GUARD).unwrap();
        let mut started = false;
        for msg in messages(&bytes) {
            started |= matches!(
                seat.ingest(msg, &mut ()).unwrap(),
                Ingested::Tick { tick, .. } if tick.index() == 1
            );
        }
        if started {
            break;
        }
    }
    output(&game.server, watcher);
    let advance = |span| {
        let (done, advanced) = std::sync::mpsc::sync_channel(0);
        commands.send(Read::Advance(span, done)).unwrap();
        advanced
            .recv_timeout(HANG_GUARD)
            .expect("the simulated read clock advanced");
    };
    let quantum = Duration::from_nanos(1);
    advance(IDLE - quantum);
    let premature = peer(&mut game.server);
    game.input(premature, hello("returning", rejoin));
    let refused = game
        .server
        .parting
        .iter()
        .find(|conn| conn.id == premature)
        .unwrap();
    assert!(
        std::iter::from_fn(|| refused.test_output())
            .flat_map(|bytes| messages(&bytes))
            .any(|msg| matches!(
                msg,
                ServerMsg::Refused {
                    reason: RejectReason::SeatHeld
                }
            ))
    );
    assert!(
        output(&game.server, watcher)
            .iter()
            .all(|msg| !matches!(msg, ServerMsg::ParticipantLeft { .. }))
    );
    advance(quantum);
    let event = game
        .server
        .rx
        .recv_timeout(HANG_GUARD)
        .expect("the idle connection reported gone");
    assert!(matches!(event, NetEvent::Disconnected(id) if id == returning));
    game.event(event);
    assert!(output(&game.server, watcher).iter().any(
        |msg| matches!(msg, ServerMsg::ParticipantLeft { slot: Some(slot), .. } if *slot == welcome.slot)
    ));

    let replacement = peer(&mut game.server);
    game.input(replacement, hello("returning", rejoin));
    let mut resumed = false;
    for msg in output(&game.server, replacement) {
        resumed |= matches!(seat.ingest(msg, &mut ()).unwrap(), Ingested::Resumed { .. });
    }
    assert!(resumed);
    for tick in 2..=31 {
        game.step();
        let mut completed = None;
        for msg in output(&game.server, replacement) {
            if let Ingested::Tick { tick, .. } = seat.ingest(msg, &mut ()).unwrap() {
                completed = Some(tick.index());
            }
        }
        assert_eq!(completed, Some(tick));
    }
    let session = seat.session().unwrap();
    assert_eq!(session.slot(), Some(welcome.slot));
    assert_eq!(session.own_player().unwrap().hero, HERO);
    assert_eq!(game.server.conns.len(), 2);
}

#[test]
fn lockstep_never_waits_for_the_disconnected_seat_or_a_stale_ack_on_return() {
    let (mut game, [lost, steady]) = Match::two_seats(TickMode::Lockstep, 30);
    game.step();
    let (old, rejoin) = output(&game.server, lost)
        .iter()
        .find_map(seated_with_rejoin)
        .unwrap();
    game.input(
        steady,
        ClientMsg::Ack {
            tick: dotaoss_proto::Tick::new(1),
        },
    );
    assert!(!game.server.all_acked(1, &game.inbox.acks));
    game.event(NetEvent::Disconnected(lost));
    game.step();
    assert_eq!(ticks(output(&game.server, steady)), [1, 2]);
    let returned = peer(&mut game.server);
    game.input(returned, hello("player", rejoin));
    assert_eq!(
        output(&game.server, returned)
            .iter()
            .find_map(seated)
            .unwrap()
            .slot,
        old.slot
    );
    game.input(
        steady,
        ClientMsg::Ack {
            tick: dotaoss_proto::Tick::new(2),
        },
    );
    game.step();
    assert_eq!(ticks(output(&game.server, returned)), [3]);
    assert!(
        !game.server.all_acked(3, &game.inbox.acks),
        "the next tick does need the new connection's ack"
    );
    game.input(
        steady,
        ClientMsg::Ack {
            tick: dotaoss_proto::Tick::new(3),
        },
    );
    game.input(
        returned,
        ClientMsg::Ack {
            tick: dotaoss_proto::Tick::new(3),
        },
    );
    game.step();
}

mod launcher {
    use super::*;

    fn reserved_lobby() -> Server {
        let mut server = server(TickMode::Realtime, 30, None);
        server.opts.start_after = Some(Duration::from_secs(2));
        server.opts.abandon_unjoined = true;
        server.opts.reserved = KEYS
            .into_iter()
            .zip([Team::Dire, Team::Radiant])
            .map(|(key, team)| ReservedSeat {
                key,
                name: format!("{team:?}"),
                team,
                kind: None,
                version: crate::lobby::VersionSource::Client,
            })
            .collect();
        server.roster = match_roster(&server.opts);
        server
    }

    #[test]
    fn silent_peers_expire_at_the_hello_deadline() {
        let mut server = reserved_lobby();
        let invited = peer(&mut server);
        let opened = server.conn(invited).unwrap().opened;
        let due = opened + HELLO_DEADLINE;
        assert_eq!(server.next_stranger_deadline(), Some(due));
        server.drop_strangers(due - Duration::from_nanos(1));
        assert!(
            server.conn(invited).is_some(),
            "a peer gets its entire Hello window"
        );
        server.drop_strangers(due);
        assert!(
            server.conn(invited).is_none(),
            "a silent peer is cut off at the deadline"
        );

        let fresh = peer(&mut server);
        lobby_send(&mut server, fresh, hello("fresh", KEYS[0]));
        assert_eq!(
            output(&server, fresh).iter().find_map(seated).unwrap().slot,
            SlotId(0)
        );
    }

    #[test]
    fn a_lobby_whose_second_seat_never_joined_reports_it_absent_without_starting() {
        let mut server = reserved_lobby();
        let first = peer(&mut server);
        lobby_send(&mut server, first, hello("first", KEYS[0]));
        ready(&mut server, first);
        let (start_by, mut abandon_by) = server.lobby_deadlines(server.started);
        let due = server.started + Duration::from_secs(2);
        assert!(
            server
                .expire_lobby(due - Duration::from_nanos(1), start_by, &mut abandon_by)
                .is_none()
        );
        assert!(matches!(
            server.expire_lobby(due, start_by, &mut abandon_by),
            Some(Lobby::Abandoned { absent }) if absent == [SlotId(1)]
        ));
        assert!(output(&server, first).into_iter().all(|msg| !matches!(
            msg,
            ServerMsg::MatchStart { .. } | ServerMsg::Tick(_) | ServerMsg::Spectate(_)
        )));
    }

    #[test]
    fn a_lobby_whose_reserved_seats_are_held_starts_at_its_deadline() {
        let mut server = reserved_lobby();
        let ids = KEYS.map(|key| {
            let id = peer(&mut server);
            lobby_send(&mut server, id, hello("seated", key));
            id
        });
        let (start_by, mut abandon_by) = server.lobby_deadlines(server.started);
        let due = server.started + Duration::from_secs(2);
        assert!(
            server
                .expire_lobby(due - Duration::from_nanos(1), start_by, &mut abandon_by)
                .is_none()
        );
        let Some(Lobby::Match(cfg)) = server.expire_lobby(due, start_by, &mut abandon_by) else {
            panic!(
                "players holding both seats start at the deadline even if they have not readied"
            );
        };
        server.begin_match(&cfg, &mut ReplayWriter::disabled());
        for id in ids {
            assert!(
                output(&server, id)
                    .iter()
                    .any(|msg| matches!(msg, ServerMsg::MatchStart { .. }))
            );
        }
    }

    #[test]
    fn a_match_everyone_left_is_abandoned_at_the_exact_empty_deadline() {
        let (mut game, ids) = Match::two_seats(TickMode::Realtime, 30);
        let idle = Duration::from_secs(1);
        game.server.opts.empty_after = Some(idle);
        let start = game.pace.started;
        let mut empty_since = None;
        for id in ids {
            assert!(!game.server.deserted(&mut empty_since, start));
            game.event(NetEvent::Disconnected(id));
        }
        assert!(!game.server.deserted(&mut empty_since, start));
        assert!(
            !game
                .server
                .deserted(&mut empty_since, start + idle - Duration::from_nanos(1))
        );
        assert!(game.server.deserted(&mut empty_since, start + idle));
    }
}

mod matches {
    use super::*;

    #[test]
    fn a_faster_pace_is_told_as_the_games_own_tick_rate() {
        const TICK: u32 = 240;
        let (mut fast, fast_ids) = Match::two_seats(TickMode::Realtime, 120);
        let (mut slow, slow_ids) = Match::two_seats(TickMode::Realtime, 30);
        for (game, ids) in [(&fast, fast_ids), (&slow, slow_ids)] {
            for id in ids {
                let opening = output(&game.server, id);
                assert_eq!(opening.iter().find_map(seated).unwrap().tick_rate, 30);
                assert!(opening.iter().any(|msg| matches!(
                    msg, ServerMsg::MatchStart { info } if info.tick_rate == 30
                )));
            }
        }
        let fast_due = fast.pace.realtime_due(TICK) - fast.pace.started;
        assert_eq!(fast_due, Duration::from_nanos(1_999_999_920));
        assert_eq!(
            slow.pace.realtime_due(TICK) - slow.pace.started,
            Duration::from_nanos(7_999_999_920)
        );
        for tick in 1..=TICK {
            fast.step();
            for id in fast_ids {
                assert_eq!(ticks(output(&fast.server, id)), [tick]);
            }
        }
        while slow.pace.realtime_due(sim_tick(&slow.game) + 1) - slow.pace.started <= fast_due {
            slow.step();
            for id in slow_ids {
                assert_eq!(ticks(output(&slow.server, id)), [sim_tick(&slow.game)]);
            }
        }
        assert!(
            sim_tick(&slow.game) < TICK,
            "the slower server was at {}",
            sim_tick(&slow.game)
        );
    }
}
