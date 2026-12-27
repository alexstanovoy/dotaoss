//! Orders held back on their way to the simulation.

use crate::game::{Command, DelayLine, OrderDelay, RefusedOrder, World};
use dotaoss_proto::{ItemId, Order, OrderDelayView, RejectReason, SlotId, Target, Team, Vec2};

use super::support::*;

/// An order of seat 0 to its hero, given unqueued.
fn hero_order(seq: u32, order: Order) -> Command {
    Command::unit(
        SlotId::of::<0>(),
        None,
        order,
        dotaoss_proto::QueueMode::Now,
        seq,
    )
}

/// A walk whose goal names the order it came from.
fn walk(seq: u32) -> Order {
    Order::Move {
        target: dotaoss_proto::NavTarget::Pos(Vec2::from_ints(6000 + seq as i32, 6000)),
    }
}

/// Gives one walk a tick for `ticks` ticks; returns, for every tick, which
/// walk took effect on it and the delay the view of that tick carries.
fn play(delay: OrderDelay, ticks: u32) -> Vec<(Option<u32>, Vec<OrderDelayView>)> {
    let cfg = config();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let mut line = DelayLine::new(&cfg, &[delay]).expect("a delay within bounds");
    let mut refused = Vec::new();
    let mut ticked = Vec::new();
    for seq in 0..ticks {
        let seen = Some(world.tick);
        assert_eq!(line.give(&world, hero_order(seq, walk(seq)), seen), Ok(()));
        let (commands, _) = line.advance(&mut world, &mut refused);
        assert!(refused.is_empty());
        assert!(commands.len() <= 1);
        let applied = commands.first().map(|command| {
            let dotaoss_proto::RecordedOrder::Unit {
                order:
                    Order::Move {
                        target: dotaoss_proto::NavTarget::Pos(goal),
                    },
                ..
            } = command.order
            else {
                panic!("only walks were given");
            };
            (goal.x.to_int() - 6000) as u32
        });
        ticked.push((applied, line.views(Some(Team::Radiant))));
    }
    ticked
}

#[test]
fn jittered_orders_never_overtake_and_wait_within_their_bounds() {
    let delay = OrderDelay { base: 2, jitter: 3 };
    let ticked = play(delay, 300);
    assert_eq!(
        ticked,
        play(delay, 300),
        "the jitter is a function of the seed"
    );
    let applied: Vec<u32> = ticked.iter().filter_map(|(seq, _)| *seq).collect();
    assert!(applied.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(
        applied.len() > 100,
        "most walks take effect: {}",
        applied.len()
    );
    let mut told = Vec::new();
    for (_, views) in &ticked {
        for view in views {
            assert_eq!(view.slot, SlotId::of::<0>());
            assert!((2..=5).contains(&view.ticks.count()), "{view:?}");
            told.push(view.ticks.count());
        }
    }
    told.sort_unstable();
    told.dedup();
    assert!(told.len() > 1, "the jitter was drawn: {told:?}");
}

#[test]
fn without_a_delay_every_order_takes_effect_on_the_next_tick() {
    let ticked = play(OrderDelay::NONE, 20);
    for (seq, (applied, views)) in ticked.iter().enumerate() {
        assert_eq!(*applied, Some(seq as u32));
        assert_eq!(
            views,
            &vec![OrderDelayView {
                slot: SlotId::of::<0>(),
                ticks: dotaoss_proto::Ticks::ZERO,
                settled: Some(dotaoss_proto::OrderSettlement {
                    connection: None,
                    sequence: seq as u32,
                    seen: Some(dotaoss_proto::Tick::new(seq as u32)),
                    tick: dotaoss_proto::Tick::new(seq as u32 + 1),
                }),
            }]
        );
    }
}

#[test]
fn an_order_that_no_longer_holds_on_its_tick_is_refused_then() {
    let cfg = config();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let mut line = DelayLine::new(&cfg, &[OrderDelay { base: 1, jitter: 0 }]).expect("bounded");
    let boots = Order::Buy {
        item: ItemId::BOOTS,
    };
    let mut released = 0usize;
    let mut refused = Vec::new();
    for seq in 0..3 {
        if seq < 2 {
            let given = line.give(&world, hero_order(seq, boots), Some(world.tick));
            assert_eq!(given, Ok(()), "the gold for one pair is there when given");
        }
        let (commands, _) = line.advance(&mut world, &mut refused);
        released += commands
            .iter()
            .filter(|cmd| {
                matches!(
                    &cmd.order,
                    dotaoss_proto::RecordedOrder::Unit { order, .. } if *order == boots
                )
            })
            .count();
    }
    assert_eq!(
        released, 2,
        "both delayed orders were released on their due ticks"
    );
    assert_eq!(
        refused,
        vec![RefusedOrder {
            slot: SlotId::of::<0>(),
            seq: 1,
            reason: RejectReason::NotEnoughGold,
        }]
    );
}

/// Cheats given on one tick all go through, whatever else is given then:
/// a cheat is no order to a body, so it neither replaces nor is replaced.
#[test]
fn cheats_given_on_one_tick_all_take_effect() {
    let cfg = crate::game::MatchConfig {
        cheats: true,
        ..config()
    };
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let mut line = DelayLine::new(&cfg, &[]).expect("no delay");
    let seen = Some(world.tick);
    for (seq, cmd) in [
        Command::cheat(SlotId::of::<0>(), None, dotaoss_proto::Cheat::StartGame, 0),
        hero_order(1, walk(1)),
        Command::cheat(
            SlotId::of::<0>(),
            None,
            dotaoss_proto::Cheat::CreepSpawning { on: false },
            2,
        ),
        Command::cheat(
            SlotId::of::<0>(),
            None,
            dotaoss_proto::Cheat::Gold {
                amount: dotaoss_proto::CheatGold::of::<100>(),
            },
            3,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let _ = seq;
        assert_eq!(line.give(&world, cmd, seen), Ok(()));
    }
    let mut refused = Vec::new();
    let gold = world.seats[0].gold;
    let (commands, _) = line.advance(&mut world, &mut refused);
    assert_eq!(commands.len(), 4, "every one goes through");
    assert!(!world.clock_shift.game.is_zero(), "the game began");
    assert!(world.creeps_halted);
    assert_eq!(world.seats[0].gold, gold + 100);
}

/// Purchases given on one tick all go through, and a walk given with them
/// takes nothing away: buying is no order to a body, so it neither replaces
/// nor is replaced (a client's choices of the tactical phase all arrive
/// together when the match begins).
#[test]
fn purchases_given_on_one_tick_all_take_effect() {
    let cfg = config();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let mut line = DelayLine::new(&cfg, &[]).expect("no delay");
    let seen = Some(world.tick);
    let buy = |item| Order::Buy { item };
    let orders = [
        buy(ItemId::MANGO),
        buy(ItemId::MANGO),
        walk(2),
        buy(ItemId::CLARITY),
    ];
    for (seq, order) in orders.into_iter().enumerate() {
        assert_eq!(
            line.give(&world, hero_order(seq as u32, order), seen),
            Ok(())
        );
    }
    let mut refused = Vec::new();
    let gold = world.seats[0].gold;
    let (commands, _) = line.advance(&mut world, &mut refused);
    assert_eq!(commands.len(), 4, "every one goes through");
    assert!(refused.is_empty(), "{refused:?}");
    let cost = |item| dotaoss_core::item_def(item).expect("sold").cost;
    assert_eq!(
        world.seats[0].gold,
        gold - 2 * cost(ItemId::MANGO) - cost(ItemId::CLARITY)
    );
}

#[test]
fn an_order_given_on_a_view_of_a_tick_still_to_come_is_refused_as_not_ready() {
    let cfg = config();
    let world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let mut line = DelayLine::new(&cfg, &[]).expect("no delay");
    for seen in [world.tick + 1, world.tick + 50, u32::MAX] {
        assert_eq!(
            line.give(&world, hero_order(1, walk(1)), Some(seen)),
            Err(RejectReason::NotReady),
            "seen {seen} on tick {}",
            world.tick
        );
    }
    assert_eq!(
        line.give(&world, hero_order(2, walk(2)), Some(world.tick)),
        Ok(())
    );
}

#[test]
fn invalid_unqueued_cast_or_use_neither_evicts_same_tick_move_nor_desyncs_order_ledger() {
    use dotaoss_client_sdk::{ClientSession, IssuedOrder, MatchStatic, SessionOptions};
    use dotaoss_proto::{AbilitySlot, ItemSlot};

    let cfg = config();
    let mut world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    let mut line = DelayLine::new(&cfg, &[]).expect("no delay");
    let mut client = ClientSession::seat(
        MatchStatic::new(&cfg.info()).expect("match"),
        SlotId::of::<0>(),
        Some(cfg.picks[0].hero),
        SessionOptions::default(),
    )
    .expect("own seat");
    let opening_view = world.view(Team::Radiant);
    client
        .ingest_tick(
            dotaoss_proto::SideRecord::new(
                opening_view.tick,
                Team::Radiant,
                opening_view,
                Vec::new(),
                Vec::new(),
            ),
            &mut (),
        )
        .expect("opening tick");

    let issue = |client: &mut ClientSession, order: IssuedOrder| {
        let mut seat = client.seated().expect("seated");
        let seen = seat.latest();
        let mut outgoing = None;
        seat.issue_unchecked(order, seen, |sent| {
            outgoing = Some(sent.clone());
            Ok::<_, core::convert::Infallible>(())
        })
        .expect("issue order");
        outgoing.expect("enqueued")
    };

    let cmd_from = |out: &dotaoss_proto::OutgoingOrder| {
        Command::from_recorded(SlotId::of::<0>(), out.order.clone(), out.seq)
    };
    let move_order = IssuedOrder::hero(walk(1));
    let out_move = issue(&mut client, move_order.clone());
    assert_eq!(
        line.give(&world, cmd_from(&out_move), Some(out_move.seen.index())),
        Ok(())
    );
    assert!(client.ledger().repeats(move_order.clone()));

    let bad_use = IssuedOrder::hero(Order::Use {
        slot: ItemSlot::of::<0>(),
        target: Target::None,
    });
    let out_use = issue(&mut client, bad_use);
    assert_eq!(
        line.give(&world, cmd_from(&out_use), Some(out_use.seen.index())),
        Err(RejectReason::EmptySlot)
    );
    client
        .ingest(
            dotaoss_proto::ServerMsg::OrderRejected {
                seq: out_use.seq,
                reason: RejectReason::EmptySlot,
            },
            &mut (),
        )
        .expect("ingest rejection");
    assert!(client.ledger().repeats(move_order.clone()));

    let out_buy = issue(
        &mut client,
        IssuedOrder::hero(Order::Buy {
            item: ItemId::MANGO,
        }),
    );
    assert_eq!(
        line.give(&world, cmd_from(&out_buy), Some(out_buy.seen.index())),
        Ok(())
    );
    let out_cast = issue(
        &mut client,
        IssuedOrder::hero(Order::Cast {
            slot: AbilitySlot::of::<0>(),
            target: Target::Pos(Vec2::from_ints(100, 100)),
        }),
    );
    assert_eq!(
        line.give(&world, cmd_from(&out_cast), Some(out_cast.seen.index())),
        Ok(())
    );

    let mut refused = Vec::new();
    let (commands, _) = line.advance(&mut world, &mut refused);
    assert_eq!(
        refused,
        vec![RefusedOrder {
            slot: SlotId::of::<0>(),
            seq: out_cast.seq,
            reason: RejectReason::NotLearned,
        }]
    );
    client
        .ingest(
            dotaoss_proto::ServerMsg::OrderRejected {
                seq: out_cast.seq,
                reason: RejectReason::NotLearned,
            },
            &mut (),
        )
        .expect("ingest deferred rejection");
    assert!(client.ledger().repeats(move_order));
    assert!(commands.iter().any(|c| matches!(
        &c.order,
        dotaoss_proto::RecordedOrder::Unit { order, .. } if *order == walk(1)
    )));
    let hero = world.seats[0].unit.expect("hero");
    assert_eq!(
        world.orders.get(hero).map(|o| o.current),
        Some(crate::game::UnitOrder::Move {
            pos: Vec2::from_ints(6001, 6000),
        })
    );
}

#[test]
fn enemy_held_order_never_changes_my_admission() {
    use dotaoss_proto::{AbilitySlot, HeroId, Pick};

    let mut cfg = config();
    cfg.picks.push(Pick {
        slot: SlotId::of::<1>(),
        team: Team::Dire,
        hero: HeroId::SHADOW_FIEND,
    });
    let world = World::for_match(&crate::KITS, &cfg, cfg.rng());
    for delay in [OrderDelay::NONE, OrderDelay { base: 2, jitter: 0 }] {
        let mut line = DelayLine::new(&cfg, &[delay]).expect("valid delay");
        let seen = Some(world.tick);
        assert_eq!(
            line.give(
                &world,
                Command::unit(
                    SlotId::of::<0>(),
                    None,
                    Order::Learn {
                        slot: AbilitySlot::of::<0>(),
                    },
                    dotaoss_proto::QueueMode::Now,
                    1,
                ),
                seen,
            ),
            Ok(()),
            "Radiant holds a Learn order"
        );
        let dire_cast = Command::unit(
            SlotId::of::<1>(),
            None,
            Order::Cast {
                slot: AbilitySlot::of::<0>(),
                target: Target::Pos(Vec2::from_ints(100, 100)),
            },
            dotaoss_proto::QueueMode::Now,
            1,
        );
        assert_eq!(
            line.give(&world, dire_cast, seen),
            Err(RejectReason::NotLearned),
            "Dire's unlearned Cast must be rejected immediately regardless of Radiant's held Learn"
        );
    }
}
