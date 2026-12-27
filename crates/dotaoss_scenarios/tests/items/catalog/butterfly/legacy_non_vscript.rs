//! Non-VScript shop, Secret Shop, combine-lock, disassemble, and sellback coverage for
//! Butterfly (`item_butterfly`, build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn butterfly_secret_and_home_shop_cost_5000_lock_combine_disassemble_and_sellback() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::FACELESS_VOID),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    let secret = s.secret_shop_pos(Team::Radiant);

    // Exact costs: Eaglesong (2800 Secret) + Talisman of Evasion (1300 Secret) + Quarterstaff (900 Home) = 5000.
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 6000);
    let g0 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_quarterstaff")
        .set_combine_lock("item_quarterstaff", true)
        .at(secret)
        .buy("item_eagle")
        .buy("item_talisman_of_evasion");
    assert_eq!(g0 - s.player(hero).gold(), 5000);
    // Locked Quarterstaff prevents auto-combine.
    assert!(!s.view(hero).has_item("item_butterfly"));

    // Unlocking auto-combines into Butterfly (0-cost recipe).
    s.hero(hero).set_combine_lock("item_quarterstaff", false);
    assert!(s.view(hero).has_item("item_butterfly"));
    assert!(!s.view(hero).has_item("item_eagle"));
    assert!(!s.view(hero).has_item("item_talisman_of_evasion"));
    assert!(!s.view(hero).has_item("item_quarterstaff"));

    // Within 10s grace window: disassembles into all 3 components; after 10s: NotDisassemblable.
    s.advance(3.s());
    s.hero(hero).disassemble("item_butterfly");
    assert!(!s.view(hero).has_item("item_butterfly"));
    assert!(s.view(hero).has_item("item_eagle"));
    assert!(s.view(hero).has_item("item_talisman_of_evasion"));
    assert!(s.view(hero).has_item("item_quarterstaff"));

    s.hero(hero)
        .set_combine_lock("item_eagle", false)
        .set_combine_lock("item_talisman_of_evasion", false)
        .set_combine_lock("item_quarterstaff", false);
    assert!(s.view(hero).has_item("item_butterfly"));

    s.advance(11.s());
    let slot = s.view(hero).item_slot(item("item_butterfly"));
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // Sellback after 10s -> 50% of 5000 = 2500 gold.
    let before_sell = s.player(hero).gold();
    s.hero(hero).sell("item_butterfly");
    assert!(!s.view(hero).has_item("item_butterfly"));
    assert_eq!(s.player(hero).gold() - before_sell, 2500);
}
