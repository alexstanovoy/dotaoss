//! Non-VScript shop economy, recipe cost, Secret Shop Eaglesong, disassembly window, and
//! combine-lock coverage for Disperser (`item_disperser`) and `item_recipe_disperser`.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn disperser_recipe_cost_secret_shop_auto_combine_disassemble_and_sellback() {
    let (mut s, [pudge, _foe]) =
        TestServer::arena([Seat::rad(HeroId::PUDGE), Seat::dire(HeroId::AXE).east(500)])
            .at_game_time(0)
            .passive()
            .build();

    let fountain = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);
    s.hero(pudge).at(fountain).set_gold(12000);

    // Recipe alone costs 800g and refunds in full within 10s.
    s.hero(pudge).buy("item_recipe_disperser");
    assert_eq!(s.player(pudge).gold(), 11200);
    s.advance(3.s());
    let g0 = s.player(pudge).gold();
    s.hero(pudge).sell("item_recipe_disperser");
    assert_eq!(s.player(pudge).gold() - g0, 800);

    // Build Diffusal Blade (2500g) + recipe_disperser (800g) at base shop; Eaglesong (2800g) is
    // Secret Shop only -> buying at fountain is rejected, buying at Secret Shop auto-combines
    // into Disperser (total 6100g).
    s.hero(pudge)
        .buy("item_blade_of_alacrity")
        .buy("item_blade_of_alacrity")
        .buy("item_robe")
        .buy("item_recipe_diffusal_blade")
        .buy("item_recipe_disperser");
    assert!(s.view(pudge).has_item("item_diffusal_blade"));
    assert!(s.view(pudge).has_item("item_recipe_disperser"));
    s.hero(pudge)
        .try_order(Order::Buy {
            item: item("item_eagle"),
        })
        .expect_rejected(RejectReason::NotAtShop);

    s.hero(pudge).at(secret).buy("item_eagle");
    assert!(s.view(pudge).has_item("item_disperser"));

    // Within 10s grace window: disassemble returns Diffusal Blade + Eaglesong + recipe (locked).
    s.advance(4.s());
    s.hero(pudge).disassemble("item_disperser");
    assert!(!s.view(pudge).has_item("item_disperser"));
    assert!(s.view(pudge).has_item("item_diffusal_blade"));
    assert!(s.view(pudge).has_item("item_eagle"));
    assert!(s.view(pudge).has_item("item_recipe_disperser"));

    // Unlock re-combines; past 10s disassemble refused and sellback is 50% of 6100g = 3050g.
    s.hero(pudge)
        .set_combine_lock("item_diffusal_blade", false)
        .set_combine_lock("item_eagle", false)
        .set_combine_lock("item_recipe_disperser", false);
    assert!(s.view(pudge).has_item("item_disperser"));

    s.advance(11.s());
    s.hero(pudge)
        .at(fountain)
        .try_order(Order::Disassemble {
            slot: ItemSlot::of::<0>(),
        })
        .expect_rejected(RejectReason::NotDisassemblable);
    let g_sell = s.player(pudge).gold();
    s.hero(pudge).sell("item_disperser");
    assert_eq!(s.player(pudge).gold() - g_sell, 3050);
}
