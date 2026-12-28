//! Drive the match clock and transport independently of the host scheduler.

use std::collections::VecDeque;

use dotaoss_client_sdk::{Ingested, IssuedOrder, Seat, Seated, SessionOptions};
use dotaoss_proto::{AttackTarget, FrameReader, Order, SkippedTick};

use super::*;
use crate::net::{ControlledInput, ControlledStream, HeldTime};

const IDLE: Duration = Duration::from_secs(2);
const HANG_GUARD: Duration = dotaoss_dev_features::hang_guard();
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
    configured_server(ServerInit {
        opts,
        secrets,
        replay: ReplayWriter::disabled(),
        channels: channel(),
        outside: Outside::default(),
        clock: Clock::Wall,
        admission_deadlines: HeldTime::start().expect("test runtime").deadlines(),
        cm_config: None,
        ad_config: None,
        hooks: TestHooks::default(),
    })
    .expect("configured server")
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
    game: WorldMatch,
    inbox: Inbox,
    pace: Pace,
    replay: ReplayWriter,
}

impl Match {
    fn start(mut server: Server) -> Self {
        assert!(server.run_draft_clock(server.clock.now()));
        let Lobby::Match(mut game) = server.close_lobby() else {
            panic!("both seats are ready");
        };
        server.spawn_match(&mut game);
        let mut replay = ReplayWriter::disabled();
        let (pace, inbox) = server.begin_match(&game, &mut replay);
        Self {
            server,
            game: *game,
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
        assert!(
            !self
                .server
                .match_event(event, &mut self.game, &mut self.inbox, &mut self.replay)
        );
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
            .finish_match(&self.game, &mut self.replay, winner, None);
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
                        queue: dotaoss_proto::QueueMode::Now,
                        layout: None,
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
                            target: AttackTarget::Pos(enemy),
                        });
                        let mut ready = session.seated().unwrap();
                        let seen = ready.latest();
                        let mut outgoing = None;
                        ready
                            .issue(order, seen, |sent| {
                                outgoing = Some(sent.clone().message());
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

fn deliver(server: &Server, input: &ControlledInput, msg: ClientMsg) -> NetEvent {
    assert!(input.send_frame(encode_frame_to_vec(&msg).unwrap()));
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
    let (commands, downstream, stream) = ControlledStream::pair();
    server.adopt(stream);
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
    let advance = |span| commands.advance(span);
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
            SlotId::of::<0>()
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
            Some(Lobby::Abandoned { absent }) if absent == [SlotId::of::<1>()]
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
        let Some(Lobby::Match(mut game)) = server.expire_lobby(due, start_by, &mut abandon_by)
        else {
            panic!(
                "players holding both seats start at the deadline even if they have not readied"
            );
        };
        server.spawn_match(&mut game);
        server.begin_match(&game, &mut ReplayWriter::disabled());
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

/// The server is no use to a player who has yet to join, or to come back, once it hears no one:
/// it ends, for the launcher to start another. A match that is decided is none of that.
mod dead_listener {
    use super::*;

    fn failure() -> ListenerFailure {
        ListenerFailure {
            listener: "tcp",
            detail: "its socket is gone".to_owned(),
        }
    }

    /// Two players who are ready, what each is sent, and the ends the service is told.
    struct Table {
        server: Server,
        sent: [Receiver<Vec<u8>>; 2],
        ends: Receiver<MatchEnd>,
    }

    fn table(mode: TickMode) -> Table {
        let mut server = server(mode, 30, None);
        let (told, ends) = channel();
        server.outside = Outside::default().telling(told);
        let sent = KEYS.map(|key| {
            let (input, sent, stream) = ControlledStream::pair();
            server.adopt(stream);
            let id = server.conns.last().expect("adopted").id;
            let joined = deliver(&server, &input, hello("player", key));
            server.hear_in_lobby(joined);
            ready(&mut server, id);
            // The other end stays open for as long as the test.
            std::mem::forget(input);
            sent
        });
        Table { server, sent, ends }
    }

    impl Table {
        /// The server ended for its listener, and everybody but the service was told why.
        fn assert_ended_by_the_listener(self, end: std::io::Result<MatchEnd>) {
            let error = end.map(|_| ()).expect_err("the server failed");
            let cause = error.get_ref().and_then(|cause| cause.downcast_ref());
            assert_eq!(cause, Some(&failure()));
            for sent in &self.sent {
                until(sent, |msg| {
                    matches!(
                        msg,
                        ServerMsg::MatchAborted {
                            reason: AbortReason::Internal,
                            ..
                        }
                    )
                    .then_some(())
                });
            }
            assert!(self.ends.try_recv().is_err(), "the service was told an end");
        }
    }

    #[test]
    fn it_ends_a_lobby() {
        let mut table = table(TickMode::Realtime);
        let lobby = table
            .server
            .drain_lobby_batch(NetEvent::ListenerFailed(failure()))
            .expect("the lobby ended");
        let end = table.server.after_lobby(lobby);
        table.assert_ended_by_the_listener(end);
    }

    #[test]
    fn it_ends_a_lobby_that_is_about_to_close_before_the_match_begins() {
        let mut table = table(TickMode::Realtime);
        let now = table.server.clock.now();
        assert!(table.server.run_draft_clock(now));
        table
            .server
            .tx
            .send(NetEvent::ListenerFailed(failure()))
            .expect("queued");
        let lobby = table.server.close_lobby();
        assert!(matches!(&lobby, Lobby::ListenerFailed(cause) if *cause == failure()));
        let end = table.server.after_lobby(lobby);
        table.assert_ended_by_the_listener(end);
    }

    #[test]
    fn it_ends_a_match_under_way() {
        // Nobody acknowledges a tick, so that the first turn waits and hears of the failure.
        let mut table = table(TickMode::Lockstep);
        let now = table.server.clock.now();
        assert!(table.server.run_draft_clock(now));
        let Lobby::Match(game) = table.server.close_lobby() else {
            panic!("both seats are ready");
        };
        table
            .server
            .tx
            .send(NetEvent::ListenerFailed(failure()))
            .expect("queued");
        let end = table.server.match_phase(*game);
        table.assert_ended_by_the_listener(end);
    }

    #[test]
    fn it_changes_nothing_once_the_match_is_decided() {
        let (mut game, [first, second]) = Match::two_seats(TickMode::Realtime, 30);
        let server = &mut game.server;
        server.outside = Outside::default().lingering(HANG_GUARD);
        for event in [
            NetEvent::Disconnected(first),
            NetEvent::ListenerFailed(failure()),
            NetEvent::Disconnected(second),
        ] {
            server.tx.send(event).expect("queued");
        }
        server.linger(server.outside.elapsed());
        assert!(server.conns.is_empty(), "a player was not waited for");
        assert!(server.listener_failed.is_none());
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

    #[test]
    fn seventeen_bad_first_messages_from_one_proxy_ip_do_not_lock_out_joins() {
        let mut opts = crate::net::tests::realtime(5);
        opts.players = 2;
        opts.max_connections = Some(64);
        let mut host = MemoryHost::new(opts).expect("memory host");
        let proxy: std::net::IpAddr = "203.0.113.10".parse().expect("proxy ip");

        for _ in 0..17 {
            let id = host
                .connect_from(Some(proxy))
                .expect("proxy source must remain open after breached strangers");
            // Send a bad 40-byte preamble so the reader immediately breaches and terminates
            // without MemoryHost::disconnect() cleaning up `parting`.
            let bad = [0xFFu8; dotaoss_proto::PREAMBLE_LEN];
            let mut slice = bad.as_slice();
            let _ = host.input(id, &mut slice);
            assert!(!host.is_connected(id));
            assert_eq!(
                host.parting_count(),
                0,
                "breached stranger has no remaining reader and must not leak into parting"
            );
        }

        let honest = host
            .connect_from(Some(proxy))
            .expect("18th valid join from same reverse-proxy IP must not be locked out");
        let mut hello =
            dotaoss_proto::encode_preamble(dotaoss_proto::WIRE_PREAMBLE_MAGIC, BUILD_ID).to_vec();
        hello.extend_from_slice(
            &dotaoss_proto::encode_frame_to_vec(&ClientMsg::hello(
                dotaoss_proto::Role::Bot,
                "honest-behind-proxy",
                None,
            ))
            .expect("encode hello"),
        );
        let mut slice = hello.as_slice();
        while !slice.is_empty() {
            assert!(host.input(honest, &mut slice));
        }
        let mut welcomed = false;
        while let Some(msg) = host.recv(honest).expect("recv honest") {
            if matches!(msg, ServerMsg::Welcome { slot: Some(_), .. }) {
                welcomed = true;
            }
        }
        assert!(
            welcomed,
            "honest peer behind shared proxy IP must be welcomed"
        );
    }

    #[test]
    fn resumed_resets_sequence_window_after_client_restart() {
        let (mut game, [lost, _steady]) = Match::two_seats(TickMode::Realtime, 30);
        game.step();
        let (_, rejoin) = output(&game.server, lost)
            .iter()
            .find_map(seated_with_rejoin)
            .unwrap();
        let glyph = |seq| ClientMsg::SeatOrder {
            seq,
            order: dotaoss_proto::SeatOrder::Buyback,
            seen: Some(dotaoss_proto::Tick::new(1)),
        };
        for seq in 1..=40 {
            game.input(lost, glyph(seq));
        }
        game.step();
        game.event(NetEvent::Disconnected(lost));

        // Fresh process restarts and numbers orders from 1 again.
        let second = peer(&mut game.server);
        game.input(second, hello("player", rejoin));
        let resumed = |msgs: Vec<ServerMsg>| {
            msgs.into_iter()
                .find_map(|m| match m {
                    ServerMsg::Resumed {
                        committed, fates, ..
                    } => Some((committed, fates.len())),
                    _ => None,
                })
                .expect("Resumed")
        };
        assert_eq!(resumed(output(&game.server, second)), (40, 40));

        game.input(second, glyph(1));
        game.input(second, glyph(2));
        game.step();
        // Orders 3 and 4 are lost on the wire when connection 2 drops.
        game.event(NetEvent::Disconnected(second));

        let third = peer(&mut game.server);
        game.input(third, hello("player", rejoin));
        assert_eq!(
            resumed(output(&game.server, third)),
            (2, 2),
            "only orders 1 and 2 of the prior connection were committed"
        );
    }

    #[test]
    fn resumed_restarted_client_session_adopts_next_seq_and_recovers_lost_orders() {
        let (mut game, [lost, _steady]) = Match::two_seats(TickMode::Realtime, 30);
        game.step();
        let initial = output(&game.server, lost);
        let (seated, rejoin) = initial.iter().find_map(seated_with_rejoin).unwrap();
        let seat_order = |seq| ClientMsg::SeatOrder {
            seq,
            order: dotaoss_proto::SeatOrder::Buyback,
            seen: Some(dotaoss_proto::Tick::new(1)),
        };
        for seq in 1..=40 {
            game.input(lost, seat_order(seq));
        }
        game.step();
        game.event(NetEvent::Disconnected(lost));

        // Fresh Seat/ClientSession reconnects and adopts committed + 1 (41) without colliding with 1..=40.
        let second = peer(&mut game.server);
        game.input(second, hello("player", rejoin));
        let mut seat = Seat::new(seated, SessionOptions::default());
        for msg in output(&game.server, second) {
            if matches!(
                msg,
                ServerMsg::MatchStart { .. } | ServerMsg::Resumed { .. } | ServerMsg::Tick(_)
            ) {
                let _ = seat.ingest(msg, &mut ()).expect("ingest resumed");
            }
        }
        let session = seat.session_mut().expect("active ClientSession");
        let _rebound = session.bind_connection(second);
        let seen = session.tick().expect("baseline tick");
        let issue = |session: &mut dotaoss_client_sdk::ClientSession| {
            let issued = IssuedOrder::Seat(dotaoss_proto::SeatOrder::Buyback);
            let mut captured = None;
            let _seq = session
                .seated()
                .expect("ready seat")
                .issue_unchecked(issued, seen, |sent| -> Result<(), ()> {
                    captured = Some(sent.clone());
                    Ok(())
                })
                .expect("issue_unchecked");
            captured.expect("captured outgoing order")
        };
        let o41 = issue(session);
        let o42 = issue(session);
        let o43 = issue(session);
        let o44 = issue(session);
        assert_eq!([o41.seq, o42.seq, o43.seq, o44.seq], [41, 42, 43, 44]);

        // Deliver 41 and 42 to server; 43 and 44 are lost when connection 2 drops.
        for sent in [o41, o42] {
            game.input(second, sent.message());
        }
        game.step();
        game.event(NetEvent::Disconnected(second));

        let third = peer(&mut game.server);
        assert!(session.bind_connection(third));
        game.input(third, hello("player", rejoin));
        let mut resent_count = 0usize;
        for msg in output(&game.server, third) {
            if let ServerMsg::Resumed { committed, .. } = &msg {
                assert_eq!(*committed, 42);
            }
            if matches!(msg, ServerMsg::Resumed { .. } | ServerMsg::Tick(_))
                && let Ingested::Resumed { resend } =
                    session.ingest(msg, &mut ()).expect("ingest third resumed")
            {
                resent_count = resend.len();
            }
        }
        assert_eq!(
            resent_count, 2,
            "exactly the two uncommitted orders (43 and 44) must be scheduled for resend"
        );
    }

    #[test]
    fn server_ability_layout_check_returns_uniform_not_your_unit_for_foreign_unit() {
        let (mut game, [p0, _p1]) = Match::two_seats(TickMode::Realtime, 30);
        game.step();
        let p0_msgs = output(&game.server, p0);
        // Use a real non-owned unit visible to p0 (Radiant tower) and an unknown handle.
        let tower_wire = p0_msgs
            .iter()
            .find_map(|m| match m {
                ServerMsg::Tick(rec) => rec
                    .view
                    .units
                    .iter()
                    .find(|u| u.kind == dotaoss_proto::UnitKind::Tower)
                    .map(|u| u.id),
                _ => None,
            })
            .expect("p0 sees a tower");
        let unknown_wire = dotaoss_proto::EntityId::new(999, 1);
        for guess in 0u32..8 {
            game.input(
                p0,
                ClientMsg::Order {
                    seq: guess + 1,
                    unit: Some(tower_wire),
                    seen: Some(dotaoss_proto::Tick::new(1)),
                    queue: dotaoss_proto::QueueMode::Now,
                    layout: Some(guess),
                    order: Order::Cast {
                        slot: dotaoss_proto::AbilitySlot::of::<0>(),
                        target: dotaoss_proto::Target::None,
                    },
                },
            );
            game.input(
                p0,
                ClientMsg::Order {
                    seq: guess + 9,
                    unit: Some(unknown_wire),
                    seen: Some(dotaoss_proto::Tick::new(1)),
                    queue: dotaoss_proto::QueueMode::Now,
                    layout: Some(guess),
                    order: Order::Cast {
                        slot: dotaoss_proto::AbilitySlot::of::<0>(),
                        target: dotaoss_proto::Target::None,
                    },
                },
            );
        }
        game.input(
            p0,
            ClientMsg::Order {
                seq: 17,
                unit: None,
                seen: Some(dotaoss_proto::Tick::new(1)),
                queue: dotaoss_proto::QueueMode::Now,
                layout: Some(99),
                order: Order::Cast {
                    slot: dotaoss_proto::AbilitySlot::of::<0>(),
                    target: dotaoss_proto::Target::None,
                },
            },
        );
        game.step();
        let rejections: Vec<(u32, dotaoss_proto::RejectReason)> = output(&game.server, p0)
            .into_iter()
            .filter_map(|m| match m {
                ServerMsg::OrderRejected { seq, reason } => Some((seq, reason)),
                _ => None,
            })
            .collect();
        assert_eq!(rejections.len(), 17);
        assert!(
            rejections[..16]
                .iter()
                .all(|&(_, r)| r == dotaoss_proto::RejectReason::NotYourUnit),
            "every layout guess on a foreign unit must return NotYourUnit, got {rejections:?}"
        );
        assert_eq!(
            rejections[16],
            (17, dotaoss_proto::RejectReason::EmptySlot),
            "stale layout on own unit must return EmptySlot"
        );
    }

    #[test]
    fn server_records_draft_opened_phases_and_draft_facts() {
        let opts = ServerOpts {
            mode: TickMode::Realtime,
            tick_rate: 30,
            idle_timeout: None,
            rules: dotaoss_proto::RulePreset::SoloMid,
            ack_timeout_ticks: 900,
            ..crate::net::tests::realtime(5)
        };
        let secrets = draw_secrets(opts.seed, None).unwrap();
        let mut srv = configured_server(ServerInit {
            opts,
            secrets,
            replay: ReplayWriter::buffered(None, true).expect("buffered replay"),
            channels: channel(),
            outside: Outside::default(),
            clock: Clock::Wall,
            admission_deadlines: HeldTime::start().expect("test runtime").deadlines(),
            cm_config: None,
            ad_config: None,
            hooks: TestHooks::default(),
        })
        .expect("configured server");

        let [p0, p1] = KEYS.map(|key| {
            let id = peer(&mut srv);
            lobby_send(&mut srv, id, hello("player", key));
            id
        });
        // Open the draft once all seats have joined.
        assert!(!srv.run_draft_clock(srv.clock.now()));
        // Seat 0 hovers a hero (not yet locked in), seat 1 picks and readies.
        lobby_send(
            &mut srv,
            p0,
            ClientMsg::Draft(dotaoss_proto::DraftAction::PickHero(HeroId::AXE)),
        );
        srv.force_flush_lobby_for(srv.draft_pick_phase());
        ready(&mut srv, p1);
        // Now seat 0 readies to complete the draft.
        lobby_send(
            &mut srv,
            p0,
            ClientMsg::Draft(dotaoss_proto::DraftAction::SetReady(true)),
        );
        assert!(srv.run_draft_clock(srv.clock.now()));
        let Lobby::Match(mut game) = srv.close_lobby() else {
            panic!("both seats ready");
        };
        srv.spawn_match(&mut game);
        let mut replay = std::mem::replace(&mut srv.replay, ReplayWriter::disabled());
        let (_pace, _inbox) = srv.begin_match(&game, &mut replay);
        let (_stats, buffers) = replay.finish_buffered();
        let bufs = buffers.expect("buffered replay outputs");

        let meta = dotaoss_replay::meta::decode(&bufs.meta).expect("decode meta");
        assert!(
            meta.records
                .iter()
                .any(|r| matches!(r, dotaoss_replay::meta::MetaRecord::DraftOpened { .. })),
            "meta must record DraftOpened when lobby draft begins"
        );
        assert!(
            meta.records
                .iter()
                .any(|r| matches!(r, dotaoss_replay::meta::MetaRecord::DraftPhase { .. })),
            "meta must record DraftPhase transitions"
        );

        let mut player = dotaoss_replay::reader::ReplayPlayer::from_bytes(bufs.replay);
        let records = player.read_through(1);
        let captured_facts: Vec<_> = records
            .iter()
            .filter_map(|r| match r {
                dotaoss_proto::ReplayRecord::DraftFacts(facts) => Some(facts.as_ref().clone()),
                _ => None,
            })
            .collect();
        assert!(
            captured_facts.iter().any(|f| !f.considered.is_empty()),
            "server must record non-empty DraftFacts.considered while an unready hero pick is hovered"
        );

        // Verify redaction hides Radiant's unready considered pick from Dire.
        let sample = captured_facts
            .into_iter()
            .find(|f| !f.considered.is_empty())
            .expect("sample facts");
        let roster = [
            (dotaoss_proto::SlotId::of::<0>(), Team::Radiant),
            (dotaoss_proto::SlotId::of::<1>(), Team::Dire),
        ];
        let dire_view =
            dotaoss_replay::draft::redact_draft_facts_for_team(&sample, Team::Dire, &roster);
        assert!(
            dire_view.considered.is_empty(),
            "enemy unready considered picks must be redacted for Dire"
        );
    }

    #[test]
    fn late_order_refusal_does_not_reset_committed_window_across_reconnects() {
        use dotaoss_proto::ItemId;

        let (mut game, [first, _steady]) = Match::two_seats(TickMode::Realtime, 30);
        game.step();
        let initial = output(&game.server, first);
        let (seated, rejoin) = initial
            .iter()
            .find_map(seated_with_rejoin)
            .expect("seated welcome with rejoin key");

        let mut seat = Seat::new(seated, SessionOptions::default());
        for msg in initial {
            if matches!(msg, ServerMsg::MatchStart { .. } | ServerMsg::Tick(_)) {
                let _ = seat.ingest(msg, &mut ()).expect("ingest initial");
            }
        }
        let session = seat.session_mut().expect("active session");
        let _rebound = session.bind_connection(first);
        let seen = session.tick().expect("baseline tick");

        let buy = |item| IssuedOrder::Unit {
            unit: None,
            order: Order::Buy { item },
            queue: dotaoss_proto::QueueMode::Now,
        };
        let blades = ItemId::from_key("item_blades_of_attack").expect("blades of attack");
        // Starting gold pays for one Blades of Attack and one Clarity; the second Blades of Attack
        // is accepted at intake and refused with NotEnoughGold when the tick executes.
        for item in [blades, blades, ItemId::CLARITY] {
            let mut captured = None;
            session
                .seated()
                .expect("ready seat")
                .issue_unchecked(buy(item), seen, |sent| -> Result<(), ()> {
                    captured = Some(sent.clone());
                    Ok(())
                })
                .expect("issue buy order");
            game.input(first, captured.expect("captured order").message());
        }

        // First link drops; a second link greets before the tick executes, then drops before
        // sending any orders or before the client reads its Resumed frame.
        game.event(NetEvent::Disconnected(first));
        let second = peer(&mut game.server);
        game.input(second, hello("player", rejoin));
        let second_committed = output(&game.server, second)
            .into_iter()
            .find_map(|msg| match msg {
                ServerMsg::Resumed { committed, .. } => Some(committed),
                _ => None,
            });
        assert_eq!(second_committed, Some(3));

        // The tick settles orders 1..=3 and refuses seq 2 (NotEnoughGold) on the second link.
        game.step();
        let tick_refusals: Vec<_> = output(&game.server, second)
            .into_iter()
            .filter_map(|msg| match msg {
                ServerMsg::OrderRejected { seq, reason } => Some((seq, reason)),
                _ => None,
            })
            .collect();
        assert_eq!(
            tick_refusals,
            vec![(2, dotaoss_proto::RejectReason::NotEnoughGold)]
        );
        game.event(NetEvent::Disconnected(second));

        // Third connection must still see committed == 3 and schedule zero resends, so Clarity is
        // never purchased twice.
        let third = peer(&mut game.server);
        assert!(session.bind_connection(third));
        game.input(third, hello("player", rejoin));
        let mut third_committed = None;
        let mut resent = Vec::new();
        for msg in output(&game.server, third) {
            if let ServerMsg::Resumed { committed, .. } = &msg {
                third_committed = Some(*committed);
            }
            if matches!(msg, ServerMsg::Resumed { .. })
                && let Ingested::Resumed { resend } =
                    session.ingest(msg, &mut ()).expect("ingest third resumed")
            {
                resent = resend;
            }
        }
        assert_eq!(
            third_committed,
            Some(3),
            "late tick refusal from prior connection must not drop committed below 3"
        );
        assert!(
            resent.is_empty(),
            "client must not resend already-settled Clarity order: {resent:?}"
        );

        let gold_after_resume = session
            .own_player()
            .and_then(|p| p.own.as_ref().map(|o| o.gold));
        game.step();
        for msg in output(&game.server, third) {
            if matches!(msg, ServerMsg::Tick(_)) {
                let _ = session.ingest(msg, &mut ()).expect("ingest tick");
            }
        }
        let gold_after_step = session
            .own_player()
            .and_then(|p| p.own.as_ref().map(|o| o.gold));
        assert!(
            gold_after_step >= gold_after_resume,
            "gold must not drop from a duplicate purchase: {gold_after_resume:?} -> {gold_after_step:?}"
        );
    }

    /// One source address holding mismatched connections open must stay bounded by the per-source
    /// stranger cap (and remain evictable under saturation) so newcomers from another address are
    /// always admitted cleanly, over both TCP and WebSocket.
    #[test]
    fn mismatched_peers_from_one_source_respect_stranger_cap_and_admit_newcomers() {
        use std::io::{Read as _, Write as _};
        use std::net::{TcpListener, TcpStream};

        let make_server = |max_connections: usize, time: &HeldTime| {
            let opts = ServerOpts {
                max_connections: Some(max_connections),
                idle_timeout: Some(Duration::from_secs(300)),
                ..crate::net::tests::realtime(5)
            };
            let secrets = draw_secrets(opts.seed, None).unwrap();
            configured_server(ServerInit {
                opts,
                secrets,
                replay: ReplayWriter::disabled(),
                channels: channel(),
                outside: Outside::default(),
                clock: Clock::Wall,
                admission_deadlines: time.deadlines(),
                cm_config: None,
                ad_config: None,
                hooks: TestHooks::default(),
            })
            .expect("configured server")
        };

        let wait_connected = |server: &mut Server| loop {
            let event = server
                .rx
                .recv_timeout(HANG_GUARD)
                .expect("listener must deliver Connected");
            let is_connected = matches!(event, NetEvent::Connected(_));
            server.hear_in_lobby(event);
            if is_connected {
                break;
            }
        };

        // 1. TCP: 32 mismatched connections from 127.0.0.1 stay capped at 16 strangers/live
        //    under max_connections = 64, and an honest [::1] newcomer is admitted cleanly.
        {
            let time = HeldTime::start().expect("runtime");
            let mut server = make_server(64, &time);
            let four = TcpListener::bind("127.0.0.1:0").expect("bind v4");
            let six = TcpListener::bind("[::1]:0").expect("bind v6");
            let (four_at, six_at) = (four.local_addr().unwrap(), six.local_addr().unwrap());
            Listeners::from(four)
                .start_with_deadlines(&server.tx, time.deadlines())
                .expect("start v4");
            Listeners::from(six)
                .start_with_deadlines(&server.tx, time.deadlines())
                .expect("start v6");

            let mut attackers = Vec::new();
            for i in 0..32 {
                let mut peer = TcpStream::connect(four_at).expect("connect v4");
                peer.set_read_timeout(Some(HANG_GUARD)).expect("read guard");
                peer.set_write_timeout(Some(HANG_GUARD))
                    .expect("write guard");
                peer.write_all(&dotaoss_proto::encode_preamble(
                    dotaoss_proto::WIRE_PREAMBLE_MAGIC,
                    [0xEE; 32],
                ))
                .expect("mismatched preamble");
                wait_connected(&mut server);
                if i < 16 {
                    let mut server_preamble = [0u8; dotaoss_proto::PREAMBLE_LEN];
                    peer.read_exact(&mut server_preamble)
                        .expect("admitted mismatched peer receives server preamble");
                }
                attackers.push(peer);
            }
            while let Ok(event) = server.rx.try_recv() {
                server.hear_in_lobby(event);
            }
            assert_eq!(
                server.strangers().count(),
                16,
                "single IPv4 source must be bounded by the per-source stranger cap"
            );
            assert!(
                server.live.count() <= 16,
                "mismatched peers must not leak live tasks past the per-source cap (got {})",
                server.live.count()
            );

            let mut honest = TcpStream::connect(six_at).expect("connect v6");
            honest
                .set_read_timeout(Some(HANG_GUARD))
                .expect("read guard");
            honest
                .set_write_timeout(Some(HANG_GUARD))
                .expect("write guard");
            honest
                .write_all(&dotaoss_proto::encode_preamble(
                    dotaoss_proto::WIRE_PREAMBLE_MAGIC,
                    BUILD_ID,
                ))
                .expect("honest preamble");
            wait_connected(&mut server);
            let mut server_preamble = [0u8; dotaoss_proto::PREAMBLE_LEN];
            honest
                .read_exact(&mut server_preamble)
                .expect("honest newcomer receives server preamble");
            assert!(
                server
                    .conns
                    .iter()
                    .any(|c| c.peer.is_some_and(|ip| ip.is_ipv6())),
                "honest newcomer from another address must be admitted alongside mismatched peers"
            );
            drop((attackers, honest));
        }

        // 2. TCP saturation: when mismatched connections from 127.0.0.1 fill the stranger share of
        //    max_connections = 16, a newcomer from another address evicts a mismatched stranger
        //    via make_room and is admitted cleanly.
        {
            let time = HeldTime::start().expect("runtime");
            let mut server = make_server(16, &time);
            let stranger_share = (16 / STRANGERS_SHARE_DIVISOR).max(1);
            let four = TcpListener::bind("127.0.0.1:0").expect("bind v4");
            let six = TcpListener::bind("[::1]:0").expect("bind v6");
            let (four_at, six_at) = (four.local_addr().unwrap(), six.local_addr().unwrap());
            Listeners::from(four)
                .start_with_deadlines(&server.tx, time.deadlines())
                .expect("start v4");
            Listeners::from(six)
                .start_with_deadlines(&server.tx, time.deadlines())
                .expect("start v6");

            let mut attackers = Vec::new();
            for i in 0..(stranger_share + 4) {
                let mut peer = TcpStream::connect(four_at).expect("connect v4");
                peer.set_read_timeout(Some(HANG_GUARD)).expect("read guard");
                peer.set_write_timeout(Some(HANG_GUARD))
                    .expect("write guard");
                peer.write_all(&dotaoss_proto::encode_preamble(
                    dotaoss_proto::WIRE_PREAMBLE_MAGIC,
                    [0xEE; 32],
                ))
                .expect("mismatched preamble");
                wait_connected(&mut server);
                if i < stranger_share {
                    let mut server_preamble = [0u8; dotaoss_proto::PREAMBLE_LEN];
                    peer.read_exact(&mut server_preamble)
                        .expect("server preamble");
                }
                attackers.push(peer);
            }
            assert_eq!(server.strangers().count(), stranger_share);

            let mut honest = TcpStream::connect(six_at).expect("connect v6");
            honest
                .set_read_timeout(Some(HANG_GUARD))
                .expect("read guard");
            honest
                .set_write_timeout(Some(HANG_GUARD))
                .expect("write guard");
            honest
                .write_all(&dotaoss_proto::encode_preamble(
                    dotaoss_proto::WIRE_PREAMBLE_MAGIC,
                    BUILD_ID,
                ))
                .expect("honest preamble");
            wait_connected(&mut server);
            let mut server_preamble = [0u8; dotaoss_proto::PREAMBLE_LEN];
            honest
                .read_exact(&mut server_preamble)
                .expect("honest newcomer admitted after evicting mismatched stranger");
            assert!(
                server
                    .conns
                    .iter()
                    .any(|c| c.peer.is_some_and(|ip| ip.is_ipv6())),
                "saturated server must evict a mismatched stranger to admit an honest newcomer"
            );
            drop((attackers, honest));
        }

        // 3. WebSocket: 24 mismatched WS connections from 127.0.0.1 stay capped at 16 strangers,
        //    an honest [::1] WS newcomer is admitted and welcomed, and advancing HeldTime past
        //    LINGER cleanly tears down every lingering mismatched connection.
        {
            use tokio_tungstenite::tungstenite::{Message, client};

            let time = HeldTime::start().expect("runtime");
            let mut server = make_server(64, &time);
            let tcp4 = TcpListener::bind("127.0.0.1:0").expect("bind dummy tcp4");
            let ws4 = TcpListener::bind("127.0.0.1:0").expect("bind ws4");
            let tcp6 = TcpListener::bind("[::1]:0").expect("bind dummy tcp6");
            let ws6 = TcpListener::bind("[::1]:0").expect("bind ws6");
            let (ws4_at, ws6_at) = (ws4.local_addr().unwrap(), ws6.local_addr().unwrap());
            Listeners::with_websocket(tcp4, crate::net::WsListener::new(ws4, None))
                .start_with_deadlines(&server.tx, time.deadlines())
                .expect("start ws4");
            Listeners::with_websocket(tcp6, crate::net::WsListener::new(ws6, None))
                .start_with_deadlines(&server.tx, time.deadlines())
                .expect("start ws6");

            let mut attackers = Vec::new();
            for i in 0..24 {
                let socket = TcpStream::connect(ws4_at).expect("connect ws4");
                socket
                    .set_read_timeout(Some(HANG_GUARD))
                    .expect("read guard");
                socket
                    .set_write_timeout(Some(HANG_GUARD))
                    .expect("write guard");
                let (mut ws, _) = client(format!("ws://{ws4_at}"), socket).expect("ws upgrade");
                ws.send(Message::Binary(
                    dotaoss_proto::encode_preamble(dotaoss_proto::WIRE_PREAMBLE_MAGIC, [0xEE; 32])
                        .to_vec()
                        .into(),
                ))
                .expect("ws mismatched preamble");
                wait_connected(&mut server);
                if i < 16 {
                    let frame = ws.read().expect("server ws preamble");
                    assert!(
                        matches!(frame, Message::Binary(ref b) if b.len() == dotaoss_proto::PREAMBLE_LEN),
                        "admitted WS peer must receive 40-byte server preamble"
                    );
                }
                attackers.push(ws);
            }
            while let Ok(event) = server.rx.try_recv() {
                server.hear_in_lobby(event);
            }
            assert_eq!(
                server.strangers().count(),
                16,
                "single IPv4 WS source must be bounded by the per-source stranger cap"
            );
            assert!(
                server.live.count() <= 16,
                "mismatched WS peers must not leak live tasks past the per-source cap (got {})",
                server.live.count()
            );

            let socket = TcpStream::connect(ws6_at).expect("connect ws6");
            socket
                .set_read_timeout(Some(HANG_GUARD))
                .expect("read guard");
            socket
                .set_write_timeout(Some(HANG_GUARD))
                .expect("write guard");
            let (mut honest, _) = client(format!("ws://{ws6_at}"), socket).expect("ws6 upgrade");
            honest
                .send(Message::Binary(
                    dotaoss_proto::encode_preamble(dotaoss_proto::WIRE_PREAMBLE_MAGIC, BUILD_ID)
                        .to_vec()
                        .into(),
                ))
                .expect("honest ws preamble");
            honest
                .send(Message::Binary(
                    dotaoss_proto::encode_frame_to_vec(&ClientMsg::hello(
                        Role::Bot,
                        "honest-ws",
                        None,
                    ))
                    .expect("encode hello")
                    .into(),
                ))
                .expect("honest ws hello");
            wait_connected(&mut server);
            let mut welcomed = false;
            let deadline = std::time::Instant::now() + HANG_GUARD;
            while !welcomed {
                assert!(
                    std::time::Instant::now() < deadline,
                    "honest WS newcomer was not welcomed"
                );
                let event = server.rx.recv_timeout(HANG_GUARD).expect("server event");
                server.hear_in_lobby(event);
                welcomed = server
                    .conns
                    .iter()
                    .any(|c| c.peer.is_some_and(|ip| ip.is_ipv6()) && server.greeted(c.id));
            }

            // Advancing HeldTime past the stranger linger/cutoff terminates all 16 lingering
            // mismatched WS peers while keeping the greeted honest newcomer live.
            time.advance(Duration::from_secs(21));
            let deadline = std::time::Instant::now() + HANG_GUARD;
            while server.strangers().count() > 0 {
                assert!(
                    std::time::Instant::now() < deadline,
                    "lingering mismatched WS peers did not exit (strangers={})",
                    server.strangers().count()
                );
                let event = server.rx.recv_timeout(HANG_GUARD).expect("stranger exit");
                server.hear_in_lobby(event);
            }
            let deadline = std::time::Instant::now() + HANG_GUARD;
            while server.live.count() > 1 {
                assert!(
                    std::time::Instant::now() < deadline,
                    "lingering mismatched WS tasks did not drop (live={})",
                    server.live.count()
                );
                while let Ok(event) = server.rx.try_recv() {
                    server.hear_in_lobby(event);
                }
                std::thread::yield_now();
            }
            assert_eq!(server.strangers().count(), 0);
            assert_eq!(server.live.count(), 1);
            drop((attackers, honest));
        }
    }
}
