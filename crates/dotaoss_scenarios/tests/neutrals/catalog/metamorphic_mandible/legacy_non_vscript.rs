//! Non-VScript Dormant Curio duration potency (5.0s -> 6.5s) and shop unpurchasability tests
//! for Metamorphic Mandible (`item_metamorphic_mandible`).

use dotaoss_proto::{EffectId as Ef, HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer};

#[test]
fn metamorphic_mandible_dormant_curio_duration_and_unpurchasable() {
    // Dormant Curio extends duration by +30%: 5.0s -> 6.5s (still active at +5.8s, expired at +6.8s!).
    let (mut s, [am]) = TestServer::arena([Seat::rad(HeroId::ANTIMAGE)
        .level(1)
        .at(ARENA_WEST)
        .neutral_curio(2, "item_metamorphic_mandible", None)])
    .passive()
    .build();
    s.hero(am)
        .use_item("item_metamorphic_mandible")
        .until_cast();
    s.advance(5.8.s());
    assert!(s.view(am).has_effect(Ef::METAMORPHIC_MANDIBLE));
    s.advance(1.s());
    assert!(!s.view(am).has_effect(Ef::METAMORPHIC_MANDIBLE));

    // Unpurchasable in shop.
    let (mut s2, [h]) = TestServer::arena([Seat::rad(HeroId::ANTIMAGE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s2.fountain_stand_pos(Team::Radiant);
    s2.hero(h).at(home).stop();
    s2.set_unreliable_gold(h, 5_000);
    s2.hero(h)
        .try_order(Order::Buy {
            item: dotaoss_core::item_by_key("item_metamorphic_mandible").unwrap(),
        })
        .expect_any_rejected();
}
