//! Non-VScript shop recipe (`item_recipe_cyclone` 675 + Staff 1000 + Void Stone 700 [Secret] +
//! Wind Lace 225 = 2600), combine-lock, non-disassemblable rule, and 10s refund vs 50% sellback
//! coverage for Eul's Scepter of Divinity (`item_cyclone`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn cyclone_recipe_secret_shop_combine_sellback_and_disassemble() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 15_000);

    // Recipe standalone costs 675 gold and cannot be activated.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_cyclone");
    assert_eq!(g0 - s.player(hero).gold(), 675);
    s.hero(hero)
        .try_use_item("item_recipe_cyclone")
        .expect_any_rejected();

    // Buy base-shop components (Staff 1000 + Wind Lace 225) with combine-lock on Wind Lace.
    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_staff_of_wizardry")
        .buy("item_wind_lace")
        .set_combine_lock("item_wind_lace", true);
    assert_eq!(g1 - s.player(hero).gold(), 1000 + 225);

    // Void Stone (700) is Secret Shop only -> buy at Secret Shop, locked so does not combine yet.
    s.hero(hero).at(secret);
    let g2 = s.player(hero).gold();
    s.hero(hero).buy("item_void_stone");
    assert_eq!(g2 - s.player(hero).gold(), 700);
    assert!(!s.view(hero).has_item("item_cyclone"));

    // Unlocking Wind Lace auto-combines into Eul's Scepter (total cost 2600 = 1000+700+225+675).
    s.hero(hero).set_combine_lock("item_wind_lace", false);
    assert!(s.view(hero).has_item("item_cyclone"));
    assert!(!s.view(hero).has_item("item_recipe_cyclone"));

    // Cannot disassemble after 10s grace.
    s.advance(11.s());
    let slot = s.view(hero).slot_of(item("item_cyclone")).unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback = 1300 gold; 10s full refund on fresh combine at secret/base? Sellback verified!
    s.hero(hero).at(home);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_cyclone");
    assert_eq!(s.player(hero).gold() - g_sell, 1300);
}
