use dotaoss_bot_sdk::{BotRng, CommandError, Commands};
use dotaoss_client::IssuedOrder;
use dotaoss_proto::{Order, SlotId, Target, limits::MAX_ORDERS_PER_TICK};

#[test]
fn a_turn_accepts_only_a_fixed_sorted_set_of_seats() {
    for seats in [
        vec![],
        vec![SlotId(0), SlotId(0)],
        vec![SlotId(1), SlotId(0)],
        vec![SlotId(10)],
    ] {
        assert!(matches!(
            Commands::for_seats(&seats),
            Err(CommandError::InvalidSeatSet)
        ));
    }
    let mut commands = Commands::for_seats(&[SlotId(0), SlotId(2)]).unwrap();
    let order = IssuedOrder::hero(Order::Move {
        target: Target::None,
    });
    assert_eq!(
        commands.push(SlotId(1), order.clone()),
        Err(CommandError::NotControlled)
    );
    for _ in 0..MAX_ORDERS_PER_TICK {
        commands.push(SlotId(2), order.clone()).unwrap();
    }
    assert_eq!(
        commands.push(SlotId(2), order.clone()),
        Err(CommandError::Full)
    );
    commands.push(SlotId(0), order.clone()).unwrap();
    assert_eq!(commands.iter().count(), MAX_ORDERS_PER_TICK + 1);
    assert_eq!(commands.iter().last(), Some((SlotId(0), &order)));
    commands.clear();
    assert_eq!(commands.iter().count(), 0);
    assert_eq!(commands.push(SlotId(2), order), Ok(()));
}

#[test]
fn independent_streams_reproduce_the_same_bounded_draws() {
    use std::num::NonZeroU64;
    let mut first = BotRng::new(42);
    let mut second = BotRng::new(42);
    for bound in [1, 3, 10, 1 << 63, u64::MAX] {
        let bound = NonZeroU64::new(bound).unwrap();
        let draw = first.below(bound);
        assert!(draw < bound.get());
        assert_eq!(draw, second.below(bound));
    }
}
