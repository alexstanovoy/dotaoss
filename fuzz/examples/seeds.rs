//! Writes deterministic, compact seed inputs for all 8 fuzz targets under both `fuzz/corpus/`
//! and `fuzz/seeds/`:
//! `cargo run --manifest-path fuzz/Cargo.toml --example seeds`.

use std::path::Path;

use dotaoss_proto::{
    AbilitySlot, AttackTarget, Audience, Body, CameraTarget, Cheat, ClientMsg, Codec, DraftAction,
    EntityId, EventKind, Fixed, FullRecord, HeroId, ItemId, ItemSlot, Line, LobbySlot, MapPos,
    MatchAction, MatchInfo, MatchReport, MatchStats, NavTarget, Order, Pick, PickPhase, PlayerId,
    QueueMode, RecordedOrder, RejectReason, ReplayRecord, Role, RulePreset, SeatIdentity, SeatKey,
    SeatOrder, ServerMsg, ShopEntry, SideRecord, SkippedTick, SlotId, SlotOrder, Target, Team,
    Tick, TickMode, Ticks, Vec2, WorldView, encode_frame_to_vec, encode_match_report,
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
        trees: vec![Vec2::from_ints(1000, 1000), Vec2::from_ints(1200, 1000)],
        terrain_cells: 4,
        terrain_rle: vec![(16, 0x80)],
        opaque_cells: Vec::new(),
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
        shop: vec![ShopEntry {
            id: ItemId::BOOTS,
            cost: 500,
            components: Vec::new(),
            alternatives: Vec::new(),
            secret_shop: false,
        }],
        fountains: [Vec2::from_ints(500, 500), Vec2::from_ints(3500, 3500)],
        cheats: true,
        catalogue: dotaoss_core::Catalogue::FULL.items(),
        secret_shops: Vec::new(),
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
        schema: 1,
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
