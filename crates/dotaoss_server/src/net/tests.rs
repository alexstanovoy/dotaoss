//! Low-level OS-socket, writer-task linger, and WebSocket transport heartbeat tests.
//!
//! All deterministic host policy and bad-network suites live in `dotaoss_testkit::host_faults`
//! (`MemoryHost` + `FaultPipe` + `MonoTime`) and `dotaoss_scenarios::draft_modes`.

use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use dotaoss_proto::{PREAMBLE_LEN, WIRE_PREAMBLE_MAGIC, encode_preamble};

use crate::OrderDelay;
use crate::game_loop::{DEFAULT_SPECTATORS_PER_SEAT, ServerOpts, run};
use crate::net::DEFAULT_MESSAGES_PER_SEC;
use crate::spectators::Spectators;

const HANG_GUARD: Duration = dotaoss_dev_features::hang_guard();

/// Base `ServerOpts` shared with `game_loop::transport_tests`.
pub(crate) fn realtime(seed: u64) -> ServerOpts {
    ServerOpts {
        pick_time: Duration::from_secs(dotaoss_core::rules::PICK_SECS),
        pick_penalty_time: Duration::from_secs(dotaoss_core::rules::PICK_PENALTY_SECS),
        tactical_time: Duration::ZERO,
        same_heroes: true,
        ability_draft: false,
        chat: crate::chat::ChatOpts::DEFAULT,
        mode: dotaoss_proto::TickMode::Realtime,
        tick_rate: 20,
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
        map: dotaoss_proto::MapId(0),
        rules: dotaoss_proto::RulePreset::Default,
        ack_timeout_ticks: 150,
        idle_timeout: None,
        cheats: false,
        lobby_cheats: false,
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        objectives: None,
        runes: None,
        dummy_seat: false,
        seated_start: false,
        order_delays: Vec::new(),
        messages_per_sec: DEFAULT_MESSAGES_PER_SEC,
        max_spectators_per_seat: DEFAULT_SPECTATORS_PER_SEAT,
        spectators: Spectators::Off,
        heroes: None,
        abandon_unjoined: false,
        empty_after: None,
    }
}

/// A caller that bound its listeners first has clients waiting in them: the error must come back
/// from `run`, naming the file and the OS's reason.
#[test]
fn a_server_that_cannot_create_its_replay_or_meta_file_returns_the_error_naming_the_path() {
    let missing =
        std::env::temp_dir().join(format!("dotaoss-net-test-missing-{}", std::process::id()));
    let file = missing.join("match.file");
    let reason = std::fs::File::create(&file)
        .expect_err("the directory is not there")
        .to_string();
    for (what, replay, meta) in [
        ("replay", Some(file.clone()), None),
        ("meta", None, Some(file.clone())),
    ] {
        let mut opts = realtime(5);
        opts.replay = replay;
        opts.meta = meta;
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let error = run(listener, opts).expect_err("a server without its file does not run");
        assert_eq!(
            error.to_string(),
            format!("{what} {}: {reason}", file.display())
        );
    }
}

/// What a writer did to its sink after the hang-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SinkCall {
    HangUp,
    ShutRead,
}

/// A sink that takes every frame and tells what else the writer did to it.
struct RecordingSink(mpsc::Sender<SinkCall>);

impl crate::net::TestFrameSink for RecordingSink {
    fn send_preamble(&mut self, _bytes: [u8; PREAMBLE_LEN]) -> std::io::Result<()> {
        Ok(())
    }

    fn send_frames(&mut self, _frames: Vec<u8>) -> std::io::Result<()> {
        Ok(())
    }

    fn hang_up(&mut self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "test may drop receiver before writer exits"
        )]
        let _ = self.0.send(SinkCall::HangUp);
    }

    fn shut_read(&mut self) {
        #[expect(
            clippy::let_underscore_must_use,
            reason = "test may drop receiver before writer exits"
        )]
        let _ = self.0.send(SinkCall::ShutRead);
    }
}

struct Parting {
    calls: mpsc::Receiver<SinkCall>,
    ended: mpsc::Receiver<()>,
}

impl Parting {
    fn start(
        linger: &crate::net::Linger,
        parting: crate::net::Parting,
        reader_ended: bool,
    ) -> Self {
        let (outbox, reader, _sent) = crate::net::Outbox::pair(linger);
        outbox.close(parting);
        if reader_ended {
            outbox.reader_ended();
        }
        let (calls, told) = mpsc::channel();
        let (done, ended) = mpsc::channel();
        thread::spawn(move || {
            reader.run_test_writer(Box::new(RecordingSink(calls)), dotaoss_core::BUILD_ID);
            #[expect(
                clippy::let_underscore_must_use,
                reason = "test may drop ended receiver before writer exits"
            )]
            let _ = done.send(());
        });
        Parting { calls: told, ended }
    }

    fn next_call(&self) -> SinkCall {
        self.calls
            .recv_timeout(HANG_GUARD)
            .expect("the writer acts")
    }

    fn calls_to_its_end(self) -> Vec<SinkCall> {
        self.ended
            .recv_timeout(HANG_GUARD)
            .expect("the writer ends");
        self.calls.try_iter().collect()
    }
}

#[test]
fn a_peer_let_go_is_read_on_until_its_linger_runs_out() {
    let switch = crate::net::LingerSwitch::default();
    let writer = Parting::start(
        &crate::net::Linger::Held(switch.clone()),
        crate::net::Parting::LetGo,
        false,
    );
    assert_eq!(writer.next_call(), SinkCall::HangUp);
    assert!(
        writer.ended.try_recv().is_err(),
        "it reads on while the linger holds"
    );
    assert!(
        writer.calls.try_recv().is_err(),
        "nothing is shut while the linger holds"
    );
    switch.fire();
    assert_eq!(writer.calls_to_its_end(), [SinkCall::ShutRead]);
}

#[test]
fn a_linger_of_a_span_runs_out_by_itself() {
    let writer = Parting::start(
        &crate::net::Linger::For(Duration::ZERO),
        crate::net::Parting::LetGo,
        false,
    );
    assert_eq!(
        writer.calls_to_its_end(),
        [SinkCall::HangUp, SinkCall::ShutRead]
    );
}

#[test]
fn a_peer_let_go_that_hangs_up_is_not_waited_for() {
    let switch = crate::net::LingerSwitch::default();
    let writer = Parting::start(
        &crate::net::Linger::Held(switch),
        crate::net::Parting::LetGo,
        true,
    );
    assert_eq!(
        writer.calls_to_its_end(),
        [SinkCall::HangUp, SinkCall::ShutRead]
    );
}

#[test]
fn at_the_match_end_a_peer_is_read_on_until_it_hangs_up() {
    let writer = Parting::start(
        &crate::net::Linger::For(Duration::ZERO),
        crate::net::Parting::MatchOver,
        false,
    );
    assert_eq!(
        writer.calls_to_its_end(),
        [SinkCall::HangUp],
        "the reading side stays open"
    );
}

#[test]
fn order_delays_for_other_seats_are_refused_with_the_options() {
    let mut opts = realtime(14);
    opts.order_delays = vec![OrderDelay { base: 1, jitter: 0 }; 3];
    assert_eq!(
        crate::game_loop::check_opts(&opts),
        Err("3 order delays for 2 seats; give one for all or one per seat".to_owned())
    );
}

/// WebSocket peers of a lobby over real sockets, in time that only the test moves.
#[cfg(feature = "websocket")]
mod websocket_silence {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::{SocketAddr, TcpStream};

    use dotaoss_proto::{ClientMsg, Role, ServerMsg, encode_frame_to_vec};
    use tokio_tungstenite::tungstenite::{Message, WebSocket, client};

    use super::*;
    use crate::game_loop::{TestHooks, run_hooked};
    use crate::net::{HeldTime, Listeners, WsListener};

    const IDLE: Duration = Duration::from_millis(300);
    /// The server sends three heartbeats in each idle timeout.
    const HEARTBEAT: Duration = Duration::from_millis(100);

    struct Lobby {
        time: HeldTime,
        address: SocketAddr,
    }

    impl Lobby {
        /// Waits for its second player, so it never becomes a match.
        fn open(hello_deadline: Option<Duration>) -> Self {
            let mut opts = realtime(12);
            opts.idle_timeout = Some(IDLE);
            opts.pick_time = Duration::from_secs(90);
            let tcp = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
            let ws = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
            let address = ws.local_addr().expect("bound");
            let time = HeldTime::start().expect("runtime");
            let listeners =
                Listeners::with_websocket(tcp, WsListener::new(ws, None)).held_by(&time);
            thread::spawn(move || run_hooked(listeners, opts, TestHooks { hello_deadline }));
            Self { time, address }
        }

        fn dial(&self) -> TcpStream {
            let socket = TcpStream::connect(self.address).expect("connection");
            socket
                .set_read_timeout(Some(HANG_GUARD))
                .expect("read guard");
            socket
        }

        fn websocket(&self) -> WebSocket<TcpStream> {
            let url = format!("ws://{}", self.address);
            client(url, self.dial()).expect("upgrade").0
        }
    }

    fn preamble() -> Vec<u8> {
        encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).to_vec()
    }

    fn hello() -> Vec<u8> {
        let hello = ClientMsg::hello(Role::Player, "slow browser", None);
        encode_frame_to_vec(&hello).expect("a greeting")
    }

    fn gives_a_seat(frame: &[u8]) -> bool {
        matches!(
            dotaoss_proto::decode_payload::<ServerMsg>(&frame[dotaoss_proto::LEN_PREFIX..]),
            Ok(ServerMsg::Welcome { slot: Some(_), .. })
        )
    }

    const BINARY: u8 = 2;
    const CLOSE: u8 = 8;
    const PING: u8 = 9;
    const PONG: u8 = 10;

    /// A peer that answers nothing by itself. One buffer holds all that is read: the server's first frame
    /// may come in one packet with the end of its upgrade response.
    struct RawWebSocket(BufReader<TcpStream>);

    impl RawWebSocket {
        fn open(lobby: &Lobby) -> Self {
            let mut link = Self(BufReader::new(lobby.dial()));
            let request = "GET / HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\n\
Connection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
            link.0
                .get_mut()
                .write_all(request.as_bytes())
                .expect("upgrade request");
            let mut response = String::new();
            while !response.ends_with("\r\n\r\n") {
                let read = link.0.read_line(&mut response).expect("upgrade response");
                assert_ne!(read, 0, "closed during the upgrade: {response}");
            }
            assert!(response.starts_with("HTTP/1.1 101"), "{response}");
            link
        }

        fn send(&mut self, opcode: u8, payload: &[u8]) {
            let mask = [1, 2, 3, 4];
            let size = u8::try_from(payload.len()).expect("a small frame");
            assert!(size < 126, "a small frame");
            let mut frame = vec![0x80 | opcode, 0x80 | size];
            frame.extend(mask);
            frame.extend(payload.iter().zip(mask.iter().cycle()).map(|(b, m)| b ^ m));
            self.0.get_mut().write_all(&frame).expect("a frame is sent");
        }

        fn receive(&mut self) -> (u8, Vec<u8>) {
            let mut header = [0; 2];
            self.0.read_exact(&mut header).expect("a frame");
            assert_eq!(header[1] & 0x80, 0, "server frames are unmasked");
            let size = match header[1] {
                126 => {
                    let mut encoded = [0; 2];
                    self.0.read_exact(&mut encoded).expect("a frame size");
                    u16::from_be_bytes(encoded).into()
                }
                127 => panic!("the waiting lobby should only send small frames"),
                size => usize::from(size),
            };
            let mut payload = vec![0; size];
            self.0
                .read_exact(&mut payload)
                .expect("a complete WebSocket frame");
            (header[0] & 0x0f, payload)
        }

        /// The next frame that is no message of the game.
        fn receive_control(&mut self) -> (u8, Vec<u8>) {
            loop {
                let (opcode, payload) = self.receive();
                if opcode != BINARY {
                    return (opcode, payload);
                }
            }
        }
    }

    #[test]
    fn a_seat_with_only_websocket_control_replies_outlives_six_idle_windows() {
        let lobby = Lobby::open(None);
        let mut link = lobby.websocket();
        for greeting in [preamble(), hello()] {
            link.send(Message::Binary(greeting.into())).expect("sent");
        }
        let answer = |link: &mut WebSocket<TcpStream>| {
            let message = link.read();
            message.expect("the transport still answers so the seat stays open")
        };
        assert_eq!(answer(&mut link), Message::Binary(preamble().into()));
        while !matches!(answer(&mut link), Message::Binary(frame) if gives_a_seat(&frame)) {}

        while lobby.time.now() < dotaoss_wire::MonoTime::ZERO + 6 * IDLE {
            lobby.time.advance(HEARTBEAT);
            loop {
                match answer(&mut link) {
                    Message::Ping(_) => break,
                    Message::Close(close) => panic!("transport-only seat closed: {close:?}"),
                    _ => {}
                }
            }
            link.flush().expect("automatically queued control Pong");
        }
    }

    #[test]
    fn a_websocket_transport_that_stops_answering_gets_a_close_reason() {
        let lobby = Lobby::open(None);
        let mut link = RawWebSocket::open(&lobby);
        link.send(BINARY, &preamble());
        link.send(BINARY, &hello());
        assert_eq!(link.receive(), (BINARY, preamble()));
        while !matches!(link.receive(), (BINARY, frame) if gives_a_seat(&frame)) {}

        lobby.time.advance(HEARTBEAT);
        let (opcode, heartbeat) = link.receive_control();
        assert_eq!(opcode, PING);
        link.send(PONG, &heartbeat);

        // From here on it is silent. The server may read the last answer only after the next heartbeat or two.
        let mut silent_for = Duration::ZERO;
        let reason = loop {
            assert!(
                silent_for < 2 * IDLE,
                "the silent transport was never closed"
            );
            lobby.time.advance(HEARTBEAT);
            silent_for += HEARTBEAT;
            match link.receive_control() {
                (PING, _) => {}
                (CLOSE, reason) => break reason,
                other => panic!("neither a heartbeat nor a close frame: {other:?}"),
            }
        };
        assert!(silent_for >= IDLE, "closed after only {silent_for:?}");
        assert!(reason.starts_with(&4001u16.to_be_bytes()), "{reason:?}");
        assert_eq!(&reason[2..], b"game transport idle");
    }

    #[test]
    fn a_websocket_stranger_answering_control_pings_still_needs_hello() {
        let lobby = Lobby::open(Some(2 * IDLE + HEARTBEAT / 2));
        let mut link = lobby.websocket();
        // The server counts its heartbeats from its first message on.
        let first = link.read().expect("the server's preamble");
        assert_eq!(first, Message::Binary(preamble().into()));
        for _ in 0..6 {
            lobby.time.advance(HEARTBEAT);
            while !matches!(
                link.read().expect("no close before the Hello deadline"),
                Message::Ping(_)
            ) {}
            link.flush().expect("the automatic WebSocket reply");
        }
        lobby.time.advance(HEARTBEAT / 2);
        loop {
            match link.read().expect("the peer is let go with a close frame") {
                Message::Close(close) => {
                    assert!(
                        close.is_none(),
                        "Hello deadline, not transport idle: {close:?}"
                    );
                    return;
                }
                Message::Ping(_) => {
                    panic!("control replies kept a connection that never sent Hello")
                }
                _ => {}
            }
        }
    }
}
