#![cfg(all(feature = "host", feature = "parity"))]

//! Deterministic host policy and `FaultPipe` bad-network test suite (`< 2 s`, zero sockets,
//! zero `thread::sleep`, zero `Instant::now`).

mod bad_network_profiles;
mod fault_matrix;
mod picks_and_limits;
mod recorded_draft;
mod reserved_and_leave;
mod spectators_chat_versions;

use std::io::Read as _;
use std::net::IpAddr;
use std::time::Duration;

use dotaoss_proto::{
    Audience, Body, ClientMsg, DraftAction, FrameReader, HeroId, Line, NavTarget, Order, PlayerId,
    RejectReason, ReplayRecord, Role, SeatKey, ServerMsg, SlotId, Team, Tick, TickMode, Vec2,
    WorldView,
};
use dotaoss_testkit::host::{
    MemoryHost, ReservedSeat, ServerOpts, VersionSource, default_opts, drain_replies,
    extract_welcome, send_msg,
};

pub(crate) const TICK: Duration = Duration::from_nanos(33_333_334);
pub(crate) const KEYS: [SeatKey; 3] = [SeatKey([1; 32]), SeatKey([2; 32]), SeatKey([3; 32])];
pub(crate) const REFEREE: SeatKey = SeatKey([9; 32]);

pub(crate) fn opts(seed: u64) -> ServerOpts {
    let mut o = default_opts(seed);
    o.idle_timeout = None;
    o.tick_rate = 30;
    o.map = dotaoss_proto::MapId(0);
    o.rules = dotaoss_proto::RulePreset::Default;
    o.ack_timeout_ticks = 600;
    o
}

pub(crate) fn reserved_seat(key: SeatKey, name: &str, team: Team) -> ReservedSeat {
    ReservedSeat {
        key,
        name: name.to_owned(),
        team,
        kind: None,
        version: VersionSource::Client,
    }
}

pub(crate) fn reserved_opts(seed: u64) -> ServerOpts {
    let mut o = opts(seed);
    o.reserved = vec![
        reserved_seat(KEYS[0], "zero", Team::Radiant),
        reserved_seat(KEYS[1], "one", Team::Dire),
    ];
    o.referee_key = Some(REFEREE);
    o
}

pub(crate) fn say(to: Audience, text: &str) -> ClientMsg {
    ClientMsg::Say(Line {
        to,
        body: Body::Text(text.to_owned()),
    })
}

pub(crate) fn move_order(seq: u32, x: i32, y: i32) -> ClientMsg {
    move_order_seen(seq, x, y, None)
}

pub(crate) fn move_order_seen(seq: u32, x: i32, y: i32, seen: Option<u32>) -> ClientMsg {
    ClientMsg::Order {
        seq,
        unit: None,
        order: Order::Move {
            target: NavTarget::Pos(Vec2::from_ints(x, y)),
        },
        seen: seen.map(Tick::new),
        queue: dotaoss_proto::QueueMode::Now,
        layout: None,
    }
}

pub(crate) fn hello_from(
    host: &mut MemoryHost,
    ip: Option<IpAddr>,
    role: Role,
    name: &str,
    key: Option<SeatKey>,
) -> std::io::Result<PlayerId> {
    let peer = host.connect_from(ip)?;
    let pipe = host.pipe_mut(peer).expect("fresh pipe");
    pipe.queue_preamble(dotaoss_core::BUILD_ID);
    pipe.queue_msg(&ClientMsg::hello(role, name, key))?;
    host.pump_all(peer);
    Ok(peer)
}

pub(crate) fn connect_and_hello(
    host: &mut MemoryHost,
    role: Role,
    name: &str,
    key: Option<SeatKey>,
) -> PlayerId {
    hello_from(host, None, role, name, key).expect("connect_and_hello")
}

pub(crate) fn join_bot(
    host: &mut MemoryHost,
    name: &str,
    key: Option<SeatKey>,
    hero: HeroId,
    ready: bool,
) -> (PlayerId, SlotId, SeatKey) {
    let peer = connect_and_hello(host, Role::Bot, name, key);
    let replies = drain_replies(host, peer);
    let (slot, rejoin) = extract_welcome(&replies).expect("welcomed bot");
    let slot = slot.expect("bot seat");
    send_msg(host, peer, &ClientMsg::Draft(DraftAction::PickHero(hero)));
    if ready {
        send_msg(host, peer, &ClientMsg::Draft(DraftAction::SetReady(true)));
    }
    (peer, slot, rejoin)
}

pub(crate) fn start_lockstep_match(
    host: &mut MemoryHost,
    peers: &[PlayerId],
) -> Vec<Vec<ServerMsg>> {
    // Advance once to transition lobby -> Playing, then once for tick 1.
    assert!(host.advance(Duration::ZERO).expect("start match").is_none());
    assert!(host.advance(Duration::ZERO).expect("tick 1").is_none());
    peers.iter().map(|&p| drain_replies(host, p)).collect()
}

pub(crate) fn step_lockstep(
    host: &mut MemoryHost,
    peers: &[PlayerId],
    ack_tick: u32,
) -> Vec<Vec<ServerMsg>> {
    for &p in peers {
        send_msg(
            host,
            p,
            &ClientMsg::Ack {
                tick: Tick::new(ack_tick),
            },
        );
    }
    assert!(
        host.advance(Duration::ZERO)
            .expect("lockstep tick")
            .is_none()
    );
    peers.iter().map(|&p| drain_replies(host, p)).collect()
}

pub(crate) fn last_snapshot(msgs: &[ServerMsg]) -> Option<&WorldView> {
    msgs.iter().rev().find_map(|msg| match msg {
        ServerMsg::Tick(rec) => Some(&rec.view),
        ServerMsg::Spectate(full) => Some(&full.view),
        _ => None,
    })
}

pub(crate) fn assert_refused(host: &mut MemoryHost, peer: PlayerId, expected: RejectReason) {
    let replies = drain_replies(host, peer);
    assert!(
        replies.contains(&ServerMsg::Refused { reason: expected }),
        "expected Refused({expected:?}), got {replies:?}"
    );
    assert!(!host.is_connected(peer));
}

pub(crate) fn decode_replay_records(drp_bytes: &[u8]) -> Vec<ReplayRecord> {
    let mut unpacked = Vec::new();
    dotaoss_replay::reader::UnpackedReplay::new(std::io::Cursor::new(drp_bytes.to_vec()))
        .read_to_end(&mut unpacked)
        .expect("unpack replay");
    let mut reader = FrameReader::new();
    let mut join = dotaoss_replay::keyframes::JoinSkip::default();
    let mut out = Vec::new();
    let mut rest = unpacked.as_slice();
    while !rest.is_empty() {
        let take = rest.len().min(reader.remaining_room());
        reader.push(&rest[..take]).expect("push");
        rest = &rest[take..];
        while let Some(rec) = reader.next_message::<ReplayRecord>().expect("record") {
            if join.admits(&rec) {
                out.push(rec);
            }
        }
    }
    out
}

pub(crate) fn make_lockstep(mut o: ServerOpts) -> ServerOpts {
    o.mode = TickMode::Lockstep;
    o.ack_timeout_ticks = 600;
    o
}
