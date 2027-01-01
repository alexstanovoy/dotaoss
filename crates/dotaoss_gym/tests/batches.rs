//! Several orders from one seat in one turn: what a client may send between two ticks.

#![expect(clippy::unwrap_used, reason = "integration test helpers")]

mod support;

use dotaoss_bot_sdk::BotSession;
use dotaoss_client_sdk::{AckPolicy, IssuedOrder, MatchStatic, SessionOptions};
use dotaoss_gym::{
    Episode, EpisodeConfig, Game, GameId, GymError, MAX_ORDERS_PER_TICK, MAX_SEATS, Privileged,
    SeatBatches, SeatEpisode,
};
use dotaoss_proto::{
    AbilitySlot, ItemId, Order, OutgoingOrder, RejectReason, ServerMsg, SlotId, Target, TickMode,
    Vec2,
};
use dotaoss_world::LocalMatchKits as _;
use dotaoss_world::local::LocalMatch;
use dotaoss_world::{MatchConfig, OrderDelay};

use support::{duel, picks};

/// A seat's session, built from its opening stream as a connected client builds it.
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

/// One turn of seat 0: stop, learn its first ability, buy two cheap items, attack-move.
fn turn() -> [Order; 5] {
    [
        Order::Move {
            target: dotaoss_proto::NavTarget::None,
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

/// The match the gym builds from `duel(seed, …)`, set up by hand the way a server's network loop
/// takes a connection's orders: each in arrival order, through the same order line.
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

#[test]
fn a_seats_batch_is_what_the_server_makes_of_the_same_orders_in_one_turn() {
    let (mut game, opening) = Game::<Privileged>::new(&duel(23, 60)).expect("a game");
    let mut client = session(0, &opening[0]);
    let batch: Vec<OutgoingOrder> = turn()
        .into_iter()
        .map(|order| issue_unchecked(&mut client, IssuedOrder::hero(order)))
        .collect();
    let streams = game.step_batches(&[&batch, &[]]).expect("a tick");

    let (mut local, _) = reference(23);
    let told = local.step(&[&batch, &[]]).expect("a tick");
    assert_eq!(streams, told, "every seat is told the same");
    assert_eq!(
        format!("{:?}", game.truth().full_view()),
        format!("{:?}", local.full_view()),
        "the world is the same"
    );
    // And the turn did what a client meant: every order of it took effect.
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
                target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(8_000, 8_000)),
            }),
        )
    };
    let too_many: Vec<OutgoingOrder> = (0..=MAX_ORDERS_PER_TICK)
        .map(|_| walk(&mut client))
        .collect();
    let before = format!("{:?}", game.truth().full_view());
    let tick = game.tick();
    assert_eq!(
        game.step_batches(&[&too_many, &[]]),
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
    assert_eq!(
        format!("{:?}", game.truth().full_view()),
        before,
        "nothing was given"
    );
    // The bound itself is accepted.
    let streams = game
        .step_batches(&[&too_many[..MAX_ORDERS_PER_TICK], &[]])
        .expect("a full batch");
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
        // A Demon Edge costs far more than a hero starts with.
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
    let streams = game.step_batches(&[&batch, &[]]).expect("a tick");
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
    // item_tango costs 90.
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
fn a_seat_episode_issues_several_orders_per_seat_per_turn() {
    let config = EpisodeConfig {
        decision_ticks: 3,
        spec: Box::new(|_, _: &()| duel(9, 60)),
    };
    let mut env = SeatEpisode::<(), dotaoss_gym::Player, SeatBatches<4>>::start(
        &config,
        GameId { slot: 0, game: 0 },
        (),
    )
    .expect("a game");
    let mut action = SeatBatches::<4>::new();
    for seat in 0..2 {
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
            action.push(seat, IssuedOrder::hero(order)).expect("room");
        }
    }
    assert!(env.step(&config, action).expect("a step").is_none());
    for seat in 0..2 {
        let hero = env.seat(seat).own_hero().expect("a hero");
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
    // A full batch refuses one more.
    let mut full = SeatBatches::<1>::new();
    full.push(
        0,
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        }),
    )
    .expect("room");
    assert_eq!(
        full.push(
            0,
            IssuedOrder::hero(Order::Learn {
                slot: AbilitySlot::of::<0>(),
            })
        ),
        Err(GymError::OrderBatch { seat: 0, len: 2 })
    );
    assert!(
        full.push(
            MAX_SEATS,
            IssuedOrder::seat(dotaoss_proto::SeatOrder::Glyph)
        )
        .is_err()
    );
}

/// Buying a Tango then selling the first bag slot leaves no Tango; in the other order the sale
/// finds the slot empty and is refused, and the Tango stays.
fn buy_then_sell() -> [Order; 2] {
    [
        Order::Buy {
            item: ItemId::TANGO,
        },
        Order::Sell {
            slot: dotaoss_proto::ItemSlot::of::<0>(),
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
        let streams = game.step_batches(&[&batch, &[]]).expect("a tick");
        for message in streams[0].clone() {
            client.ingest(message, &mut ()).expect("folds");
        }
        assert_eq!(holds_tango(&client), kept, "{orders:?}");
    }
}

#[test]
fn a_seat_episode_gives_a_seats_orders_in_the_order_pushed() {
    let config = EpisodeConfig {
        decision_ticks: 1,
        spec: Box::new(|_, _: &()| duel(13, 60)),
    };
    let mut env = SeatEpisode::<(), dotaoss_gym::Player, SeatBatches<2>>::start(
        &config,
        GameId { slot: 0, game: 0 },
        (),
    )
    .expect("a game");
    let mut action = SeatBatches::<2>::new();
    for order in buy_then_sell() {
        action.push(0, IssuedOrder::hero(order)).expect("room");
    }
    assert!(env.step(&config, action).expect("a step").is_none());
    assert!(
        !holds_tango(env.seat(0)),
        "the second order sold what the first bought"
    );
}

fn five_v_five() -> dotaoss_gym::MatchSpec {
    use dotaoss_proto::{HeroId, Pick, Team};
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
    dotaoss_gym::MatchSpec::new(dotaoss_proto::MapId(0), picks, 83, 120)
}

fn assert_shared_seats(env: &SeatEpisode<()>, wire: &[BotSession]) {
    use std::collections::BTreeSet;
    let local_allocations: BTreeSet<_> = (0..10)
        .map(|seat| std::ptr::from_ref(env.seat(seat).current().unwrap()))
        .collect();
    let wire_allocations: BTreeSet<_> = wire
        .iter()
        .map(|seat| std::ptr::from_ref(seat.current().unwrap()))
        .collect();
    assert_eq!((local_allocations.len(), wire_allocations.len()), (2, 10));
    for (seat, independent) in wire.iter().enumerate() {
        let local = env.seat(seat);
        assert_eq!(local, independent);
        let view = local.current().unwrap();
        assert!(std::ptr::eq(
            view,
            env.seat(seat / 5 * 5).current().unwrap()
        ));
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
    use dotaoss_gym::MAX_LINES_PER_TICK;
    use dotaoss_proto::{Audience, Body, Line, Ping, PingAt, PingKind};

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
        game.step_with_lines(&[&[], &[]], &[&too_many, &[]]),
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
        game.step_with_lines(&[&[], &[]], &[&[]]),
        Err(GymError::LineCount {
            expected: 2,
            got: 1
        })
    );
    let one_over: Vec<_> = (0..=dotaoss_gym::MAX_LINES_PER_TICK)
        .map(|_| dotaoss_proto::Line {
            to: dotaoss_proto::Audience::Team,
            body: dotaoss_proto::Body::Ping(dotaoss_proto::Ping {
                kind: dotaoss_proto::PingKind::Regular,
                at: dotaoss_proto::PingAt::Spot(Vec2::from_ints(1_000, 1_000)),
            }),
        })
        .collect();
    assert_eq!(
        game.step_with_lines(&[&[], &[]], &[&[], &one_over]),
        Err(GymError::LineBatch {
            seat: 1,
            len: dotaoss_gym::MAX_LINES_PER_TICK + 1
        })
    );
    assert_eq!(game.tick(), tick, "seat 1 oversized line batch rejected");
    game.step_with_lines(
        &[&[], &[]],
        &[&one_over[..dotaoss_gym::MAX_LINES_PER_TICK], &[]],
    )
    .expect("exact MAX_LINES_PER_TICK cap accepted");
    assert_eq!(game.tick(), tick + 1);
}

struct ActWithPing(SeatBatches<2>, dotaoss_proto::Line);

impl dotaoss_gym::SeatActions for ActWithPing {
    const PER_SEAT: usize = 2;
    fn seat(&self, seat: usize) -> &[Option<IssuedOrder>] {
        self.0.seat(seat)
    }
    fn lines(&self, seat: usize) -> &[dotaoss_proto::Line] {
        if seat == 0 {
            core::slice::from_ref(&self.1)
        } else {
            &[]
        }
    }
}

#[test]
fn the_ten_seat_seat_episode_matches_wire_and_uses_two_view_allocations() {
    use dotaoss_proto::{ItemSlot, LEN_PREFIX, decode_payload, encode_frame_to_vec};

    let shared = EpisodeConfig {
        decision_ticks: 1,
        spec: Box::new(|_, _: &()| five_v_five()),
    };
    let mut env = SeatEpisode::<()>::start(&shared, GameId { slot: 0, game: 0 }, ()).unwrap();
    let (mut game, opening) = Game::<dotaoss_gym::Player>::new(&five_v_five()).unwrap();
    let mut wire: Vec<_> = opening
        .iter()
        .enumerate()
        .map(|(seat, stream)| session(seat, stream))
        .collect();
    assert_shared_seats(&env, &wire);
    for tick in 0..8 {
        let mut action = [const { None }; MAX_SEATS];
        let mut outgoing = [const { None }; 10];
        if tick == 0 {
            let order = IssuedOrder::hero(Order::Use {
                slot: ItemSlot::of::<0>(),
                target: Target::None,
            });
            action[1] = Some(order.clone());
            outgoing[1] = Some(issue_unchecked(&mut wire[1], order));
        }
        let streams = game.step(&outgoing).unwrap();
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
        assert!(env.step(&shared, action).unwrap().is_none());
        assert_shared_seats(&env, &wire);
        assert_eq!(env.seat(0).item_use_refusals(), [const { None }; 2]);
        assert!(env.seat(1).item_use_refusals()[0].is_some());
    }
}

#[test]
fn seat_episode_shared_step_matches_legacy_game_sessions_and_events() {
    use dotaoss_proto::{Audience, Body, Line, Ping, PingAt, PingKind};

    let seed = 41;
    let config = EpisodeConfig {
        decision_ticks: 2,
        spec: Box::new(move |_, _: &()| duel(seed, 60)),
    };
    let mut env = SeatEpisode::<(), dotaoss_gym::Player, ActWithPing>::start(
        &config,
        GameId { slot: 0, game: 0 },
        (),
    )
    .expect("seat_episode");
    let (mut legacy, opening) = Game::<Privileged>::new(&duel(seed, 60)).expect("legacy game");
    let mut legacy_sessions = [session(0, &opening[0]), session(1, &opening[1])];

    let ord0 = [
        IssuedOrder::hero(Order::Learn {
            slot: AbilitySlot::of::<0>(),
        }),
        IssuedOrder::hero(Order::Buy {
            item: ItemId::TANGO,
        }),
    ];
    let ord1 = IssuedOrder::hero(Order::Move {
        target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(7_500, 7_500)),
    });
    let ping = Line {
        to: Audience::Team,
        body: Body::Ping(Ping {
            kind: PingKind::Regular,
            at: PingAt::Spot(Vec2::from_ints(5_000, 5_000)),
        }),
    };
    let mut act = SeatBatches::<2>::new();
    ord0.iter().cloned().for_each(|o| act.push(0, o).unwrap());
    act.push(1, ord1.clone()).unwrap();
    assert!(
        env.step(&config, ActWithPing(act, ping.clone()))
            .expect("env step")
            .is_none()
    );

    let o0 = ord0.map(|o| issue_unchecked(&mut legacy_sessions[0], o));
    let o1 = [issue_unchecked(&mut legacy_sessions[1], ord1)];
    legacy
        .advance_with_lines(
            &[&o0, &o1],
            &[std::slice::from_ref(&ping), &[]],
            2,
            |streams| {
                for (sess, stream) in legacy_sessions.iter_mut().zip(streams) {
                    stream.into_iter().for_each(|m| {
                        sess.ingest(m, &mut ()).unwrap();
                    });
                }
                Ok::<(), GymError>(())
            },
        )
        .expect("legacy advance");

    for (seat, legacy) in legacy_sessions.iter().enumerate() {
        assert_eq!(env.seat(seat).current(), legacy.current());
        assert!(env.seat(seat).recent_events().eq(legacy.recent_events()));
    }
}

#[test]
fn seat_episode_shared_step_matches_legacy_rejections_and_match_over() {
    use dotaoss_proto::{Cheat, ItemSlot, Team};

    let mut spec = duel(41, 60);
    spec.cheats = true;
    spec.death_limit_override = Some(1);
    let (mut legacy, opening) = Game::<Privileged>::new(&spec).expect("legacy game");
    let mut sessions = [session(0, &opening[0]), session(1, &opening[1])];
    let config = EpisodeConfig {
        decision_ticks: 1,
        spec: Box::new(move |_, _: &()| spec.clone()),
    };
    let mut env = SeatEpisode::<(), dotaoss_gym::Player, SeatBatches<2>>::start(
        &config,
        GameId { slot: 0, game: 0 },
        (),
    )
    .expect("shared game");

    let empty_slot = IssuedOrder::hero(Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::None,
    });
    let suicide = IssuedOrder::cheat(Cheat::Suicide);
    let mut actions = SeatBatches::<2>::new();
    for (seat, order) in [(1, empty_slot.clone()), (0, suicide.clone())] {
        actions.push(seat, order).expect("one order per seat");
    }
    let radiant = issue_unchecked(&mut sessions[0], suicide);
    let dire = issue_unchecked(&mut sessions[1], empty_slot);
    let dire_seq = dire.seq;
    let streams = legacy
        .step_batches(&[&[radiant], &[dire]])
        .expect("legacy tick");
    for (session, stream) in sessions.iter_mut().zip(streams) {
        for message in stream {
            session.ingest(message, &mut ()).expect("legacy fold");
        }
        assert_eq!(
            session.ended(),
            Some(dotaoss_client_sdk::SessionEnd::Completed)
        );
    }
    let legacy_refusal = sessions[1].item_use_refusals();
    assert_eq!(
        legacy_refusal[0]
            .as_ref()
            .map(|refusal| (refusal.sequence, refusal.reason)),
        Some((dire_seq, RejectReason::EmptySlot))
    );

    let finished = env
        .step(&config, actions)
        .expect("shared tick")
        .expect("match over");
    let (winner, stats) = legacy.result().expect("legacy match over");
    assert_eq!(winner, Team::Dire);
    assert_eq!(finished.end.winner, Some(winner));
    assert_eq!(finished.result.as_ref(), Some(stats));
    assert_eq!(finished.tick, legacy.tick());
    assert_eq!(env.seat(1).item_use_refusals(), legacy_refusal);
    for (seat, legacy) in sessions.iter().enumerate() {
        assert_eq!(env.seat(seat).ended(), legacy.ended());
        assert_eq!(env.seat(seat).current(), legacy.current());
        assert_eq!(env.seat(seat).recent_events(), legacy.recent_events());
    }
}

#[test]
fn seat_episode_shares_world_view_arc_across_same_team_seats() {
    use dotaoss_proto::{HeroId, Pick, Team};
    use std::sync::Arc;

    let config = EpisodeConfig {
        decision_ticks: 1,
        spec: Box::new(|_, _: &()| {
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
            spec
        }),
    };
    let mut env = SeatEpisode::<(), dotaoss_gym::Player, SeatBatches<1>>::start(
        &config,
        GameId { slot: 0, game: 0 },
        (),
    )
    .expect("2v2 game");
    assert!(
        env.step(&config, SeatBatches::<1>::new())
            .expect("step")
            .is_none()
    );
    let r0 = env.seat(0).current_arc().expect("seat 0 arc");
    let d1 = env.seat(1).current_arc().expect("seat 1 arc");
    let r2 = env.seat(2).current_arc().expect("seat 2 arc");
    let d3 = env.seat(3).current_arc().expect("seat 3 arc");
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
