//! Non-VScript shop cost, 10 s full-refund vs 50% sellback, and non-disassemblable checks for
//! Orb of Venom (`item_orb_of_venom`).
//!
//! `dotaoss_testkit` VScript gaps: shop economy/gold accounting and `Order::Disassemble`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::ServerKits as _;
use dotaoss_testkit::{DurationExt, TestServer};

#[test]
fn orb_of_venom_shop_cost_refund_sellback_and_not_disassemblable() {
    let (mut s, [tide, _]) = TestServer::fountain_duel(HeroId::TIDEHUNTER, HeroId::PUDGE);
    let home = s.fountain_pos(Team::Radiant);
    s.hero(tide).at(home).set_gold(5_000);

    // Pre-horn (0 passive GPM): costs exact 350 gold.
    let g0 = s.player(tide).gold();
    s.hero(tide).buy("item_orb_of_venom");
    assert_eq!(g0 - s.player(tide).gold(), 350);

    // Base component item cannot be disassembled.
    let slot = s.view(tide).item_slot("item_orb_of_venom");
    s.hero(tide)
        .try_order(Order::Disassemble { slot })
        .expect_rejected(RejectReason::NotDisassemblable);

    // Start match clock: full 350 refund inside 10 s, 50% (175) sellback after 10 s.
    s.start_game();
    s.advance(2.s());
    let g1 = s.player(tide).gold();
    s.hero(tide).sell("item_orb_of_venom");
    assert!((350..=351).contains(&(s.player(tide).gold() - g1)));

    s.hero(tide).buy("item_orb_of_venom");
    s.advance(11.s());
    let g2 = s.player(tide).gold();
    s.hero(tide).sell("item_orb_of_venom");
    assert!((175..=176).contains(&(s.player(tide).gold() - g2)));
}
