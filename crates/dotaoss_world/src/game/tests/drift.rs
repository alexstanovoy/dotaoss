//! What a released server does when carrying an order out finds what its check ruled out: the action is given up, the
//! drift counted, and the match goes on.

use dotaoss_core::rules;
use dotaoss_core::rules::{MAX_ORDER_DELAY_TICKS, MAX_ORDERS_PER_TICK};
use dotaoss_proto::{NavTarget, Order, QueueMode, RejectReason, SlotId, Vec2};

use super::support::{config, match_hero};
use crate::game::{
    Command, DelayLine, Entity, OrderDelay, OrderQueue, Queued, ResolvedOrder, World,
};

const SEAT: SlotId = SlotId::of::<0>();

/// A match and its hero as a released server runs them: a drift is counted, and stops nothing.
fn released() -> (World, Entity) {
    let (mut world, hero) = match_hero();
    world.drifts.as_released();
    (world, hero)
}

fn unit_order(seq: u32, order: Order) -> Command {
    Command::unit(SEAT, None, order, QueueMode::Now, seq)
}

fn walk() -> Order {
    Order::Move {
        target: NavTarget::Pos(Vec2::from_ints(6000, 6000)),
    }
}

// ------------------------------------------------------------------------------------------------------ the delay line, queues

#[test]
fn an_order_that_outlived_its_tick_is_refused_and_those_after_it_take_effect() {
    let cfg = config();
    let (mut world, hero) = released();
    let mut line = DelayLine::new(&cfg, &[]).expect("no delays");
    assert_eq!(line.give(&world, unit_order(1, walk()), None), Ok(()));
    world.tick += 5;
    assert_eq!(line.give(&world, unit_order(2, walk()), None), Ok(()));

    let mut refused = Vec::new();
    let (taken, _) = line.advance(&mut world, &mut refused);

    let refused: Vec<_> = refused.iter().map(|r| (r.seq, r.reason)).collect();
    assert_eq!(refused, [(1, RejectReason::NotReady)]);
    assert_eq!(taken.len(), 1);
    assert_eq!(world.drifts.count(), 1);
    assert!(!world.order_done(hero), "the second walk is under way");
}

#[test]
fn a_seat_whose_every_tick_in_flight_is_full_is_refused_another_order() {
    let cfg = config();
    let (mut world, _) = match_hero();
    let delay = OrderDelay {
        base: MAX_ORDER_DELAY_TICKS,
        jitter: 0,
    };
    let mut line = DelayLine::new(&cfg, &[delay]).expect("the longest delay");
    let talent = Order::LearnAttributeBonus;
    world
        .level
        .insert(world.seats[0].unit.expect("a hero"), crate::game::Level(30));
    let mut seq = 0;
    for _ in 0..=MAX_ORDER_DELAY_TICKS {
        for _ in 0..MAX_ORDERS_PER_TICK {
            seq += 1;
            assert_eq!(line.give(&world, unit_order(seq, talent), None), Ok(()));
        }
        assert_eq!(
            line.give(&world, unit_order(0, talent), None),
            Err(RejectReason::QueueFull)
        );
        world.tick += 1;
    }
    // Nothing was released, so the line is as full as it gets, whatever tick another would be due on.
    assert_eq!(
        line.give(&world, unit_order(0, talent), None),
        Err(RejectReason::QueueFull)
    );
}

#[test]
fn a_full_queue_turns_an_order_away_and_an_empty_one_gives_none() {
    let mut queue = OrderQueue::default();
    let queued = |seq| Queued {
        order: ResolvedOrder::Move {
            target: NavTarget::None,
        },
        seq,
        giver: None,
        layout_epoch: 0,
    };
    for seq in 0..rules::MAX_QUEUED_ORDERS as u32 {
        assert!(queue.push(queued(seq)));
    }
    assert!(!queue.push(queued(99)));
    assert_eq!(queue.iter().count(), rules::MAX_QUEUED_ORDERS);
    assert_eq!(queue.pop().map(|next| next.seq), Some(0));
    assert_eq!(OrderQueue::default().pop(), None);
}
