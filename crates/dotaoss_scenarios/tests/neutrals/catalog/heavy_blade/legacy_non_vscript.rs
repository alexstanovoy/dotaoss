//! Dormant Curio +30% potency (`damage: 4% -> 5.2%` target max_mana) and non-purchasable shop
//! rule for `item_heavy_blade` (Witchbane).

use dotaoss_proto::{HeroId, ItemId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn heavy_blade_curio_5_2pct_max_mana_and_not_purchasable() {
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral_curio(
            4,
            "item_heavy_blade",
            Some(item("item_enhancement_fleetfooted")),
        ),
        Seat::dire(HeroId::LION)
            .level(1)
            .east(300)
            .items([ItemId::SOUL_BOOSTER; 2]), // 1153 max_mana -> 5.2% = 59.96 -> * 0.73575 = 44.1!
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lion).attack(foe).until_hit().stop().hold();
    let dmg = s
        .events_for(lion)
        .since(m)
        .damaged(foe)
        .by_item("item_heavy_blade")
        .total();
    assert!((43..=45).contains(&dmg), "curio heavy_blade dmg={dmg}");

    let (mut ss, [buyer, _d]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::EARTHSHAKER)]).build();
    ss.start_game();
    let home = ss.fountain_pos(Team::Radiant);
    ss.hero(buyer).at(home).set_gold(5000);
    ss.hero(buyer)
        .try_order(Order::Buy {
            item: item("item_heavy_blade"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}
