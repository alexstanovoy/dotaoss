//! Writes deterministic, compact seed inputs for all 17 fuzz targets under both `fuzz/corpus/`
//! and `fuzz/seeds/`:
//! `cargo run --manifest-path fuzz/Cargo.toml --example seeds`.

#[path = "../../crates/dotaoss_delta_stream/tests/stream/world.rs"]
mod stream_world;

use dotaoss_world::LocalMatchKits as _;
use std::io::Cursor;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Arc;

use dotaoss_delta_stream::{
    ControlFrame, FrameLimits, LogConfig, LogReader, LogWriter, Publisher, PublisherConfig, Trailer,
};
use dotaoss_proto::{
    AbilitySlot, AttackTarget, Audience, Body, CameraTarget, Cheat, ClientMsg, Codec, DraftAction,
    EntityId, EventKind, Fixed, FullRecord, HeroId, ItemId, ItemSlot, Line, LobbySlot, MapPos,
    MatchAction, MatchInfo, MatchReport, MatchStats, NavTarget, Order, Pick, PickPhase, PlayerId,
    QueueMode, RecordedOrder, RejectReason, ReplayRecord, Role, RulePreset, SeatIdentity, SeatKey,
    SeatOrder, ServerMsg, SideRecord, SkippedTick, SlotId, SlotOrder, Target, Team, Tick, TickMode,
    Ticks, Vec2, WorldView, encode_frame_to_vec, encode_match_report,
};

const MAX_COMMITTED_SEED_BYTES: usize = 4 * 1024;

/// One piece from raw already-encoded payload bytes.
fn piece_raw(conn: u8, body: &[u8]) -> Vec<u8> {
    let mut out = u16::try_from(body.len() + 1)
        .expect("small")
        .to_le_bytes()
        .to_vec();
    out.push(conn);
    out.extend_from_slice(body);
    out
}

/// One piece: the connection, then the message's payload.
fn piece(conn: u8, msg: &ClientMsg) -> Vec<u8> {
    let body = &encode_frame_to_vec(msg).expect("encodes")[4..];
    piece_raw(conn, body)
}

fn u16_frame(payload: &[u8]) -> Vec<u8> {
    let mut out = u16::try_from(payload.len())
        .expect("u16 frame")
        .to_le_bytes()
        .to_vec();
    out.extend_from_slice(payload);
    out
}

fn payload_of<T: serde::Serialize>(value: &T) -> Vec<u8> {
    encode_frame_to_vec(value).expect("encodes")[4..].to_vec()
}

fn write_seed(target: &str, name: &str, bytes: &[u8]) {
    assert!(
        bytes.len() <= MAX_COMMITTED_SEED_BYTES,
        "committed seed {target}/{name} is {} bytes (> {MAX_COMMITTED_SEED_BYTES})",
        bytes.len()
    );
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for bucket in ["corpus", "seeds"] {
        let dir = root.join(bucket).join(target);
        std::fs::create_dir_all(&dir).expect("seed dir");
        std::fs::write(dir.join(name), bytes).expect("write seed");
    }
}

fn order(seq: u32, order: Order) -> ClientMsg {
    ClientMsg::Order {
        seq,
        unit: None,
        order,
        seen: Some(Tick::new(seq)),
        // Mix Now, Append, and ReplaceQueued so the corpus exercises all queue modes.
        queue: match seq % 3 {
            0 => dotaoss_proto::QueueMode::Append,
            2 => dotaoss_proto::QueueMode::ReplaceQueued,
            _ => dotaoss_proto::QueueMode::Now,
        },
        layout: None,
    }
}

fn cheat_msg(seq: u32, cheat: Cheat) -> ClientMsg {
    ClientMsg::Cheat {
        seq,
        unit: None,
        cheat: Box::new(cheat),
        seen: Some(Tick::new(seq)),
    }
}

fn compact_match_info() -> MatchInfo {
    let rules = dotaoss_core::rules_for(dotaoss_core::DEMO_ID, RulePreset::HeroDemo);
    MatchInfo {
        match_id: 1,
        map: dotaoss_core::DEMO_ID,
        tick_rate: 30,
        mode: TickMode::Lockstep,
        picks: vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::PUDGE,
            },
        ],
        cheats: true,
        catalogue: dotaoss_core::Catalogue::FULL.items(),
        neutral_items: true,
        rules,
    }
}

fn compact_lobby_state() -> ServerMsg {
    ServerMsg::LobbyState {
        slots: vec![
            LobbySlot {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                name: "Alice".into(),
                role: Some(Role::Player),
                hero: Some(HeroId::SHADOW_FIEND),
                ready: true,
            },
            LobbySlot {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                name: "BotOne".into(),
                role: Some(Role::Bot),
                hero: Some(HeroId::PUDGE),
                ready: true,
            },
        ],
        same_heroes: false,
        pick: Box::new(PickPhase::Waiting),
        heroes: Vec::new(),
    }
}

fn compact_match_stats() -> MatchStats {
    MatchStats {
        duration: Ticks::new(30),
        slots: Vec::new(),
        leaves: Vec::new(),
    }
}

fn main() {
    proto_decode_seeds();
    client_stream_seeds();
    client_replay_seeds();
    profile_seeds();
    neutral_order_seeds();
    server_session_seeds();
    session_ingest_seeds();
    preamble_decode_seeds();
    wire_tcp_server_seeds();
    wire_ws_server_seeds();
    wire_outbox_seeds();
    wire_client_socket_seeds();
    wire_admission_seeds();
    stream_seeds();
    stream_log_seeds();
    stream_page_request_seeds();
}

fn proto_decode_seeds() {
    let cases: [(&str, Vec<u8>); 10] = [
        (
            "seed-client-hello",
            payload_of(&ClientMsg::hello_with_agent(
                Role::Bot,
                "engine",
                None,
                Some("v1.0".into()),
            )),
        ),
        (
            "seed-client-order",
            payload_of(&ClientMsg::Order {
                seq: 1,
                unit: None,
                order: Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::Pos(Vec2::from_ints(7000, 7000)),
                },
                seen: Some(Tick::new(10)),
                queue: dotaoss_proto::QueueMode::Append,
                layout: None,
            }),
        ),
        (
            "seed-client-say",
            payload_of(&ClientMsg::Say(Line {
                to: Audience::All,
                body: Body::Text("glhf".into()),
            })),
        ),
        (
            "seed-server-welcome",
            payload_of(&ServerMsg::Welcome {
                player_id: PlayerId(1),
                slot: Some(SlotId::of::<0>()),
                tick_rate: 30,
                mode: TickMode::Lockstep,
                rejoin: SeatKey([3; 32]),
            }),
        ),
        ("seed-server-lobby", payload_of(&compact_lobby_state())),
        (
            "seed-server-spectate",
            payload_of(&ServerMsg::Spectate(Box::new(FullRecord {
                tick: Tick::new(2),
                view: WorldView {
                    tick: Tick::new(2),
                    skipped_ticks: vec![SkippedTick {
                        tick: Tick::new(1),
                        events: vec![EventKind::BoughtBack {
                            slot: SlotId::of::<0>(),
                        }],
                    }],
                    ..WorldView::default()
                },
                events: vec![EventKind::MegaCreeps {
                    team: Team::Radiant,
                }],
            }))),
        ),
        (
            "seed-replay-orders",
            payload_of(&ReplayRecord::Orders {
                tick: Tick::new(5),
                orders: vec![SlotOrder {
                    slot: SlotId::of::<0>(),
                    order: RecordedOrder::Seat(SeatOrder::Glyph),
                }],
            }),
        ),
        (
            "seed-seat-identity",
            payload_of(&SeatIdentity {
                slot: SlotId::of::<0>(),
                name: "engine".into(),
                bot: true,
                version: Some("v1.0".into()),
            }),
        ),
        (
            "seed-match-report",
            encode_match_report(&MatchReport {
                picks: compact_match_info().picks,
                stats: compact_match_stats(),
            })
            .expect("encode report"),
        ),
        (
            "seed-framed-ping",
            u16_frame(&encode_frame_to_vec(&ServerMsg::Ping).expect("ping frame")),
        ),
    ];
    for (name, bytes) in cases {
        write_seed("proto_decode", name, &bytes);
    }
}

fn client_stream_seeds() {
    let lobby = compact_lobby_state();
    let ident = ServerMsg::SeatIdentity(SeatIdentity {
        slot: SlotId::of::<0>(),
        name: "Alice".into(),
        bot: false,
        version: None,
    });
    let start = ServerMsg::MatchStart {
        info: Box::new(compact_match_info()),
    };
    let over = ServerMsg::MatchOver {
        winner: Team::Radiant,
        stats: compact_match_stats(),
    };

    let spectate_msgs = [
        lobby.clone(),
        ident.clone(),
        start.clone(),
        ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(1),
            view: WorldView {
                tick: Tick::new(1),
                ..WorldView::default()
            },
            events: vec![EventKind::BoughtBack {
                slot: SlotId::of::<0>(),
            }],
        })),
        over.clone(),
    ];
    let mut spectator_seed = vec![0x00u8];
    for msg in &spectate_msgs {
        spectator_seed.extend_from_slice(&u16_frame(&payload_of(msg)));
    }
    write_seed("client_stream", "seed-spectator", &spectator_seed);

    let mut side_rec = SideRecord::empty(Team::Radiant);
    side_rec.tick = Tick::new(1);
    side_rec.view.tick = Tick::new(1);
    side_rec.view.viewer = Some(Team::Radiant);
    let seat_msgs = [
        lobby,
        ident,
        start,
        ServerMsg::Tick(Box::new(side_rec)),
        ServerMsg::OrderRejected {
            seq: 1,
            reason: RejectReason::NotReady,
        },
        over,
    ];
    let mut seat_seed = vec![0x90u8];
    for msg in &seat_msgs {
        seat_seed.extend_from_slice(&u16_frame(&payload_of(msg)));
    }
    write_seed("client_stream", "seed-seat", &seat_seed);
}

fn client_replay_seeds() {
    let records = [
        ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(compact_match_info()),
        }),
        ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(1),
            view: WorldView {
                tick: Tick::new(1),
                ..WorldView::default()
            },
            events: Vec::new(),
        }))),
        ReplayRecord::Orders {
            tick: Tick::new(1),
            orders: vec![SlotOrder {
                slot: SlotId::of::<0>(),
                order: RecordedOrder::Unit {
                    unit: None,
                    order: Order::Move {
                        target: NavTarget::Pos(Vec2::from_ints(1500, 1500)),
                    },
                    queue: QueueMode::Now,
                },
            }],
        },
        ReplayRecord::Msg(ServerMsg::MatchOver {
            winner: Team::Radiant,
            stats: compact_match_stats(),
        }),
    ];
    let mut plain_frames = Vec::new();
    for rec in &records {
        plain_frames.extend_from_slice(&encode_frame_to_vec(rec).expect("encode record"));
    }

    // Mode 0: uncompressed framed replay records after the target's preamble.
    let mut mode0 = vec![0x00u8];
    mode0.extend_from_slice(&plain_frames);
    write_seed("client_replay", "seed-plain", &mode0);

    // Mode 1: Zstd stored block payload (after the target's preamble + ZSTD_MAGIC).
    let mut mode1 = vec![0x01u8, 0x00, 7 << 3];
    let block = 1u32 | ((plain_frames.len() as u32) << 3);
    mode1.extend_from_slice(&block.to_le_bytes()[..3]);
    mode1.extend_from_slice(&plain_frames);
    write_seed("client_replay", "seed-zstd-stored", &mode1);

    // Mode 2: trailing data after the target's stored Ping stream.
    let mut mode2 = vec![0x02u8];
    mode2.extend_from_slice(
        &encode_frame_to_vec(&ReplayRecord::Msg(ServerMsg::Ping)).expect("ping"),
    );
    write_seed("client_replay", "seed-zstd-ping-tail", &mode2);
}

fn server_session_seeds() {
    let pos = |x: i32, y: i32| Vec2 {
        x: Fixed { raw: x << 16 },
        y: Fixed { raw: y << 16 },
    };
    let script = [
        (0, ClientMsg::hello(Role::Player, "one", None)),
        (1, ClientMsg::hello(Role::Bot, "two", None)),
        (2, ClientMsg::hello(Role::Spectator, "eyes", None)),
        (
            3,
            ClientMsg::hello(Role::Referee, "ref", Some(SeatKey([7; 32]))),
        ),
        (
            0,
            ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
        ),
        (1, ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE))),
        // Hold the remaining input until the host starts the match, so
        // even an immediately drained seed reaches the order path.
        (0x08, ClientMsg::Draft(DraftAction::SetReady(true))),
        (0x09, ClientMsg::Draft(DraftAction::SetReady(true))),
        (
            2,
            ClientMsg::ViewAs {
                seat: Some(dotaoss_proto::SeatSlot::of::<1>()),
            },
        ),
        (
            0,
            order(
                1,
                Order::Move {
                    target: NavTarget::Pos(pos(8000, 8000)),
                },
            ),
        ),
        (
            1,
            order(
                1,
                Order::Attack {
                    target: AttackTarget::Pos(pos(100, 100)),
                },
            ),
        ),
        // The neutral slot: start past pregame so Tier 1 unlocks, grant Madstone, craft,
        // and use the equipped neutral artifact.
        (0, cheat_msg(2, Cheat::StartGame)),
        (
            0,
            cheat_msg(
                3,
                Cheat::Madstone {
                    amount: dotaoss_proto::CheatMadstone::of::<6>(),
                },
            ),
        ),
        (
            0,
            order(
                4,
                Order::CraftNeutral {
                    artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                    enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
                },
            ),
        ),
        (
            0,
            order(
                5,
                Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    target: Target::None,
                },
            ),
        ),
        (0, ClientMsg::Ack { tick: Tick::new(3) }),
        (
            1,
            order(
                2,
                Order::Attack {
                    target: AttackTarget::Unit(EntityId::new(1, 1)),
                },
            ),
        ),
        (0, ClientMsg::Pong),
    ];
    let mut input: Vec<u8> = script
        .iter()
        .flat_map(|(conn, msg)| piece(*conn, msg))
        .collect();
    // Append a raw out-of-domain ItemSlot(200) wire frame (matching full ClientMsg::Order layout
    // including the trailing QueueMode field) so the fuzzer exercises decode failure.
    let bad_slot_body = payload_of(&(
        3u8,
        6u32,
        None::<EntityId>,
        (3u8, 200u8, Target::None),
        Some(Tick::new(6)),
        QueueMode::Now,
        None::<u32>,
    ));
    let valid_slot_body = payload_of(&ClientMsg::Order {
        seq: 6,
        unit: None,
        order: Order::Use {
            slot: ItemSlot::of::<0>(),
            target: Target::None,
        },
        seen: Some(Tick::new(6)),
        queue: QueueMode::Now,
        layout: None,
    });
    assert_eq!(
        bad_slot_body.len(),
        valid_slot_body.len(),
        "raw bad-slot ClientMsg::Order seed must match full frame length including QueueMode"
    );
    input.extend_from_slice(&piece_raw(0, &bad_slot_body));
    write_seed("server_session", "seed-match", &input);
    write_seed(
        "server_session",
        "seed-truncated",
        &input[..input.len() / 2],
    );
    let lobby: Vec<u8> = script
        .iter()
        .take_while(|(_, msg)| !matches!(msg, ClientMsg::Draft(DraftAction::SetReady(_))))
        .flat_map(|(conn, msg)| piece(*conn, msg))
        .collect();
    write_seed("server_session", "seed-lobby", &lobby);

    let control_script = [
        (0, ClientMsg::hello(Role::Player, "one", None)),
        (1, ClientMsg::hello(Role::Bot, "two", None)),
        (0, ClientMsg::Compress(Codec::Deflate)),
        (0, ClientMsg::Probe { id: 1 }),
        (
            0,
            ClientMsg::Say(Line {
                to: Audience::All,
                body: Body::Text("hi".into()),
            }),
        ),
        (
            0,
            ClientMsg::Draft(DraftAction::PickHero(HeroId::SHADOW_FIEND)),
        ),
        (1, ClientMsg::Draft(DraftAction::PickHero(HeroId::PUDGE))),
        (0x08, ClientMsg::Draft(DraftAction::SetReady(true))),
        (0x09, ClientMsg::Draft(DraftAction::SetReady(true))),
        (
            0,
            ClientMsg::Camera(CameraTarget {
                position: Vec2::from_ints(7000, 7000),
                height: Fixed::from_int(128),
                distance: Fixed::from_int(1134),
            }),
        ),
        (0, ClientMsg::Match(MatchAction::DebugPause)),
        (1, ClientMsg::Match(MatchAction::DebugPause)),
        (1, ClientMsg::Match(MatchAction::Unpause)),
        (0, ClientMsg::Match(MatchAction::Pause)),
        (0, ClientMsg::Match(MatchAction::Unpause)),
        (0, ClientMsg::Match(MatchAction::Leave)),
    ];
    let control_input: Vec<u8> = control_script
        .iter()
        .flat_map(|(conn, msg)| piece(*conn, msg))
        .collect();
    write_seed("server_session", "seed-chat-pause-leave", &control_input);
}

/// Seeds for `server_orders` that start past pregame, grant Madstone, craft a Tier 1 neutral
/// artifact, and exercise `Order::Use` on `ItemSlot::NEUTRAL` and an invalid slot byte — both
/// with `neutral_items` enabled (`0x12`) and disabled (`0x02`) — plus combat/shop/delay orders.
fn neutral_order_seeds() {
    let unit_order = |order| SlotOrder {
        slot: SlotId::of::<0>(),
        order: RecordedOrder::Unit {
            unit: None,
            order,
            queue: QueueMode::Now,
        },
    };
    let seat_order = |order| SlotOrder {
        slot: SlotId::of::<0>(),
        order: RecordedOrder::Seat(order),
    };
    let cheat_order = |cheat| SlotOrder {
        slot: SlotId::of::<0>(),
        order: RecordedOrder::cheat(None, cheat),
    };
    let frame = |tick, orders: Vec<SlotOrder>| {
        let body = &encode_frame_to_vec(&ReplayRecord::Orders {
            tick: Tick::new(tick),
            orders,
        })
        .expect("encodes")[4..];
        let mut out = u16::try_from(body.len())
            .expect("small")
            .to_le_bytes()
            .to_vec();
        out.extend_from_slice(body);
        out
    };
    let payload: Vec<u8> = [
        frame(
            1,
            vec![
                cheat_order(Cheat::StartGame),
                cheat_order(Cheat::Madstone {
                    amount: dotaoss_proto::CheatMadstone::of::<6>(),
                }),
            ],
        ),
        frame(
            2,
            vec![unit_order(Order::CraftNeutral {
                artifact: dotaoss_proto::ArtifactIndex::of::<0>(),
                enchantment: dotaoss_proto::EnchantmentIndex::of::<0>(),
            })],
        ),
        frame(
            3,
            vec![
                unit_order(Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    target: Target::None,
                }),
                unit_order(Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    target: Target::Unit(EntityId::new(0, 1)),
                }),
                unit_order(Order::Use {
                    slot: ItemSlot::of::<16>(),
                    target: Target::None,
                }),
            ],
        ),
    ]
    .concat();
    for (name, knobs) in [("seed-neutral-on", 0x12_u8), ("seed-neutral-off", 0x02_u8)] {
        let mut bytes = Vec::with_capacity(1 + payload.len());
        bytes.push(knobs);
        bytes.extend_from_slice(&payload);
        write_seed("server_orders", name, &bytes);
    }

    let combat_payload: Vec<u8> = [
        frame(
            1,
            vec![
                unit_order(Order::Learn {
                    slot: AbilitySlot::of::<0>(),
                }),
                unit_order(Order::Buy {
                    item: ItemId::BOOTS,
                }),
                unit_order(Order::Move {
                    target: NavTarget::Pos(Vec2::from_ints(7000, 7000)),
                }),
            ],
        ),
        frame(
            3,
            vec![
                unit_order(Order::Cast {
                    slot: AbilitySlot::of::<0>(),
                    target: Target::None,
                }),
                seat_order(SeatOrder::Glyph),
                seat_order(SeatOrder::Scan {
                    at: MapPos::clamped(Vec2::from_ints(8000, 8000)),
                }),
            ],
        ),
    ]
    .concat();
    let mut combat = Vec::with_capacity(1 + combat_payload.len());
    combat.push(0x04);
    combat.extend_from_slice(&combat_payload);
    write_seed("server_orders", "seed-combat-cheats-off", &combat);

    let delayed_payload: Vec<u8> = [
        frame(
            1,
            vec![
                cheat_order(Cheat::StartGame),
                cheat_order(Cheat::Gold {
                    amount: dotaoss_proto::CheatGold::of::<2000>(),
                }),
                cheat_order(Cheat::Levels { count: 5 }),
            ],
        ),
        frame(
            4,
            vec![
                unit_order(Order::Buy {
                    item: ItemId::BOOTS,
                }),
                unit_order(Order::Swap {
                    from: ItemSlot::of::<0>(),
                    to: ItemSlot::of::<1>(),
                }),
                seat_order(SeatOrder::Buyback),
            ],
        ),
    ]
    .concat();
    let mut delayed = Vec::with_capacity(1 + delayed_payload.len());
    delayed.push(0x4b);
    delayed.extend_from_slice(&delayed_payload);
    write_seed("server_orders", "seed-default-rules-delayed", &delayed);
}

fn profile_seeds() {
    use dotaoss_replay::meta::{MetaHeader, MetaRecord};
    let header = MetaRecord::Header(MetaHeader {
        magic: MetaHeader::MAGIC,
        schema: MetaHeader::SCHEMA,
        wire_fingerprint: 7,
        rules_version: 0,
        match_id: 42,
        map: dotaoss_core::DOTA_ID.0,
        tick_rate: 30,
        pregame_ticks: 0,
        catalogue_items: 0,
        catalogue_digest: 0,
    });
    let head = encode_frame_to_vec(&header).expect("header");
    let profile = encode_frame_to_vec(&MetaRecord::Profiles {
        matchmaker: Some("wss://match.example/control".into()),
        seats: vec![(0, Some(42)), (1, None)],
    })
    .expect("profile");
    for (name, tail) in [
        ("profiles", profile.clone()),
        (
            "profiles_duplicate",
            [profile.clone(), profile.clone()].concat(),
        ),
        ("profiles_broken", [profile.clone(), vec![4, 0]].concat()),
        (
            "profiles_future",
            [
                profile.clone(),
                encode_frame_to_vec(&(200_u32, 17_u64)).expect("future"),
            ]
            .concat(),
        ),
        (
            "profiles_local",
            encode_frame_to_vec(&MetaRecord::Profiles {
                matchmaker: None,
                seats: vec![],
            })
            .expect("local"),
        ),
        (
            "profiles_zero",
            encode_frame_to_vec(&(
                13_u8,
                Some("wss://match.example/control"),
                vec![(0_u8, Some(0_u64))],
            ))
            .expect("zero"),
        ),
        (
            "profiles_private",
            encode_frame_to_vec(&(
                13_u8,
                Some("ws://192.168.1.5:7000"),
                vec![(0_u8, Some(42_u64))],
            ))
            .expect("private"),
        ),
        (
            "profiles_oversize",
            encode_frame_to_vec(&(13_u8, Some("x".repeat(513)), vec![(0_u8, Some(42_u64))]))
                .expect("oversize"),
        ),
    ] {
        write_seed("replay_meta", name, &[vec![0], head.clone(), tail].concat());
    }

    // Mode 1: embedded metadata trailer (exercising `meta_in_replay`).
    let meta_bytes = [head, profile].concat();
    let trailer = dotaoss_replay::trailer::frame(&meta_bytes).expect("trailer");
    let mut mode1 = vec![0x01u8];
    mode1.extend_from_slice(&trailer);
    write_seed("replay_meta", "seed-trailer", &mode1);

    // Mode 2: plain replay records after the target's preamble (exercising `meta_of_replay`).
    let mut mode2 = vec![0x02u8];
    for rec in [
        ReplayRecord::Msg(ServerMsg::MatchStart {
            info: Box::new(compact_match_info()),
        }),
        ReplayRecord::Msg(ServerMsg::SeatIdentity(SeatIdentity {
            slot: SlotId::of::<0>(),
            name: "Alice".into(),
            bot: false,
            version: None,
        })),
        ReplayRecord::Msg(ServerMsg::Spectate(Box::new(FullRecord {
            tick: Tick::new(1),
            view: WorldView {
                tick: Tick::new(1),
                ..WorldView::default()
            },
            events: Vec::new(),
        }))),
        ReplayRecord::Msg(ServerMsg::MatchOver {
            winner: Team::Radiant,
            stats: compact_match_stats(),
        }),
    ] {
        mode2.extend_from_slice(&encode_frame_to_vec(&rec).expect("encode rec"));
    }
    write_seed("replay_meta", "seed-records", &mode2);
}

/// Seat-projected stream seeds for `session_ingest` produced from a real `LocalMatch` so
/// `MatchStart`, fogged snapshots, `SeatIdentity`, `Buyer`, `seated()`, `check()`, and `issue()`
/// are genuinely exercised by both fuzz campaigns and `fuzz_smoke.py`.
fn session_ingest_seeds() {
    use dotaoss_core::{Catalogue, DEMO_ID, rules_for};
    use dotaoss_proto::{
        LobbySlot, Pick, PickPhase, RulePreset, SeatIdentity, ServerMsg, Team, TickMode,
    };
    use dotaoss_world::local::LocalMatch;
    use dotaoss_world::{MatchConfig, OrderDelay};

    let mut rules = rules_for(DEMO_ID, RulePreset::HeroDemo);
    rules.pregame_ticks = Ticks::ZERO;
    let cfg = MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: 1,
        master_key: [9; 32],
        stream: 1,
        picks: vec![
            Pick {
                slot: SlotId::of::<0>(),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId::of::<1>(),
                team: Team::Dire,
                hero: HeroId::PUDGE,
            },
        ],
        map: DEMO_ID,
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: true,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: false,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        rules,
        catalogue: Catalogue::FULL,
    };
    let (mut local, opening) =
        LocalMatch::new(&cfg, &[OrderDelay::NONE, OrderDelay::NONE]).expect("valid local match");
    let mut stream = vec![
        ServerMsg::LobbyState {
            slots: vec![
                LobbySlot {
                    slot: SlotId::of::<0>(),
                    team: Team::Radiant,
                    name: "Alice".into(),
                    role: Some(Role::Player),
                    hero: Some(HeroId::SHADOW_FIEND),
                    ready: true,
                },
                LobbySlot {
                    slot: SlotId::of::<1>(),
                    team: Team::Dire,
                    name: "BotOne".into(),
                    role: Some(Role::Bot),
                    hero: Some(HeroId::PUDGE),
                    ready: true,
                },
            ],
            same_heroes: false,
            pick: Box::new(PickPhase::Waiting),
            heroes: Vec::new(),
        },
        ServerMsg::SeatIdentity(SeatIdentity {
            slot: SlotId::of::<0>(),
            name: "Alice".into(),
            bot: false,
            version: Some("v1".into()),
        }),
    ];
    stream.extend(opening[0].iter().cloned());
    if let Ok(step) = local.step(&[&[], &[]]) {
        stream.extend(step[0].iter().cloned());
    }

    let mut payload = Vec::new();
    for msg in &stream {
        let body = &encode_frame_to_vec(msg).expect("encodes")[4..];
        let len = u16::try_from(body.len()).expect("demo match frame fits u16");
        payload.extend_from_slice(&len.to_le_bytes());
        payload.extend_from_slice(body);
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for dir in [
        root.join("corpus/session_ingest"),
        root.join("seeds/session_ingest"),
    ] {
        std::fs::create_dir_all(&dir).expect("session_ingest seed dir");
        for (name, mode) in [("seed-seat", 0x01_u8), ("seed-spectator", 0x00_u8)] {
            let mut bytes = Vec::with_capacity(1 + payload.len());
            bytes.push(mode);
            bytes.extend_from_slice(&payload);
            std::fs::write(dir.join(name), bytes).expect("write session_ingest seed");
        }
    }
}

fn preamble_decode_seeds() {
    use dotaoss_proto::{REPLAY_PREAMBLE_MAGIC, WIRE_PREAMBLE_MAGIC, encode_preamble};

    let mut wrong = dotaoss_core::BUILD_ID;
    wrong[0] ^= 0xff;
    let cases = [
        (
            "seed-wire-match",
            encode_preamble(WIRE_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).to_vec(),
        ),
        (
            "seed-wire-mismatch",
            encode_preamble(WIRE_PREAMBLE_MAGIC, wrong).to_vec(),
        ),
        (
            "seed-replay-match",
            encode_preamble(REPLAY_PREAMBLE_MAGIC, dotaoss_core::BUILD_ID).to_vec(),
        ),
        ("seed-bad-magic", b"NOTDOTAO".repeat(5)),
    ];
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for dir in [
        root.join("corpus/preamble_decode"),
        root.join("seeds/preamble_decode"),
    ] {
        std::fs::create_dir_all(&dir).expect("preamble_decode seed dir");
        for (name, bytes) in &cases {
            std::fs::write(dir.join(name), bytes).expect("write preamble_decode seed");
        }
    }
}

fn wire_tcp_server_seeds() {
    // Header: [rate_raw, idle_secs]; ops: op % 10.
    // 0: Connect(slot, ip), 1: SendRaw(slot, u16 len, bytes), 2: Preamble(slot, flags),
    // 3: ClientFrame(slot, kind, u16 extra_len, extra), 4: Credit(slot, u16),
    // 5: Advance(u16 ms), 6: Adopt(auto_mode), 7: ServerAct(idx, act), 8: HalfClose(slot), 9: Drop(slot).
    let happy = vec![
        64, 3, // header: rate=64, idle=3s
        0, 0, 0, // Connect slot 0, ip 0
        2, 0, 0, // Valid full preamble on slot 0
        6, 1, // Adopt & auto-seat on Hello
        3, 0, 0, 0, 0, // Send Hello(Player)
        6, 1, // Process Hello -> seat & send Welcome
        4, 0, 0, 4, // Client drains 1024 B
        3, 0, 4, 0, 0, // Send Compress(Deflate)
        3, 0, 3, 0, 0, // Send Probe
        3, 0, 5, 0, 0, // Send Order
        6, 1, // Process messages
        7, 0, 0, // Server sends Ping
        4, 0, 0, 4, // Drain server bytes
        8, 0, // Half-close write
        5, 200, 0, // Advance 200ms
        6, 1, // Drain disconnect
    ];
    write_seed("wire_tcp_server", "seed-happy-greet-seat", &happy);

    let first_byte_timeout = vec![
        32, 0, // header
        0, 0, 0, // Connect silent peer 0
        0, 1, 3, // Connect silent IPv6 peer 1
        5, 0xE8, 0x03, // Advance 1000ms
        5, 0xD0, 0x07, // Advance 2000ms (> 2s first-byte deadline)
        6, 0, // Drain events
    ];
    write_seed(
        "wire_tcp_server",
        "seed-first-byte-timeout",
        &first_byte_timeout,
    );

    let bad_preamble = vec![
        32, 0, // header
        0, 0, 1, // Connect peer 0
        2, 0, 1, // Mismatched build_id preamble (flags & 1 != 0)
        6, 0, // Adopt & observe Breach::BuildMismatch
        4, 0, 0, 2, // Drain
    ];
    write_seed(
        "wire_tcp_server",
        "seed-bad-preamble-mismatch",
        &bad_preamble,
    );

    let oversized_and_junk = vec![
        32, 0, // header
        0, 0, 0, // Peer 0
        2, 0, 0, // Valid preamble
        6, 0, // Adopt
        3, 0, 7, 0, 0, // Oversized frame prefix
        6, 0, // Observe Breach::Oversized
        0, 1, 2, // Peer 1 (mapped IPv4)
        2, 1, 0, // Valid preamble
        6, 0, // Adopt
        3, 1, 8, 6, 0, 0xff, 0xfe, 0xfd, 0xfc, 0xfb, 0xfa, // Undecodable payload
        6, 0, // Observe Breach::Undecodable
    ];
    write_seed(
        "wire_tcp_server",
        "seed-oversized-and-junk",
        &oversized_and_junk,
    );

    let mut burst = vec![16, 2];
    for slot in 0..8u8 {
        burst.extend_from_slice(&[0, slot, slot]); // Connect
        burst.extend_from_slice(&[2, slot, 40]); // Split preamble at byte 20
    }
    burst.extend_from_slice(&[6, 0, 7, 0, 4, 7, 1, 5, 5, 0xE8, 0x03, 6, 0]);
    write_seed("wire_tcp_server", "seed-source-burst", &burst);
}

fn wire_ws_server_seeds() {
    // Header: [rate_raw, idle_secs]; ops: the low seven bits % 10, the top bit a flag.
    // 0: Connect(slot, ip), 1: ValidUpgrade(slot, split), 2: Raw(slot, u16 len, bytes),
    // 3: WsFrame(slot, hdr, kind, u16 extra_len, extra), 4: ControlFlood(slot, count; flagged Ping),
    // 5: Credit(slot, u16), 6: Advance(u16 ms), 7: ServerStep(auto_mode), 8: ServerAct, 9: Close/Drop.
    let happy = vec![
        64, 3, // header
        0, 0, 0, // Connect slot 0
        1, 0, 32, // Split valid HTTP upgrade at byte 32 (even -> sends both halves)
        5, 0, 0, 4, // Drain HTTP 101 Switching Protocols
        7, 1, // Adopt pending WS stream
        3, 0, 0x82, 0, 0, 0, // Masked FIN Binary: valid 40-byte preamble
        3, 0, 0x82, 2, 0, 0, // Masked FIN Binary: Hello(Player)
        7, 1, // Greet/seat + send Welcome
        5, 0, 0, 4, // Drain server WS frames
        3, 0, 0x82, 6, 0, 0, // Compress(Deflate)
        3, 0, 0x82, 5, 0, 0, // Probe
        3, 0, 0x82, 4, 0, 0, // Pong
        7, 1, // Process messages
        8, 0, 0, // Server Ping
        5, 0, 0, 4, // Drain
    ];
    write_seed("wire_ws_server", "seed-ws-happy-upgrade-hello", &happy);

    let mut control_flood = vec![
        64, 0, // header
        0, 0, 1, // Connect slot 0
        1, 0, 255, // Complete HTTP upgrade
        5, 0, 0, 4, // Drain HTTP 101
        7, 0, // Adopt
        3, 0, 0x82, 0, 0, 0, // Valid preamble
    ];
    // Masked WS Ping control frames: more than two seconds' worth at 128 each.
    control_flood.extend_from_slice(&[0x80 | 4, 0, 200, 0x80 | 4, 0, 200]);
    control_flood.extend_from_slice(&[7, 0]); // Observe Breach::Flood
    write_seed("wire_ws_server", "seed-ws-control-flood", &control_flood);

    let oversized = vec![
        64, 0, // header
        0, 0, 2, // Connect slot 0
        1, 0, 255, // Valid upgrade
        5, 0, 0, 4, // Drain 101
        7, 0, // Adopt
        3, 0, 0x82, 0, 0, 0, // Valid preamble
        3, 0, 0x82, 7, 0, 0, // Binary frame > MAX_CLIENT_MESSAGE (1029 B)
        7, 0, // Observe Breach::Oversized
    ];
    write_seed("wire_ws_server", "seed-ws-oversized-binary", &oversized);

    let bad_upgrade = vec![
        32, 0, // header
        0, 0, 3, // Peer 0
        2, 0, 12, 0, b'G', b'E', b'T', b' ', b'/', b' ', b'B', b'A', b'D', b'\r', b'\n', b'\r', 0,
        1, 4, // Peer 1 (stalled partial upgrade)
        1, 1, 15, // Odd split -> sends only first 15 bytes
        6, 0x10, 0x27, // Advance 10_000ms (HANDSHAKE_DEADLINE)
        7, 0,
    ];
    write_seed(
        "wire_ws_server",
        "seed-ws-fragmented-bad-upgrade",
        &bad_upgrade,
    );

    let wrong_build = vec![
        32, 0, // header
        0, 0, 5, // Connect slot 0
        1, 0, 255, // Valid upgrade
        5, 0, 0, 4, // Drain 101
        7, 0, // Adopt
        3, 0, 0x82, 1, 0, 0, // Wrong-build 40-byte preamble
        7, 0, // Observe Breach::BuildMismatch
    ];
    write_seed(
        "wire_ws_server",
        "seed-ws-wrong-build-preamble",
        &wrong_build,
    );
}

fn wire_outbox_seeds() {
    // The first byte: bit 0 for full records, else one side's. Then ops, the low seven bits % 11
    // with the top bit as a flag: 0 frame (kind: 0 a counted one, 5 a large one), 1 lobby,
    // 2 chat (length), 3 answer to a probe (u16 id), 4 compress, 5 tick (events; flagged with an
    // observation), 6 pause update, 7 ticks in a row (u16; flagged counted frames), 8 drain,
    // 9 write (u16 ms), 10 close (flagged abort).
    const OBSERVED_TICK: u8 = 0x80 | 5;
    const ABORT: u8 = 0x80 | 10;
    const LARGE_FRAME: [u8; 2] = [0, 5];
    /// As many large frames as the byte budgets of the channel and of the queue hold.
    const BUDGET: usize = 20;
    /// As many entries as either holds.
    const ENTRIES: u16 = 1024;
    let in_a_row = |op: u8, count: u16| [op, count.to_le_bytes()[0], count.to_le_bytes()[1]];
    let ticks = |count| in_a_row(7, count);
    let frames = |count| in_a_row(0x80 | 7, count);
    // The first tick, and the last one with the most it may take the place of.
    let far_behind = u16::try_from(dotaoss_proto::MAX_SKIPPED_TICKS).expect("fits") + 2;

    let seeds: [(&str, Vec<u8>); 12] = [
        (
            "seed-ticks-replaced-compressed",
            [
                &[
                    0,
                    4,
                    1,
                    1,
                    5,
                    3,
                    6,
                    5,
                    4,
                    OBSERVED_TICK,
                    2,
                    2,
                    12,
                    3,
                    7,
                    0,
                    8,
                    5,
                    5,
                ][..],
                &[9, 50, 0, 9, 50, 0, 9, 50, 0],
            ]
            .concat(),
        ),
        (
            "seed-pause-updates-full-records",
            vec![1, 5, 2, 6, 6, 8, 5, 3, 5, 4, 2, 8, 9, 250, 10, 10],
        ),
        (
            "seed-queue-past-its-bytes",
            [
                &[0, 5, 3][..],
                &LARGE_FRAME.repeat(BUDGET / 2),
                &[8],
                &LARGE_FRAME.repeat(BUDGET / 2 + 1),
                &[8],
            ]
            .concat(),
        ),
        (
            "seed-queue-past-its-entries",
            [&[0][..], &frames(ENTRIES), &[8], &frames(1), &[8]].concat(),
        ),
        (
            "seed-channel-past-its-bytes",
            [&[0, 5, 3][..], &LARGE_FRAME.repeat(BUDGET + 1)].concat(),
        ),
        (
            "seed-channel-past-its-entries",
            [&[0][..], &frames(ENTRIES + 1)].concat(),
        ),
        (
            "seed-close-past-a-full-channel",
            [&[0][..], &frames(ENTRIES), &[10, 5, 2, 0, 0]].concat(),
        ),
        (
            "seed-tick-without-observation",
            [
                &[0, 5, 3][..],
                &LARGE_FRAME.repeat(BUDGET / 2),
                &[8],
                &LARGE_FRAME.repeat(BUDGET / 2),
                &[8, OBSERVED_TICK, 2, 8, 9, 10, 0],
            ]
            .concat(),
        ),
        (
            "seed-as-far-behind-as-may-be",
            [&[0][..], &ticks(far_behind), &[8, 9, 10, 0]].concat(),
        ),
        (
            "seed-too-far-behind",
            [&[1][..], &ticks(far_behind + 1), &[8, 9, 10, 0]].concat(),
        ),
        ("seed-close-and-push", vec![0, 5, 2, 0, 0, 10, 5, 2]),
        ("seed-abort-and-push", vec![0, 5, 2, 8, 0, 0, ABORT, 5, 2]),
    ];
    for (name, seed) in seeds {
        write_seed("wire_outbox", name, &seed);
    }
}

fn wire_client_socket_seeds() {
    use dotaoss_wire::MonoTime;
    use dotaoss_wire::server::{Linger, Outbox, OutboxDriver, OutboxPoll, Parting};

    let welcome = ServerMsg::Welcome {
        player_id: PlayerId(1),
        slot: Some(SlotId::of::<0>()),
        tick_rate: 30,
        mode: TickMode::Lockstep,
        rejoin: SeatKey([5; 32]),
    };
    let tick = ServerMsg::Spectate(Box::new(FullRecord {
        tick: Tick::new(1),
        view: WorldView {
            tick: Tick::new(1),
            ..WorldView::default()
        },
        events: vec![EventKind::BoughtBack {
            slot: SlotId::of::<0>(),
        }],
    }));

    // Seed 1: Mode 0 (sync TcpTestClient) with valid preamble + valid frames.
    let mut sync_valid = vec![0x00, 0x03, 17]; // mode=0, flags=valid_preamble|periodic_drain, chunk_seed=17
    for msg in [&welcome, &ServerMsg::Ping, &tick, &compact_lobby_state()] {
        sync_valid.extend_from_slice(&encode_frame_to_vec(msg).expect("encode"));
    }
    write_seed("wire_client_socket", "seed-sync-valid-stream", &sync_valid);

    // Seed 2: Mode 0 with real server deflate-compressed frames via Outbox + OutboxDriver.
    let (outbox, mut reader, _sent) = Outbox::pair(&Linger::SERVED);
    outbox.compress();
    outbox.push(encode_frame_to_vec(&welcome).expect("welcome"));
    outbox.push(encode_frame_to_vec(&tick).expect("tick"));
    outbox.close(Parting::MatchOver);
    let mut driver = OutboxDriver::new(MonoTime::ZERO);
    let mut compressed_bytes = Vec::new();
    while let OutboxPoll::Bytes(chunk) = driver.poll(&mut reader, MonoTime::ZERO) {
        compressed_bytes.extend_from_slice(&chunk);
    }
    let mut sync_compressed = vec![0x00, 0x01, 23];
    sync_compressed.extend_from_slice(&compressed_bytes);
    write_seed(
        "wire_client_socket",
        "seed-sync-compressed-stream",
        &sync_compressed,
    );

    // Seed 3: Mode 0 with corrupt preamble + Interrupted injection (chunk_seed & 0x80).
    let mut sync_bad = vec![0x00, 0x00, 0x87];
    sync_bad.extend_from_slice(b"NOT_A_VALID_PREAMBLE_BYTES_HERE");
    write_seed(
        "wire_client_socket",
        "seed-sync-bad-magic-and-truncated",
        &sync_bad,
    );

    // Seed 4: Mode 1 (AsyncLink::from_stream) with ping storm + compressed + tick.
    let mut async_pings = vec![0x01, 0x01, 11];
    for _ in 0..5 {
        async_pings.extend_from_slice(&encode_frame_to_vec(&ServerMsg::Ping).expect("ping"));
    }
    async_pings.extend_from_slice(&compressed_bytes);
    write_seed(
        "wire_client_socket",
        "seed-async-ping-storm-and-ticks",
        &async_pings,
    );

    // Seed 5: Mode 2 (AsyncLink::greet) receiving Ping + Welcome.
    let mut async_greet = vec![0x02, 0x01, 9];
    async_greet.extend_from_slice(&encode_frame_to_vec(&ServerMsg::Ping).expect("ping"));
    async_greet.extend_from_slice(&encode_frame_to_vec(&welcome).expect("welcome"));
    write_seed(
        "wire_client_socket",
        "seed-async-greet-welcome",
        &async_greet,
    );

    // Seed 6: Mode 1 with write backpressure + stall timeout before EOF.
    let mut async_stall = vec![0x01, 0x0D, 5]; // valid_preamble | stall_before_eof | no_drain
    async_stall.extend_from_slice(&encode_frame_to_vec(&ServerMsg::Ping).expect("ping"));
    write_seed(
        "wire_client_socket",
        "seed-async-backpressure-timeout",
        &async_stall,
    );
}

fn wire_admission_seeds() {
    // Mode 0: Places across IPv4, mapped IPv4, IPv6 /64, IPv6 /48.
    let mut places = vec![0u8];
    for i in 0..48u8 {
        places.extend_from_slice(&[0, i]); // try_take(sample_ip(i))
    }
    for i in 0..16u8 {
        places.extend_from_slice(&[1, i]); // release
    }
    write_seed("wire_admission", "seed-places-ipv4-ipv6-bounds", &places);

    // Mode 1: HandshakeTable::for_ws filling 64 slots + busiest-source eviction.
    let mut hs_ws = vec![1u8];
    for i in 0..80u8 {
        hs_ws.extend_from_slice(&[1, i]); // reserve
    }
    for i in 0..20u8 {
        hs_ws.extend_from_slice(&[0, i]); // release
    }
    write_seed("wire_admission", "seed-handshake-ws-eviction", &hs_ws);

    // Mode 2: HandshakeTable::for_tcp filling 64 slots + eviction.
    let mut hs_tcp = vec![2u8];
    for i in 0..80u8 {
        hs_tcp.extend_from_slice(&[1, i.wrapping_mul(3)]);
    }
    for i in 0..16u8 {
        hs_tcp.extend_from_slice(&[0, i]);
    }
    write_seed("wire_admission", "seed-handshake-tcp-eviction", &hs_tcp);

    // Mode 3: InboundBudget handshake -> greet -> seat -> per-peer backlog -> permit drops.
    let mut inbound = vec![3u8];
    inbound.extend_from_slice(&[0, 0, 2, 0]); // peer 0 Hello, then Greet
    for _ in 0..66 {
        inbound.extend_from_slice(&[0, 0]); // exceed 64 per-peer backlog -> InputBacklog
    }
    inbound.extend_from_slice(&[0, 1, 3, 1, 0, 1, 0, 1, 5, 0, 6, 0, 8, 4, 1, 0, 1]);
    write_seed("wire_admission", "seed-inbound-budget-shares", &inbound);

    // Mode 4: Allowance burst exhaustion, monotonic + non-monotonic timestamps, tick credits.
    let mut allowance = vec![
        4u8, // mode 4
        20, 0, // per_sec = 20
        0, 0, 0, 0, // start_ns = 0
        0, 0, 0, 0, // initial sent = 0
    ];
    for _ in 0..45 {
        allowance.push(3); // take at constant time (exhausts 2s burst of 40)
    }
    allowance.extend_from_slice(&[
        0, 100, 0, // advance 100ms
        2, 5, // credit 5 ticks
        0x81, 10, 0, // extreme near-u64::MAX timestamp
        1, 50, 0, // backwards timestamp
    ]);
    write_seed(
        "wire_admission",
        "seed-allowance-burst-and-ticks",
        &allowance,
    );
}

/// A small world in which three bodies walk and something happens now and then.
fn stream_state(tick: u32) -> Arc<stream_world::World> {
    let walk = tick.cast_signed();
    let bodies = (1..4).map(|nth| stream_world::Body {
        x: walk * nth,
        y: 100 - walk,
        health: 500 - walk / 4,
    });
    Arc::new(stream_world::World {
        tick,
        bodies: bodies.collect(),
        countdown: 0,
        events: (tick % 5 == 0).then_some(tick).into_iter().collect(),
        blob: vec![7; 64],
    })
}

/// What a publisher tells of its first ticks, as the input of `stream_subscriber`: each frame after the time that goes by.
fn stream_seeds() {
    for packed in [false, true] {
        let config = PublisherConfig {
            packed,
            ..PublisherConfig::default()
        };
        let suffix = if packed { "-packed" } else { "" };
        let mut publisher = Publisher::new(stream_world::WorldCodec, 0, NonZeroU32::MIN, config);
        let mut session = Vec::new();
        let mut hear = |bytes: &[u8]| {
            session.extend(u16_frame(&[&[3], bytes].concat()));
        };
        for tick in 1..40 {
            let mut state = stream_state(tick);
            if tick == 20 {
                Arc::make_mut(&mut state).blob = vec![9; 700];
            }
            let told = publisher.publish(tick, state).expect("it is told");
            if tick == 3 {
                let pair = publisher
                    .catch_up(0, 0)
                    .expect("an answer")
                    .expect("a state");
                write_seed("stream_frames", &format!("seed-pair{suffix}"), &pair);
                hear(&pair);
            }
            // Ticks 10 to 13 are lost, and asked for.
            if tick == 14 {
                let lost = publisher.catch_up(1, 9).expect("an answer").expect("steps");
                write_seed("stream_frames", &format!("seed-bundle{suffix}"), &lost);
                hear(&lost);
            }
            let (Some(plain), Some(repeated)) = (told.plain, told.repeated) else {
                continue;
            };
            if tick == 20 {
                write_seed(
                    "stream_frames",
                    &format!("seed-step{suffix}"),
                    plain.bytes(),
                );
            }
            if !(10..14).contains(&tick) {
                let packet = if tick > 30 { repeated } else { plain };
                hear(packet.bytes());
            }
        }
        write_seed(
            "stream_subscriber",
            &format!("seed-session{suffix}"),
            &session,
        );
    }
    for (name, frame) in [
        ("seed-hint", ControlFrame::LossHint { ticks: 300 }),
        (
            "seed-question",
            ControlFrame::CatchUp {
                stream: 1,
                incarnation: 2,
                have: 300,
            },
        ),
    ] {
        let mut bytes = Vec::new();
        frame.encode(&mut bytes);
        write_seed("stream_frames", name, &bytes);
    }
}

fn stream_log_writer(chunk_ticks: u32) -> LogWriter<stream_world::WorldCodec, Vec<u8>> {
    let config = LogConfig {
        chunk_ticks,
        trailer_reserve: 100,
        ..LogConfig::default()
    };
    LogWriter::new(stream_world::WorldCodec, Vec::new(), b"seed", config).expect("there is room")
}

/// A log without its index, as it is when its writer is stopped, and where its chunks start.
fn stream_log_unfinished(log: &[u8]) -> (Vec<u8>, Vec<usize>) {
    let codec = stream_world::WorldCodec;
    let reader = LogReader::open(codec, Cursor::new(log), FrameLimits::default());
    let reader = reader.expect("a good log");
    let chunks = reader.chunks();
    let end = chunks
        .last()
        .map_or(0, |last| last.offset + u64::from(last.bytes));
    let starts = chunks.iter().map(|chunk| chunk.offset as usize);
    (log[..end as usize].to_vec(), starts.collect())
}

/// Logs as the input of `stream_log`: the tick to seek stands in front.
fn stream_log_seeds() {
    let seed = |name: &str, tick: u16, log: &[u8]| {
        write_seed("stream_log", name, &[&tick.to_le_bytes()[..], log].concat());
    };
    let mut writer = stream_log_writer(50);
    for tick in 0..120 {
        if tick % 40 == 30 {
            let _ = writer.sideband(tick, 1, b"aside").expect("it is written");
        }
        let _ = writer
            .push(tick, stream_state(tick))
            .expect("it is written");
    }
    let trailer = Trailer {
        tag: *b"seed.end",
        bytes: b"trailer".to_vec(),
    };
    let log = writer.finish(Some(&trailer)).expect("it ends").output;
    seed("seed-whole", 70, &log);
    seed("seed-cut", 70, &log[..log.len() * 2 / 3]);
    let (mut damaged, starts) = stream_log_unfinished(&log);
    damaged[starts[1]] ^= 1;
    seed("seed-damaged", 70, &damaged);

    // Two chunks, each good in itself, of which the second one starts before the first one ends.
    let single = |ticks: std::ops::Range<u32>| {
        let mut writer = stream_log_writer(u32::MAX);
        for tick in ticks {
            let state = stream_world::World {
                tick,
                events: vec![tick],
                ..stream_world::World::default()
            };
            let _ = writer.push(tick, Arc::new(state)).expect("it is written");
        }
        stream_log_unfinished(&writer.finish(None).expect("it ends").output)
    };
    let (mut overlapping, _) = single(0..40);
    let (second, starts) = single(20..30);
    overlapping.extend_from_slice(&second[starts[0]..]);
    seed("seed-overlapping", 25, &overlapping);

    let mut aside = stream_log_writer(50);
    for tick in 0..8 {
        let _ = aside.sideband(tick, 1, b"aside").expect("it is written");
    }
    seed(
        "seed-aside",
        3,
        &aside.finish(None).expect("it ends").output,
    );
}

fn stream_page_request_seeds() {
    use dotaoss_delta_stream::quic::h3::{
        FRAME_HEADERS, encode_close_capsule, encode_server_settings_stream, write_quic_varint,
    };

    let mut plain_headers = vec![0, 0, 0xc0 | 15, 0xc0 | 23, 0x50, 9];
    plain_headers.extend_from_slice(b"127.0.0.1");
    plain_headers.push(0x51);
    plain_headers.push(8);
    plain_headers.extend_from_slice(b"/dotaoss");
    plain_headers.extend_from_slice(&[0x27, 2]);
    plain_headers.extend_from_slice(b":protocol");
    plain_headers.push(12);
    plain_headers.extend_from_slice(b"webtransport");
    plain_headers.extend_from_slice(&[0x26]);
    plain_headers.extend_from_slice(b"origin");
    plain_headers.push(21);
    plain_headers.extend_from_slice(b"http://127.0.0.1:8080");

    let mut framed = Vec::new();
    write_quic_varint(&mut framed, FRAME_HEADERS);
    write_quic_varint(&mut framed, plain_headers.len() as u64);
    framed.extend_from_slice(&plain_headers);

    let mut with_leading = Vec::new();
    write_quic_varint(&mut with_leading, 0x21);
    write_quic_varint(&mut with_leading, 2);
    with_leading.extend_from_slice(b"hi");
    with_leading.extend_from_slice(&framed);

    // Request using RFC 7541 Huffman-encoded authority ("www.example.com").
    let mut huffman_headers = vec![0, 0, 0xc0 | 15, 0xc0 | 23, 0x50, 0x80 | 12];
    huffman_headers.extend_from_slice(&[
        0xf1, 0xe3, 0xc2, 0xe5, 0xf2, 0x3a, 0x6b, 0xa0, 0xab, 0x90, 0xf4, 0xff,
    ]);
    huffman_headers.push(0xc0 | 1);
    huffman_headers.extend_from_slice(&[0x27, 2]);
    huffman_headers.extend_from_slice(b":protocol");
    huffman_headers.push(12);
    huffman_headers.extend_from_slice(b"webtransport");

    let mut framed_huffman = Vec::new();
    write_quic_varint(&mut framed_huffman, FRAME_HEADERS);
    write_quic_varint(&mut framed_huffman, huffman_headers.len() as u64);
    framed_huffman.extend_from_slice(&huffman_headers);

    write_seed("stream_page_request", "seed-headers-raw", &plain_headers);
    write_seed("stream_page_request", "seed-framed-connect", &framed);
    write_seed(
        "stream_page_request",
        "seed-leading-unknown-frame",
        &with_leading,
    );
    write_seed("stream_page_request", "seed-huffman", &framed_huffman);
    write_seed(
        "stream_page_request",
        "seed-settings",
        &encode_server_settings_stream(),
    );
    write_seed(
        "stream_page_request",
        "seed-close-capsule",
        &encode_close_capsule(7, b"the match is over"),
    );
    write_seed(
        "stream_page_request",
        "seed-origin",
        b"http://127.0.0.1:8080",
    );
}
