//! Writes seed inputs for `server_session`, whose pieces are client messages:
//! `cargo run --manifest-path fuzz/Cargo.toml --example seeds`.

use std::path::Path;

use dotaoss_proto::{
    Cheat, ClientMsg, EntityId, Fixed, HeroId, ItemSlot, Order, ReplayRecord, Role, SeatKey,
    SlotId, SlotOrder, Target, Vec2, encode_frame_to_vec,
};

/// One piece: the connection, then the message's payload.
fn piece(conn: u8, msg: &ClientMsg) -> Vec<u8> {
    let body = &encode_frame_to_vec(msg).expect("encodes")[4..];
    let mut out = u16::try_from(body.len() + 1)
        .expect("small")
        .to_le_bytes()
        .to_vec();
    out.push(conn);
    out.extend_from_slice(body);
    out
}

fn order(seq: u32, order: Order) -> ClientMsg {
    ClientMsg::Order {
        seq,
        unit: None,
        order,
        seen: Some(seq),
        // Every other order queued, so the corpus reaches the queues.
        queue: seq % 2 == 0,
    }
}

fn main() {
    profile_seeds();
    neutral_order_seeds();
    session_ingest_seeds();
    preamble_decode_seeds();
    let at = |x: i32, y: i32| {
        Target::Pos(Vec2 {
            x: Fixed { raw: x << 16 },
            y: Fixed { raw: y << 16 },
        })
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
            ClientMsg::PickHero {
                hero: HeroId::SHADOW_FIEND,
            },
        ),
        (
            1,
            ClientMsg::PickHero {
                hero: HeroId::PUDGE,
            },
        ),
        // Hold the remaining input until the host starts the match, so
        // even an immediately drained seed reaches the order path.
        (0x08, ClientMsg::SetReady(true)),
        (0x09, ClientMsg::SetReady(true)),
        (
            2,
            ClientMsg::ViewAs {
                seat: Some(SlotId(1)),
            },
        ),
        (
            0,
            order(
                1,
                Order::Move {
                    target: at(8000, 8000),
                },
            ),
        ),
        (
            1,
            order(
                1,
                Order::Attack {
                    target: at(100, 100),
                },
            ),
        ),
        // The neutral slot: start past pregame so Tier 1 unlocks, grant Madstone, craft,
        // use the equipped neutral artifact, and send an invalid slot byte past the bag.
        (
            0,
            order(
                2,
                Order::Cheat {
                    cheat: Cheat::StartGame,
                },
            ),
        ),
        (
            0,
            order(
                3,
                Order::Cheat {
                    cheat: Cheat::Madstone { amount: 6 },
                },
            ),
        ),
        (
            0,
            order(
                4,
                Order::CraftNeutral {
                    artifact: 0,
                    enchantment: 0,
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
        (
            0,
            order(
                6,
                Order::Use {
                    slot: ItemSlot(200),
                    target: Target::None,
                },
            ),
        ),
        (0, ClientMsg::Ack { tick: 3 }),
        (
            1,
            order(
                2,
                Order::Attack {
                    target: Target::Unit(EntityId {
                        idx: 1,
                        generation: 1,
                    }),
                },
            ),
        ),
        (0, ClientMsg::Pong),
    ];
    let input: Vec<u8> = script
        .iter()
        .flat_map(|(conn, msg)| piece(*conn, msg))
        .collect();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/server_session");
    std::fs::create_dir_all(&dir).expect("corpus");
    std::fs::write(dir.join("seed-match"), &input).expect("seed");
    std::fs::write(dir.join("seed-truncated"), &input[..input.len() / 2]).expect("seed");
    let lobby: Vec<u8> = script
        .iter()
        .take_while(|(_, msg)| !matches!(msg, ClientMsg::SetReady(_)))
        .flat_map(|(conn, msg)| piece(*conn, msg))
        .collect();
    std::fs::write(dir.join("seed-lobby"), lobby).expect("seed");
}

/// Seeds for `server_orders` that start past pregame, grant Madstone, craft a Tier 1 neutral
/// artifact, and exercise `Order::Use` on `ItemSlot::NEUTRAL` and an invalid slot byte — both
/// with `neutral_items` enabled (`0x12`) and disabled (`0x02`).
fn neutral_order_seeds() {
    let slot_order = |order| SlotOrder {
        slot: SlotId(0),
        unit: None,
        order,
        queue: false,
    };
    let frame = |tick, orders: Vec<SlotOrder>| {
        let body =
            &encode_frame_to_vec(&ReplayRecord::Orders { tick, orders }).expect("encodes")[4..];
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
                slot_order(Order::Cheat {
                    cheat: Cheat::StartGame,
                }),
                slot_order(Order::Cheat {
                    cheat: Cheat::Madstone { amount: 6 },
                }),
            ],
        ),
        frame(
            2,
            vec![slot_order(Order::CraftNeutral {
                artifact: 0,
                enchantment: 0,
            })],
        ),
        frame(
            3,
            vec![
                slot_order(Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    target: Target::None,
                }),
                slot_order(Order::Use {
                    slot: ItemSlot::NEUTRAL,
                    target: Target::Unit(EntityId {
                        idx: 0,
                        generation: 1,
                    }),
                }),
                slot_order(Order::Use {
                    slot: ItemSlot(200),
                    target: Target::None,
                }),
            ],
        ),
    ]
    .concat();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/server_orders");
    std::fs::create_dir_all(&dir).expect("corpus");
    for (name, knobs) in [("seed-neutral-on", 0x12_u8), ("seed-neutral-off", 0x02_u8)] {
        let mut bytes = Vec::with_capacity(1 + payload.len());
        bytes.push(knobs);
        bytes.extend_from_slice(&payload);
        std::fs::write(dir.join(name), &bytes).expect("seed");
    }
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
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus/replay_meta");
    std::fs::create_dir_all(&dir).expect("corpus");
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
                profile,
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
        std::fs::write(dir.join(name), [vec![0], head.clone(), tail].concat()).expect("seed");
    }
}

/// Seat-projected stream seeds for `session_ingest` produced from a real `LocalMatch` so
/// `MatchStart`, fogged snapshots, `SeatIdentity`, `Buyer`, `seated()`, `check()`, and `issue()`
/// are genuinely exercised by both fuzz campaigns and `fuzz_smoke.py`.
fn session_ingest_seeds() {
    use dotaoss_core::{Catalogue, DEMO_ID, rules_for};
    use dotaoss_proto::{
        LobbySlot, Pick, PickPhase, RulePreset, SeatIdentity, ServerMsg, Team, TickMode,
    };
    use dotaoss_server::game::{MatchConfig, OrderDelay};
    use dotaoss_server::local::LocalMatch;

    let mut rules = rules_for(DEMO_ID, RulePreset::HeroDemo);
    rules.pregame_ticks = 0;
    let cfg = MatchConfig {
        starting_gold_lost: Vec::new(),
        economy_events: Vec::new(),
        match_id: 1,
        master_key: [9; 32],
        stream: 1,
        picks: vec![
            Pick {
                slot: SlotId(0),
                team: Team::Radiant,
                hero: HeroId::SHADOW_FIEND,
            },
            Pick {
                slot: SlotId(1),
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
                    slot: SlotId(0),
                    team: Team::Radiant,
                    name: "Alice".into(),
                    role: Some(Role::Player),
                    hero: Some(HeroId::SHADOW_FIEND),
                    ready: true,
                },
                LobbySlot {
                    slot: SlotId(1),
                    team: Team::Dire,
                    name: "BotOne".into(),
                    role: Some(Role::Bot),
                    hero: Some(HeroId::PUDGE),
                    ready: true,
                },
            ],
            same_heroes: false,
            pick: PickPhase::Waiting,
            heroes: Vec::new(),
        },
        ServerMsg::SeatIdentity(SeatIdentity {
            slot: SlotId(0),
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
