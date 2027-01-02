//! Several orders and lines from one seat in one turn: server bounds, ordering, and shared views.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

mod support;

use dotaoss_bot_sdk::{BotSession, Commands};
use dotaoss_client_sdk::{AckPolicy, IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_gym::{
    Access, End, Game, GymError, LocalMessage, MAX_LINES_PER_TICK, MAX_ORDERS_PER_TICK, Match,
    MatchSpec, Player, Privileged, Start,
};
use dotaoss_proto::{
    AbilitySlot, Audience, Body, Cheat, HeroId, ItemId, ItemSlot, LEN_PREFIX, Line, MapId,
    NavTarget, Order, OutgoingOrder, Pick, Ping, PingAt, PingKind, RejectReason, ServerMsg, SlotId,
    Target, Team, TickMode, Vec2, decode_payload, encode_frame_to_vec,
};
use dotaoss_world::LocalMatchKits as _;
use dotaoss_world::local::LocalMatch;
use dotaoss_world::{MatchConfig, OrderDelay};

use support::{duel, picks};

fn session(seat: usize, opening: &[ServerMsg]) -> BotSession {
    let ServerMsg::MatchStart { info } = &opening[0] else {
        panic!("an opening begins with MatchStart");
    };
    let statics = MatchStatic::new(info).expect("statics");
    let options = SessionOptions {
        ack: AckPolicy::Never,
        ..SessionOptions::default()
    };
    let slot = SlotId::new(u8::try_from(seat).expect("a seat")).expect("slot");
    let mut session = BotSession::seat(statics, slot, None, options).expect("a seat");
    for message in &opening[1..] {
        session.ingest(message.clone(), &mut ()).expect("folds");
    }
    session
}

fn turn() -> [Order; 5] {
    [
        Order::Move {
            target: NavTarget::None,
        },
        Order::Learn {
            slot: AbilitySlot::of::<0>(),
        },
        Order::Buy {
            item: ItemId::TANGO,
        },
        Order::Buy {
            item: ItemId::CLARITY,
        },
        Order::Attack {
            target: dotaoss_proto::AttackTarget::Pos(Vec2::from_ints(9_000, 9_000)),
        },
    ]
}

fn reference(seed: u64) -> (LocalMatch, Vec<Vec<ServerMsg>>) {
    let secrets = dotaoss_world::MatchSecrets::seeded(seed);
    let spec = duel(seed, 60);
    let config = MatchConfig {
        match_id: secrets.match_id,
        master_key: secrets.master_key,
        stream: secrets.stream,
        picks: picks(),
        map: spec.map,
        mode: TickMode::Lockstep,
        ack_timeout_ticks: 150,
        cheats: false,
        spawn_modifiers: Vec::new(),
        immortal_structures: false,
        immortal_heroes: false,
        neutral_items: spec.neutral_items,
        death_limit_override: None,
        fixed_respawn_override: None,
        skip_fountain_linger: false,
        starting_gold_lost: Vec::new(),
        rules: spec.rules,
        catalogue: spec.catalogue,
        economy_events: Vec::new(),
    };
    LocalMatch::new(&config, &[OrderDelay::NONE]).expect("a reference match")
}

fn issue_unchecked(session: &mut BotSession, order: IssuedOrder) -> OutgoingOrder {
    let mut seat = session.seated().expect("seated");
    let seen = seat.latest();
    let mut sent = None;
    seat.issue_unchecked(order, seen, |outgoing| {
        sent = Some(outgoing.clone());
        Ok::<_, core::convert::Infallible>(())
    })
    .expect("issued");
    sent.expect("enqueued")
}

fn step_one<A: Access>(
    game: &mut Game<A>,
    orders: &[&[OutgoingOrder]],
    lines: &[&[Line]],
) -> Result<Vec<Vec<ServerMsg>>, GymError> {
    let mut out = Vec::new();
    game.advance::<GymError>(orders, lines, 1, |streams| {
        out = streams
            .iter()
            .map(|stream| {
                stream
                    .iter()
                    .cloned()
                    .map(LocalMessage::into_wire)
                    .collect()
            })
            .collect();
        Ok(())
    })?;
    Ok(out)
}

#[test]
fn a_seats_batch_is_what_the_server_makes_of_the_same_orders_in_one_turn() {
    let (mut game, opening) = Game::<Privileged>::new(&duel(23, 60)).expect("a game");
    let mut client = session(0, &opening[0]);
    let batch: Vec<OutgoingOrder> = turn()
        .into_iter()
        .map(|order| issue_unchecked(&mut client, IssuedOrder::hero(order)))
        .collect();
    let streams = step_one(&mut game, &[&batch, &[]], &[]).expect("a tick");

    let (mut local, _) = reference(23);
    let told = local.step(&[&batch, &[]]).expect("a tick");
    assert_eq!(streams, told, "every seat is told the same");
    assert_eq!(game.critic().hash(), local.hash(), "the world is the same");
    for message in streams[0].clone() {
        client.ingest(message, &mut ()).expect("folds");
    }
    let hero = client.own_hero().expect("a hero");
    let held: Vec<ItemId> = hero.items.iter().flatten().map(|item| item.id).collect();
    assert!(
        held.contains(&ItemId::TANGO) && held.contains(&ItemId::CLARITY),
        "{held:?}"
    );
    assert!(
        !streams[0]
            .iter()
            .any(|message| matches!(message, ServerMsg::OrderRejected { .. })),
        "nothing refused: {:?}",
        streams[0]
    );
}

#[test]
fn a_batch_over_the_servers_bound_is_refused_whole_before_anything_is_given() {
    let (mut game, opening) = Game::<Privileged>::new(&duel(5, 60)).expect("a game");
    let mut client = session(0, &opening[0]);
    let walk = |client: &mut BotSession| {
        issue_unchecked(
            client,
            IssuedOrder::hero(Order::Move {
                target: NavTarget::Pos(Vec2::from_ints(8_000, 8_000)),
            }),
        )
    };
    let too_many: Vec<OutgoingOrder> = (0..=MAX_ORDERS_PER_TICK)
        .map(|_| walk(&mut client))
        .collect();
    let before = game.critic().hash();
    let tick = game.tick();
    assert_eq!(
        step_one(&mut game, &[&too_many, &[]], &[]),
        Err(GymError::OrderBatch {
            seat: 0,
            len: MAX_ORDERS_PER_TICK + 1
        })
    );
    assert_eq!(
        GymError::OrderBatch { seat: 0, len: 65 }.to_string(),
        "seat 0 gave 65 orders for one tick; at most 64 take effect"
    );
    assert_eq!(game.tick(), tick, "no tick passed");
    assert_eq!(game.critic().hash(), before, "nothing was given");
    let streams =
        step_one(&mut game, &[&too_many[..MAX_ORDERS_PER_TICK], &[]], &[]).expect("a full batch");
    assert!(
        !streams[0]
            .iter()
            .any(|message| matches!(message, ServerMsg::OrderRejected { .. })),
        "{:?}",
        streams[0]
    );
}

#[test]
fn in_a_mixed_batch_only_the_refused_order_is_answered_and_the_others_take_effect() {
    let (mut game, opening) = Game::<Privileged>::new(&duel(7, 60)).expect("a game");
    let mut client = session(0, &opening[0]);
    let gold = client
        .own_player()
        .and_then(|player| player.gold())
        .expect("own gold");
    let orders = [
        Order::Buy {
            item: ItemId::TANGO,
        },
        Order::Buy {
            item: ItemId::DEMON_EDGE,
        },
        Order::Learn {
            slot: AbilitySlot::of::<0>(),
        },
    ];
    let batch: Vec<OutgoingOrder> = orders
        .into_iter()
        .map(|order| issue_unchecked(&mut client, IssuedOrder::hero(order)))
        .collect();
    let streams = step_one(&mut game, &[&batch, &[]], &[]).expect("a tick");
    let rejected: Vec<(u32, RejectReason)> = streams[0]
        .iter()
        .filter_map(|message| match message {
            ServerMsg::OrderRejected { seq, reason } => Some((*seq, *reason)),
            _ => None,
        })
        .collect();
    assert_eq!(rejected, [(batch[1].seq, RejectReason::NotEnoughGold)]);
    for message in streams[0].clone() {
        client.ingest(message, &mut ()).expect("folds");
    }
    let hero = client.own_hero().expect("a hero");
    assert!(
        hero.items
            .iter()
            .flatten()
            .any(|item| item.id == ItemId::TANGO)
    );
    assert_eq!(
        client.own_player().and_then(|player| player.gold()),
        Some(gold - 90)
    );
    assert!(
        hero.abilities
            .first()
            .is_some_and(|ability| ability.level == Some(1)),
        "the ability after the refused purchase was learned"
    );
}

#[test]
fn a_match_issues_several_orders_per_seat_per_turn_via_commands() {
    let mut m = Match::<Player>::start(&duel(9, 60), Start::Fresh).expect("a match");
    let mut cmds = m.commands();
    for slot in [SlotId::of::<0>(), SlotId::of::<1>()] {
        for order in [
            Order::Learn {
                slot: AbilitySlot::of::<0>(),
            },
            Order::Buy {
                item: ItemId::TANGO,
            },
            Order::Buy {
                item: ItemId::CLARITY,
            },
        ] {
            cmds.push(slot, IssuedOrder::hero(order)).expect("room");
        }
    }
    m.give(&cmds).expect("give");
    assert!(!m.advance(3).expect("advance").done());
    for slot in [SlotId::of::<0>(), SlotId::of::<1>()] {
        let hero = m.seat(slot).expect("seat").hero().expect("a hero");
        let held: Vec<ItemId> = hero.items.iter().flatten().map(|item| item.id).collect();
        assert!(
            held.contains(&ItemId::TANGO) && held.contains(&ItemId::CLARITY),
            "{held:?}"
        );
        assert!(
            hero.abilities
                .first()
                .is_some_and(|ability| ability.level == Some(1))
        );
    }
}

fn buy_then_sell() -> [Order; 2] {
    [
        Order::Buy {
            item: ItemId::TANGO,
        },
        Order::Sell {
            slot: ItemSlot::of::<0>(),
        },
    ]
}

fn holds_tango(session: &BotSession) -> bool {
    session
        .own_hero()
        .expect("a hero")
        .items
        .iter()
        .flatten()
        .any(|item| item.id == ItemId::TANGO)
}

#[test]
fn a_game_applies_a_seats_batch_in_the_order_given() {
    for (orders, kept) in [
        (buy_then_sell(), false),
        (
            {
                let [buy, sell] = buy_then_sell();
                [sell, buy]
            },
            true,
        ),
    ] {
        let (mut game, opening) = Game::<Privileged>::new(&duel(13, 60)).expect("a game");
        let mut client = session(0, &opening[0]);
        let batch: Vec<OutgoingOrder> = orders
            .iter()
            .cloned()
            .map(|order| issue_unchecked(&mut client, IssuedOrder::hero(order)))
            .collect();
        let streams = step_one(&mut game, &[&batch, &[]], &[]).expect("a tick");
        for message in streams[0].clone() {
            client.ingest(message, &mut ()).expect("folds");
        }
        assert_eq!(holds_tango(&client), kept, "{orders:?}");
    }
}

#[test]
fn a_match_gives_a_seats_orders_in_the_order_pushed() {
    let mut m = Match::<Player>::start(&duel(13, 60), Start::Fresh).expect("a match");
    let mut cmds = m.commands();
    for order in buy_then_sell() {
        cmds.push(SlotId::of::<0>(), IssuedOrder::hero(order))
            .expect("room");
    }
    m.give(&cmds).expect("give");
    assert!(!m.advance(1).expect("advance").done());
    assert!(
        !holds_tango(m.session(SlotId::of::<0>()).expect("s0")),
        "the second order sold what the first bought"
    );
}

fn five_v_five() -> MatchSpec {
    let picks = [
        HeroId::PUDGE,
        HeroId::AXE,
        HeroId::LINA,
        HeroId::SVEN,
        HeroId::MIRANA,
        HeroId::SHADOW_FIEND,
        HeroId::URSA,
        HeroId::JUGGERNAUT,
        HeroId::ANTIMAGE,
        HeroId::DROW_RANGER,
    ]
    .into_iter()
    .enumerate()
    .map(|(seat, hero)| Pick {
        slot: SlotId::new(seat as u8).expect("slot"),
        team: if seat < 5 { Team::Radiant } else { Team::Dire },
        hero,
    })
    .collect();
    MatchSpec::new(MapId(0), picks, 83, 120)
}

fn assert_shared_seats(m: &Match<Player>, wire: &[BotSession]) {
    use std::collections::BTreeSet;
    let local_allocations: BTreeSet<_> = (0u8..10)
        .map(|slot| {
            std::ptr::from_ref(
                m.session(SlotId::new(slot).unwrap())
                    .unwrap()
                    .current()
                    .unwrap(),
            )
        })
        .collect();
    let wire_allocations: BTreeSet<_> = wire
        .iter()
        .map(|seat| std::ptr::from_ref(seat.current().unwrap()))
        .collect();
    assert_eq!((local_allocations.len(), wire_allocations.len()), (2, 10));
    for (seat, independent) in wire.iter().enumerate() {
        let local = m.session(SlotId::new(seat as u8).unwrap()).unwrap();
        assert_eq!(local, independent);
        let view = local.current().unwrap();
        let leader = m
            .session(SlotId::new((seat / 5 * 5) as u8).unwrap())
            .unwrap();
        assert!(std::ptr::eq(view, leader.current().unwrap()));
        assert!(
            view.players
                .iter()
                .filter(|player| player.team != local.team())
                .all(|player| player.gold().is_none() && player.stash().is_none())
        );
    }
}

#[test]
fn a_line_batch_over_the_per_tick_bound_is_refused_before_anything_is_given() {
    let (mut game, _) = Game::<Privileged>::new(&duel(19, 60)).expect("a game");
    let ping = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Regular,
            at: PingAt::Spot(Vec2::from_ints(2000, 2000)),
        }),
    };
    let too_many = vec![ping; MAX_LINES_PER_TICK + 1];
    let tick = game.tick();
    assert_eq!(
        step_one(&mut game, &[&[], &[]], &[&too_many, &[]]),
        Err(GymError::LineBatch {
            seat: 0,
            len: MAX_LINES_PER_TICK + 1,
        })
    );
    assert_eq!(
        GymError::LineBatch { seat: 0, len: 65 }.to_string(),
        "seat 0 gave 65 lines for one tick; at most 64 are accepted"
    );
    assert_eq!(
        game.tick(),
        tick,
        "oversized line batch must not advance tick"
    );
    assert_eq!(
        step_one(&mut game, &[&[], &[]], &[&[]]),
        Err(GymError::LineCount {
            expected: 2,
            got: 1
        })
    );
    let one_over: Vec<_> = (0..=MAX_LINES_PER_TICK)
        .map(|_| Line {
            to: Audience::Team,
            body: Body::Ping(Ping {
                kind: PingKind::Regular,
                at: PingAt::Spot(Vec2::from_ints(1_000, 1_000)),
            }),
        })
        .collect();
    assert_eq!(
        step_one(&mut game, &[&[], &[]], &[&[], &one_over]),
        Err(GymError::LineBatch {
            seat: 1,
            len: MAX_LINES_PER_TICK + 1
        })
    );
    assert_eq!(game.tick(), tick, "seat 1 oversized line batch rejected");
    step_one(
        &mut game,
        &[&[], &[]],
        &[&one_over[..MAX_LINES_PER_TICK], &[]],
    )
    .expect("exact MAX_LINES_PER_TICK cap accepted");
    assert_eq!(game.tick(), tick + 1);
}

#[test]
fn the_ten_seat_match_matches_wire_and_uses_two_view_allocations() {
    let mut m = Match::<Player>::start(&five_v_five(), Start::Fresh).unwrap();
    let (mut game, opening) = Game::<Player>::new(&five_v_five()).unwrap();
    let mut wire: Vec<_> = opening
        .iter()
        .enumerate()
        .map(|(seat, stream)| session(seat, stream))
        .collect();
    assert_shared_seats(&m, &wire);
    for tick in 0..8 {
        let mut cmds = m.commands();
        let mut outgoing_storage: Vec<OutgoingOrder> = Vec::new();
        if tick == 0 {
            let order = IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::None,
            });
            cmds.push(SlotId::of::<1>(), order.clone()).unwrap();
            outgoing_storage.push(issue_unchecked(&mut wire[1], order));
        }
        let mut batches: [&[OutgoingOrder]; 10] = [&[]; 10];
        if tick == 0 {
            batches[1] = &outgoing_storage;
        }
        let streams = step_one(&mut game, &batches, &[]).unwrap();
        if tick == 0 {
            for (seat, stream) in streams.iter().enumerate() {
                assert_eq!(
                    stream
                        .iter()
                        .any(|msg| matches!(msg, ServerMsg::OrderRejected { .. })),
                    seat == 1
                );
            }
        }
        for (client, stream) in wire.iter_mut().zip(streams) {
            for message in stream {
                let bytes = encode_frame_to_vec(&message).unwrap();
                client
                    .ingest(decode_payload(&bytes[LEN_PREFIX..]).unwrap(), &mut ())
                    .unwrap();
            }
        }
        m.give(&cmds).unwrap();
        assert!(!m.advance(1).unwrap().done());
        assert_shared_seats(&m, &wire);
        assert_eq!(
            m.session(SlotId::of::<0>()).unwrap().item_use_refusals(),
            [const { None }; 2]
        );
        assert!(m.session(SlotId::of::<1>()).unwrap().item_use_refusals()[0].is_some());
    }
}

#[test]
fn match_shared_step_matches_wire_game_sessions_events_and_lines() {
    let seed = 41;
    let mut m = Match::<Player>::start(&duel(seed, 60), Start::Fresh).expect("match");
    let (mut wire_game, opening) = Game::<Privileged>::new(&duel(seed, 60)).expect("wire game");
    let mut wire_sessions = [session(0, &opening[0]), session(1, &opening[1])];

    let ord0 = [
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        }),
        IssuedOrder::hero(Order::Buy {
            item: ItemId::TANGO,
        }),
    ];
    let ord1 = IssuedOrder::hero(Order::Move {
        target: NavTarget::Pos(Vec2::from_ints(7_500, 7_500)),
    });
    let ping = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Regular,
            at: PingAt::Spot(Vec2::from_ints(5_000, 5_000)),
        }),
    };
    let mut cmds = m.commands();
    for o in &ord0 {
        cmds.push(SlotId::of::<0>(), o.clone()).unwrap();
    }
    cmds.push(SlotId::of::<1>(), ord1.clone()).unwrap();
    cmds.say(SlotId::of::<0>(), ping.clone()).unwrap();
    m.give(&cmds).expect("give");
    assert!(!m.advance(2).expect("advance").done());

    let o0 = ord0.map(|o| issue_unchecked(&mut wire_sessions[0], o));
    let o1 = [issue_unchecked(&mut wire_sessions[1], ord1)];
    wire_game
        .advance::<GymError>(
            &[&o0, &o1],
            &[std::slice::from_ref(&ping), &[]],
            2,
            |streams| {
                for (sess, stream) in wire_sessions.iter_mut().zip(streams.iter()) {
                    for msg in stream {
                        sess.ingest(msg.clone().into_wire(), &mut ()).unwrap();
                    }
                }
                Ok(())
            },
        )
        .expect("wire advance");

    for (slot_idx, legacy) in wire_sessions.iter().enumerate() {
        let local = m.session(SlotId::new(slot_idx as u8).unwrap()).unwrap();
        assert_eq!(local.current(), legacy.current());
        assert!(local.recent_events().eq(legacy.recent_events()));
    }
}

#[test]
fn match_shared_step_matches_wire_rejections_and_match_over() {
    let mut spec = duel(41, 60);
    spec.cheats = true;
    spec.death_limit_override = Some(1);
    let (mut wire_game, opening) = Game::<Privileged>::new(&spec).expect("wire game");
    let mut sessions = [session(0, &opening[0]), session(1, &opening[1])];
    let mut m = Match::<Player>::start(&spec, Start::Fresh).expect("shared match");

    let empty_slot = IssuedOrder::hero(Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::None,
    });
    let suicide = IssuedOrder::cheat(Cheat::Suicide);
    let mut cmds = Commands::for_match(&[SlotId::of::<0>(), SlotId::of::<1>()]).unwrap();
    cmds.push(SlotId::of::<1>(), empty_slot.clone()).unwrap();
    cmds.push(SlotId::of::<0>(), suicide.clone()).unwrap();

    let radiant = issue_unchecked(&mut sessions[0], suicide);
    let dire = issue_unchecked(&mut sessions[1], empty_slot);
    let dire_seq = dire.seq;
    let streams = step_one(&mut wire_game, &[&[radiant], &[dire]], &[]).expect("wire tick");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        for message in stream {
            session.ingest(message, &mut ()).expect("wire fold");
        }
        assert_eq!(
            session.ended(),
            Some(dotaoss_client_sdk::SessionEnd::Completed)
        );
    }
    let wire_refusal = sessions[1].item_use_refusals();
    assert_eq!(
        wire_refusal[0]
            .as_ref()
            .map(|refusal| (refusal.sequence, refusal.reason)),
        Some((dire_seq, RejectReason::EmptySlot))
    );

    m.give(&cmds).expect("give");
    let prog = m.advance(1).expect("shared tick");
    assert!(prog.done());
    let report = m.report().expect("done match has report");
    let (winner, stats) = wire_game.result().expect("wire match over");
    assert_eq!(winner, Team::Dire);
    assert_eq!(report.end, End::Won(winner));
    assert_eq!(&report.stats, stats);
    assert_eq!(report.ticks, wire_game.tick());
    assert_eq!(
        m.session(SlotId::of::<1>()).unwrap().item_use_refusals(),
        wire_refusal
    );
    for (slot_idx, legacy) in sessions.iter().enumerate() {
        let local = m.session(SlotId::new(slot_idx as u8).unwrap()).unwrap();
        assert_eq!(local.ended(), legacy.ended());
        assert_eq!(local.current(), legacy.current());
        assert_eq!(local.recent_events(), legacy.recent_events());
    }
}

#[test]
fn match_shares_world_view_arc_across_same_team_seats() {
    use std::sync::Arc;

    let mut spec = duel(29, 60);
    spec.picks = (0..4u8)
        .map(|slot| Pick {
            slot: SlotId::new(slot).expect("slot"),
            team: if slot.is_multiple_of(2) {
                Team::Radiant
            } else {
                Team::Dire
            },
            hero: HeroId::SHADOW_FIEND,
        })
        .collect();
    let mut m = Match::<Player>::start(&spec, Start::Fresh).expect("2v2 match");
    assert!(!m.advance(1).expect("advance").done());
    let r0 = m.session(SlotId::of::<0>()).unwrap().current_arc().unwrap();
    let d1 = m.session(SlotId::of::<1>()).unwrap().current_arc().unwrap();
    let r2 = m.session(SlotId::of::<2>()).unwrap().current_arc().unwrap();
    let d3 = m.session(SlotId::of::<3>()).unwrap().current_arc().unwrap();
    assert!(
        Arc::ptr_eq(r0, r2),
        "allied Radiant seats share Arc<WorldView>"
    );
    assert!(
        Arc::ptr_eq(d1, d3),
        "allied Dire seats share Arc<WorldView>"
    );
    assert!(
        !Arc::ptr_eq(r0, d1),
        "opposing teams have distinct WorldViews"
    );
}
