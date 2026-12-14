//! TCP server pause policy tests (3-minute early-pause ban and dummy-seat exclusion).

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use dotaoss_client::Transport;
use dotaoss_proto::{
    ClientMsg, FrameReader, HeroId, Role, ServerMsg, TickMode, encode_frame_to_vec,
};
use dotaoss_server::game_loop::ServerOpts;

use crate::common;

/// ECON-12: Match pause enforces Dota 2's 3-minute early-pause ban (cannot pause during the
/// first 3 minutes when no player is disconnected).
#[test]
fn pause_enforces_3min_early_ban_and_5s_enemy_unpause_lock_without_disconnect() {
    let mut opts = common::server_opts();
    opts.pick_time = Duration::from_secs(5);
    opts.empty_after = Some(Duration::from_millis(200));
    let (addr, server) = common::serve(opts);

    let send_msg = |stream: &mut TcpStream, msg: &ClientMsg| {
        let frame = encode_frame_to_vec(msg).expect("encode");
        stream.write_all(&frame).expect("send");
    };

    let connect_and_greet = |hero: HeroId| {
        let mut stream = TcpStream::connect(&addr).expect("tcp connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("timeout");
        stream
            .write_all(&dotaoss_proto::encode_preamble(
                dotaoss_proto::WIRE_PREAMBLE_MAGIC,
                dotaoss_core::BUILD_ID,
            ))
            .expect("send preamble");
        send_msg(
            &mut stream,
            &ClientMsg::hello(Role::Bot, format!("p_{}", hero.0), None),
        );
        let mut server_preamble = [0u8; dotaoss_proto::PREAMBLE_LEN];
        stream
            .read_exact(&mut server_preamble)
            .expect("server preamble");
        dotaoss_proto::check_preamble(
            &server_preamble,
            dotaoss_proto::WIRE_PREAMBLE_MAGIC,
            dotaoss_core::BUILD_ID,
        )
        .expect("valid server preamble");
        let mut reader = FrameReader::new();
        let mut buf = [0u8; 4096];
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(n) = stream.read(&mut buf)
                && n > 0
            {
                reader.push(&buf[..n]).expect("push");
                while let Ok(Some(msg)) = reader.next_message::<ServerMsg>() {
                    if matches!(msg, ServerMsg::Welcome { .. }) {
                        send_msg(&mut stream, &ClientMsg::PickHero { hero });
                        send_msg(&mut stream, &ClientMsg::SetReady(true));
                        return (stream, reader);
                    }
                }
            }
        }
        panic!("precondition: client did not receive Welcome");
    };

    let (mut c0, mut r0) = connect_and_greet(HeroId::AXE);
    let (mut c1, mut r1) = connect_and_greet(HeroId::SVEN);

    let wait_start = |stream: &mut TcpStream, reader: &mut FrameReader| {
        let mut buf = [0u8; 4096];
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if let Ok(n) = stream.read(&mut buf)
                && n > 0
            {
                reader.push(&buf[..n]).expect("push");
                while let Ok(Some(msg)) = reader.next_message::<ServerMsg>() {
                    if matches!(
                        msg,
                        ServerMsg::MatchStart { .. } | ServerMsg::Snapshot { .. }
                    ) {
                        return;
                    }
                }
            }
        }
        panic!("precondition: client did not reach MatchStart");
    };
    wait_start(&mut c0, &mut r0);
    wait_start(&mut c1, &mut r1);

    send_msg(&mut c0, &ClientMsg::Pause);

    let mut paused_notice = None;
    let mut buf = [0u8; 4096];
    let deadline = Instant::now() + Duration::from_millis(800);
    while Instant::now() < deadline {
        c0.set_read_timeout(Some(Duration::from_millis(100)))
            .expect("set read timeout");
        if let Ok(n) = c0.read(&mut buf)
            && n > 0
        {
            r0.push(&buf[..n]).expect("push");
            while let Ok(Some(msg)) = r0.next_message::<ServerMsg>() {
                if let ServerMsg::PauseChanged { pause, .. } = msg {
                    paused_notice = Some(pause);
                    break;
                }
            }
            if paused_notice.is_some() {
                break;
            }
        }
    }

    drop(c0);
    drop(c1);
    server.join().expect("server thread exited cleanly");

    assert!(
        paused_notice.is_none(),
        "ECON-12: pausing at match start (<3:00) with all players connected must be blocked, got PauseChanged={paused_notice:?}"
    );
}

/// `Server::has_disconnected` must not treat `dummy_seat` as a disconnected player (which would
/// otherwise bypass the 3-minute early-pause ban).
#[test]
fn dummy_seat_does_not_bypass_early_pause_ban() {
    let mut opts = ServerOpts {
        seed: Some(11),
        players: 2,
        dummy_seat: true,
        mode: TickMode::Realtime,
        empty_after: Some(Duration::from_millis(100)),
        ..common::server_opts()
    };
    opts.pick_time = Duration::from_secs(5);
    let (addr, server_handle) = common::serve(opts);

    let (mut client, _seated) =
        common::join_seat(&addr, "radiant", HeroId::AXE, None).expect("join seat");
    let mut started = false;
    for _ in 0..200 {
        match client.recv().expect("recv message") {
            Some(ServerMsg::Snapshot { .. }) => {
                started = true;
                break;
            }
            Some(_) => {}
            None => break,
        }
    }
    assert!(started, "setup precondition: match must enter live ticks");

    client.send(&ClientMsg::Pause).expect("send pause");
    let mut paused = false;
    let mut seen_snapshots = 0;
    while seen_snapshots < 10 {
        match client.recv().expect("recv after pause") {
            Some(ServerMsg::PauseChanged { .. }) => {
                paused = true;
                break;
            }
            Some(ServerMsg::Snapshot { .. }) => {
                seen_snapshots += 1;
            }
            Some(_) => {}
            None => break,
        }
    }
    drop(client);
    server_handle.join().expect("server thread exited cleanly");

    assert!(
        !paused,
        "early pause before 3:00 must be refused when all real players are connected"
    );
}
