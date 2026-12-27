use dotaoss_bot_sdk::{BotRng, CommandError, Commands};
use dotaoss_client_sdk::IssuedOrder;
use dotaoss_proto::{NavTarget, Order, SlotId, limits::MAX_ORDERS_PER_TICK};

#[test]
fn a_turn_accepts_only_a_fixed_sorted_set_of_seats() {
    assert_eq!(SlotId::new(10), None);
    for seats in [
        vec![],
        vec![SlotId::of::<0>(), SlotId::of::<0>()],
        vec![SlotId::of::<1>(), SlotId::of::<0>()],
        vec![SlotId::UNOWNED],
    ] {
        assert!(matches!(
            Commands::for_seats(&seats),
            Err(CommandError::InvalidSeatSet)
        ));
    }
    let mut commands = Commands::for_seats(&[SlotId::of::<0>(), SlotId::of::<2>()]).unwrap();
    let order = IssuedOrder::hero(Order::Move {
        target: NavTarget::None,
    });
    assert_eq!(
        commands.push(SlotId::of::<1>(), order.clone()),
        Err(CommandError::NotControlled)
    );
    for _ in 0..MAX_ORDERS_PER_TICK {
        commands.push(SlotId::of::<2>(), order.clone()).unwrap();
    }
    assert_eq!(
        commands.push(SlotId::of::<2>(), order.clone()),
        Err(CommandError::Full)
    );
    commands.push(SlotId::of::<0>(), order.clone()).unwrap();
    assert_eq!(commands.iter().count(), MAX_ORDERS_PER_TICK + 1);
    assert_eq!(commands.iter().last(), Some((SlotId::of::<0>(), &order)));
    commands.clear();
    assert_eq!(commands.iter().count(), 0);
    assert_eq!(commands.push(SlotId::of::<2>(), order), Ok(()));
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
