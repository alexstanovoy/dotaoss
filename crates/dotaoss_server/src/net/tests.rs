//! Low-level OS-socket, writer-thread linger, and WebSocket transport heartbeat tests.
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

const HANG_GUARD: Duration = Duration::from_secs(300);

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

#[cfg(feature = "websocket")]
fn game_websocket(
    idle: Duration,
    hello_deadline: Option<Duration>,
) -> tokio_tungstenite::tungstenite::WebSocket<std::net::TcpStream> {
    use tokio_tungstenite::tungstenite::client;

    let mut opts = realtime(12);
    opts.idle_timeout = Some(idle);
    opts.pick_time = Duration::from_secs(90);
    let tcp = TcpListener::bind("127.0.0.1:0").expect("TCP listener");
    let ws = TcpListener::bind("127.0.0.1:0").expect("WebSocket listener");
    let address = ws.local_addr().expect("bound");
    let listeners =
        crate::net::Listeners::with_websocket(tcp, crate::net::WsListener::new(ws, None));
    let hooks = crate::game_loop::TestHooks { hello_deadline };
    thread::spawn(move || crate::game_loop::run_hooked(listeners, opts, hooks));
    let socket = std::net::TcpStream::connect(address).expect("connection");
    socket
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("read guard");
    client(format!("ws://{address}"), socket)
        .expect("upgrade")
        .0
}

#[cfg(feature = "websocket")]
fn seated_websocket(
    idle: Duration,
) -> tokio_tungstenite::tungstenite::WebSocket<std::net::TcpStream> {
    use dotaoss_proto::{ClientMsg, Role, encode_frame_to_vec};
    use tokio_tungstenite::tungstenite::Message;

    let mut link = game_websocket(idle, None);
    link.send(Message::Binary(
        encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID)
            .to_vec()
            .into(),
    ))
    .expect("send preamble");
    let hello = ClientMsg::hello(Role::Player, "slow browser", None);
    link.send(Message::Binary(
        encode_frame_to_vec(&hello).expect("a greeting").into(),
    ))
    .expect("send greeting");
    link
}

#[cfg(feature = "websocket")]
#[test]
fn a_seat_with_only_websocket_control_replies_outlives_six_idle_windows() {
    use dotaoss_proto::ServerMsg;
    use tokio_tungstenite::tungstenite::Message;

    let mut link = seated_websocket(Duration::from_millis(300));
    let mut replies = 0;
    let mut preamble_seen = false;
    let mut seated = false;
    for _ in 0..4096 {
        match link
            .read()
            .expect("the transport still answers so the seat stays open")
        {
            Message::Ping(_) => {
                link.flush().expect("automatically queued control Pong");
                replies += 1;
                if replies == 18 {
                    assert!(seated, "the peer held a seat");
                    return;
                }
            }
            Message::Binary(frame) => {
                if !preamble_seen {
                    assert_eq!(
                        frame.as_ref(),
                        encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).as_slice()
                    );
                    preamble_seen = true;
                    continue;
                }
                seated |= matches!(
                    dotaoss_proto::decode_payload::<ServerMsg>(&frame[dotaoss_proto::LEN_PREFIX..]),
                    Ok(ServerMsg::Welcome { slot: Some(_), .. })
                );
            }
            Message::Close(close) => panic!("transport-only seat closed: {close:?}"),
            _ => {}
        }
    }
    panic!("the transport did not send enough heartbeats");
}

#[cfg(feature = "websocket")]
#[test]
fn a_websocket_transport_that_stops_answering_gets_a_close_reason() {
    use dotaoss_proto::ServerMsg;
    use std::io::{Read, Write};

    let mut link = seated_websocket(Duration::from_millis(300));
    let socket = link.get_mut();
    let mut preamble_seen = false;
    let mut seated = false;
    let mut replied = false;

    for _ in 0..256 {
        let mut header = [0; 2];
        socket
            .read_exact(&mut header)
            .expect("a frame with the server's close reason");
        assert_eq!(header[1] & 0x80, 0, "server frames are unmasked");
        let size = match header[1] {
            126 => {
                let mut encoded = [0; 2];
                socket.read_exact(&mut encoded).expect("a frame size");
                u16::from_be_bytes(encoded).into()
            }
            127 => panic!("the waiting lobby should only send small frames"),
            size => usize::from(size),
        };
        let mut frame = vec![0; size];
        socket
            .read_exact(&mut frame)
            .expect("a complete WebSocket frame");
        match header[0] & 0x0f {
            2 => {
                if !preamble_seen {
                    assert_eq!(
                        frame.as_slice(),
                        encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).as_slice()
                    );
                    preamble_seen = true;
                    continue;
                }
                seated |= matches!(
                    dotaoss_proto::decode_payload::<ServerMsg>(&frame[dotaoss_proto::LEN_PREFIX..]),
                    Ok(ServerMsg::Welcome { slot: Some(_), .. })
                );
            }
            9 if !replied => {
                let mask = [1, 2, 3, 4];
                let mut pong = vec![0x8a, 0x80 | u8::try_from(size).expect("control frame size")];
                pong.extend(mask);
                pong.extend(
                    frame
                        .iter()
                        .zip(mask.iter().cycle())
                        .map(|(byte, mask)| byte ^ mask),
                );
                socket
                    .write_all(&pong)
                    .expect("reply to the first transport heartbeat");
                replied = true;
            }
            8 => {
                assert!(
                    seated,
                    "the peer held a seat before its transport went silent"
                );
                assert!(frame.starts_with(&4001u16.to_be_bytes()), "{frame:?}");
                assert_eq!(&frame[2..], b"game transport idle");
                assert!(replied, "the transport first replied, then went silent");
                return;
            }
            _ => {}
        }
    }
    panic!("the silent transport never received a close frame");
}

#[cfg(feature = "websocket")]
#[test]
fn a_websocket_stranger_answering_control_pings_still_needs_hello() {
    use tokio_tungstenite::tungstenite::Message;

    let mut link = game_websocket(Duration::from_millis(300), Some(Duration::from_millis(650)));
    let mut replied = false;
    for _ in 0..32 {
        match link.read().expect("the peer is let go with a close frame") {
            Message::Ping(_) => {
                link.flush().expect("the automatic WebSocket reply");
                replied = true;
            }
            Message::Close(close) => {
                assert!(
                    replied,
                    "the transport answered control pings before the Hello deadline"
                );
                assert!(
                    close.is_none(),
                    "Hello deadline, not transport idle: {close:?}"
                );
                return;
            }
            _ => {}
        }
    }
    panic!("control replies kept a connection that never sent Hello");
}
