//! Non-VScript shop recipe (0-cost recipe: Reaver 2800 [Secret] + Claymore 1350 + Morbid Mask 900
//! = 5050), combine-lock, non-disassemblable rule, and 50% sellback coverage for Satanic
//! (`item_satanic`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn satanic_secret_shop_combine_sellback_and_disassemble() {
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
    s.set_unreliable_gold(hero, 20_000);

    // Base shop components (Claymore 1350 + Morbid Mask 900), lock Morbid Mask.
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_claymore")
        .buy("item_lifesteal")
        .set_combine_lock("item_lifesteal", true);
    assert_eq!(g0 - s.player(hero).gold(), 1350 + 900);

    // Reaver (2800) is Secret Shop only; locked Morbid Mask blocks combine until unlocked.
    s.hero(hero).at(secret);
    let g1 = s.player(hero).gold();
    s.hero(hero).buy("item_reaver");
    assert_eq!(g1 - s.player(hero).gold(), 2800);
    assert!(!s.view(hero).has_item("item_satanic"));

    // Unlock auto-combines into Satanic (total cost 5050 = 2800+1350+900, 0-cost recipe).
    s.hero(hero).set_combine_lock("item_lifesteal", false);
    assert!(s.view(hero).has_item("item_satanic"));

    // Cannot disassemble after 10s grace.
    s.advance(11.s());
    let slot = s.view(hero).slot_of(item("item_satanic")).unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback = 2525 gold.
    s.hero(hero).at(home);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_satanic");
    assert_eq!(s.player(hero).gold() - g_sell, 2525);
}
