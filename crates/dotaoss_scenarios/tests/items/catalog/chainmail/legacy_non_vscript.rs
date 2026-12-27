//! Non-VScript shop economy and combine-lock coverage for Chainmail (`item_chainmail`).

use dotaoss_proto::{HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
fn chainmail_shop_cost_refund_sellback_and_combine_lock() {
    let (mut s, [sven, _foe]) =
        TestServer::arena([Seat::rad(HeroId::SVEN), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    s.hero(sven).at(fountain).set_gold(3000);

    s.hero(sven).buy("item_chainmail");
    assert_eq!(s.player(sven).gold(), 2500);

    s.advance(5.s());
    let g_before_refund = s.player(sven).gold();
    s.hero(sven).sell("item_chainmail");
    assert_eq!(s.player(sven).gold() - g_before_refund, 500);

    s.hero(sven).buy("item_chainmail");
    s.advance(11.s());
    let g_before_sell = s.player(sven).gold();
    s.hero(sven).sell("item_chainmail");
    assert_eq!(s.player(sven).gold() - g_before_sell, 250);

    // Combine-lock prevents Phase Boots assembly; unlocking combines immediately.
    s.hero(sven)
        .buy("item_chainmail")
        .set_combine_lock("item_chainmail", true)
        .buy("item_boots")
        .buy("item_blades_of_attack");
    assert!(s.view(sven).has_item("item_chainmail"));
    assert!(!s.view(sven).has_item("item_phase_boots"));

    s.hero(sven).set_combine_lock("item_chainmail", false);
    assert!(s.view(sven).has_item("item_phase_boots"));
}
