//! What the client is told of Ironwood Nuts beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::HeroId;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// The modifiers of a forager's find told on a hero, in order.
fn told(s: &TestServer, seat: SeatHandle) -> Vec<&'static str> {
    s.view(seat)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .filter(|key| key.contains("foragers"))
        .collect()
}

#[test]
#[ignore = "pv3 RED: Ironwood Nuts once eaten are told as the kit of another consumable: live Dota 7029 shows modifier_item_foragers_nuts_consumed, dotaoss modifier_foragers_kit"]
fn eaten_ironwood_nuts_go_by_their_own_name() {
    let (mut s, [axe, _]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_foragers_stats"),
        Seat::dire(HeroId::LINA).east(1500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(axe).use_item("item_foragers_stats").until_cast();
    s.advance(2.s());
    s.observe(axe).alive.assert_true();
    assert_eq!(told(&s, axe), ["modifier_item_foragers_nuts_consumed"]);
}
