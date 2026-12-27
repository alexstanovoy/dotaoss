//! Dormant Curio +30% potency (`bonus_damage: 40 -> 52`, splash magic `24 -> 31.2`) and
//! non-purchasable shop rule for `item_gunpowder_gauntlets`.

use dotaoss_proto::{HeroId, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

#[test]
fn gunpowder_gauntlets_curio_52_bonus_magic_and_not_purchasable() {
    let (mut s, [lion, primary]) = TestServer::arena([
        Seat::rad(HeroId::LION).level(1).neutral_curio(
            2,
            "item_gunpowder_gauntlets",
            Some(item("item_enhancement_mystical")),
        ),
        Seat::dire(HeroId::LION).level(1).east(300),
    ])
    .passive()
    .build();

    let m = s.checkpoint();
    s.hero(lion).attack(primary).until_hit().stop().hold();
    let dmg = s
        .events_for(lion)
        .since(m)
        .damaged(primary)
        .by_item("item_gunpowder_gauntlets")
        .total();
    // Base 40 * 0.73575 = 29; Curio 52 * 0.73575 = 38.26 -> 38..=39!
    assert!((38..=39).contains(&dmg), "curio gunpowder dmg={dmg}");

    let (mut ss, [buyer, _d]) =
        TestServer::arena([Seat::rad(HeroId::LION), Seat::dire(HeroId::EARTHSHAKER)]).build();
    ss.start_game();
    let home = ss.fountain_pos(Team::Radiant);
    ss.hero(buyer).at(home).set_gold(5000);
    ss.hero(buyer)
        .try_order(Order::Buy {
            item: item("item_gunpowder_gauntlets"),
        })
        .expect_rejected(RejectReason::UnknownItem);
}
