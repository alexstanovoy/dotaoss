//! Internal configuration-validation unit tests for `MatchConfig::economy_events`.
//! Behavioral economy-event delivery and determinism tests live in `bota_e2e::contracts_economy`.

use bota_proto::{ItemId, SlotId};

use crate::game::{
    EconomyEvent, EconomyEventError, MAX_ECONOMY_EVENT_GOLD, MAX_ECONOMY_EVENT_ITEMS,
    MAX_ECONOMY_EVENTS, MatchConfig, MatchConfigError, OrderDelay,
};
use crate::local::{LocalError, LocalMatch};

use super::local::mid_config;

fn gift(slot: u8, tick: u32, gold: i32, items: Vec<ItemId>) -> EconomyEvent {
    EconomyEvent {
        slot: SlotId(slot),
        tick,
        gold,
        items,
    }
}

fn with_events(events: Vec<EconomyEvent>) -> MatchConfig {
    MatchConfig {
        economy_events: events,
        ..mid_config()
    }
}

#[test]
fn a_setup_with_an_economic_event_out_of_bounds_is_refused() {
    let refused = |events: Vec<EconomyEvent>| match LocalMatch::new(
        &with_events(events),
        &[OrderDelay::NONE],
    ) {
        Err(LocalError::Config { message }) => message,
        Ok(_) => panic!("refused"),
        Err(other) => panic!("refused as a setup: {other}"),
    };
    let check = |events: Vec<EconomyEvent>, expected: MatchConfigError| {
        assert_eq!(with_events(events.clone()).validate(), Err(expected));
        assert!(!refused(events).is_empty());
    };
    let error = |error| MatchConfigError::EconomyEvent { at: 0, error };
    check(
        vec![gift(7, 0, 0, Vec::new())],
        error(EconomyEventError::UnknownSeat),
    );
    check(
        vec![gift(0, 0, MAX_ECONOMY_EVENT_GOLD + 1, Vec::new())],
        error(EconomyEventError::TooMuchGold),
    );
    check(
        vec![gift(0, 0, -MAX_ECONOMY_EVENT_GOLD - 1, Vec::new())],
        error(EconomyEventError::TooMuchGold),
    );
    check(
        vec![gift(0, u32::MAX, 0, Vec::new())],
        error(EconomyEventError::TooLate),
    );
    check(
        vec![gift(
            0,
            0,
            0,
            vec![ItemId::MANGO; MAX_ECONOMY_EVENT_ITEMS + 1],
        )],
        error(EconomyEventError::TooManyItems),
    );
    let unsold = ItemId(u16::MAX);
    check(
        vec![gift(0, 0, 0, vec![unsold])],
        error(EconomyEventError::NotSold { item: unsold }),
    );
    check(
        vec![gift(0, 0, 0, Vec::new()); MAX_ECONOMY_EVENTS + 1],
        MatchConfigError::TooManyEconomyEvents {
            count: MAX_ECONOMY_EVENTS + 1,
        },
    );
    assert_eq!(
        with_events(vec![gift(0, 0, 0, Vec::new()); MAX_ECONOMY_EVENTS]).validate(),
        Ok(())
    );
}
