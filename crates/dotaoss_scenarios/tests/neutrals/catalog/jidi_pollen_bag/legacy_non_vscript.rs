//! Non-VScript Dormant Curio potency (+30% -> 11.7% max HP damage) and unpurchasability tests
//! for Jidi Pollen Bag (`item_jidi_pollen_bag`).

use dotaoss_proto::{HeroId, Order, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{ARENA_WEST, DurationExt, Seat, TestServer, arena_east};

#[test]
fn jidi_pollen_bag_dormant_curio_potency_and_unpurchasable() {
    let measure_total = |curio: bool| -> i32 {
        let rad = if curio {
            Seat::rad(HeroId::AXE)
                .level(1)
                .at(ARENA_WEST)
                .neutral_curio(2, "item_jidi_pollen_bag", None)
        } else {
            Seat::rad(HeroId::AXE)
                .level(1)
                .at(ARENA_WEST)
                .neutral(2, "item_jidi_pollen_bag", None)
        };
        let (mut s, [axe, foe]) = TestServer::arena([
            rad,
            Seat::dire(HeroId::LION)
                .level(1)
                .at(arena_east(400))
                .item("item_heart")
                .item("item_heart"),
        ])
        .passive()
        .build();
        let m = s.checkpoint();
        s.hero(axe).use_item("item_jidi_pollen_bag").until_cast();
        s.advance(9.5.s());
        s.events_for(axe)
            .since(m)
            .damaged(foe)
            .by_item("item_jidi_pollen_bag")
            .total()
    };
    let base = measure_total(false);
    let boosted = measure_total(true);
    // 9% -> 11.7% of 2160 HP * 0.72625 over ten beats, each told of rounded up: ten of 15 (14.1)
    // against ten of 19 (18.4), or of 18 (17.3) where the boost is cut to a whole 11%.
    assert!(
        (30..=40).contains(&(boosted - base)),
        "Dormant Curio boosts Jidi Pollen Bag hp_damage 9% -> 11.7%: base={base}, boosted={boosted}"
    );

    let (mut s, [axe]) = TestServer::arena([Seat::rad(HeroId::AXE).level(1)])
        .at_game_time(10)
        .passive()
        .build();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(axe).at(home).stop();
    s.set_unreliable_gold(axe, 5_000);
    s.hero(axe)
        .try_order(Order::Buy {
            item: dotaoss_core::item_by_key("item_jidi_pollen_bag").unwrap(),
        })
        .expect_any_rejected();
    s.advance(100.ms());
}
