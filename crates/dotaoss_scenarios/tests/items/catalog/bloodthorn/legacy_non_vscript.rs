//! Non-VScript shop recipe (`item_recipe_bloodthorn` 1350 + Orchid 3275 + Oblivion Staff 1625 = 6250),
//! combine-lock, non-disassemblable rule, and 10s refund vs 50% sellback coverage for Bloodthorn
//! (`item_bloodthorn`, Dota 7.42a build 7029).

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

#[test]
fn bloodthorn_recipe_combine_sellback_and_disassemble() {
    let (mut s, [hero, _foe]) = TestServer::arena([
        Seat::rad(HeroId::ARC_WARDEN).level(6),
        Seat::dire(HeroId::PUDGE).east(1200),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(hero).at(home);
    s.set_unreliable_gold(hero, 20_000);

    // Recipe standalone costs 1350 gold and cannot be activated.
    let g0 = s.player(hero).gold();
    s.hero(hero).buy("item_recipe_bloodthorn");
    assert_eq!(g0 - s.player(hero).gold(), 1350);
    s.hero(hero)
        .try_use_item("item_recipe_bloodthorn")
        .expect_any_rejected();

    // Combine-lock on Oblivion Staff blocks auto-combine until unlocked.
    let g1 = s.player(hero).gold();
    s.hero(hero)
        .buy("item_oblivion_staff")
        .set_combine_lock("item_oblivion_staff", true)
        .buy("item_orchid");
    assert_eq!(g1 - s.player(hero).gold(), 1625 + 3275);
    assert!(!s.view(hero).has_item("item_bloodthorn"));

    // Unlock auto-combines into Bloodthorn (total cost 6250 = 3275+1625+1350).
    s.hero(hero).set_combine_lock("item_oblivion_staff", false);
    assert!(s.view(hero).has_item("item_bloodthorn"));
    assert!(!s.view(hero).has_item("item_recipe_bloodthorn"));

    // Cannot disassemble after 10s grace.
    s.advance(11.s());
    let slot = s.view(hero).slot_of(item("item_bloodthorn")).unwrap();
    s.hero(hero)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // 50% sellback = 3125 gold; 10s full refund on fresh purchase = 6250 gold.
    s.hero(hero).at(home);
    let g_sell = s.player(hero).gold();
    s.hero(hero).sell("item_bloodthorn");
    assert_eq!(s.player(hero).gold() - g_sell, 3125);

    let g_buy = s.player(hero).gold();
    s.hero(hero).buy("item_bloodthorn");
    assert_eq!(g_buy - s.player(hero).gold(), 6250);
    let g_ref = s.player(hero).gold();
    s.hero(hero).sell("item_bloodthorn");
    assert_eq!(s.player(hero).gold() - g_ref, 6250);
}
