//! Non-VScript Tier 4 neutral slot and unpurchasable/unsellable coverage for Helm of the Hivemind
//! (`item_helm_of_the_hivemind`, Dota 7.42a build 7029). The Spirit Bear and Tempest Double holder
//! counts are oracle-verified in the parent module.

use dotaoss_proto::{HeroId, ItemSlot, Order, RejectReason, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item, neutral_tier_of};

#[test]
fn helm_of_the_hivemind_tier4_unpurchasable_and_unsellable() {
    let helm = item("item_helm_of_the_hivemind");
    assert_eq!(neutral_tier_of(helm), Some(4));

    let (mut s, [ld, _foe]) = TestServer::arena([
        Seat::rad(HeroId::LONE_DRUID).neutral(4, helm, Some(item("item_enhancement_fleetfooted"))),
        Seat::dire(HeroId::PUDGE).east(800),
    ])
    .passive()
    .build();
    s.start_game();
    let home = s.fountain_stand_pos(Team::Radiant);
    s.hero(ld).at(home);
    s.set_unreliable_gold(ld, 5000);
    s.hero(ld)
        .try_order(Order::Buy { item: helm })
        .expect_any_rejected();
    s.hero(ld)
        .try_order(Order::Sell {
            slot: ItemSlot::NEUTRAL,
        })
        .expect_rejected(RejectReason::ItemRestricted);
}
