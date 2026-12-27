//! What the client is told about Keen-Eyed (`item_enhancement_keen_eyed`), read off live
//! Dota 7.42a (`build 7029`) with `GetEffectiveCastRange`.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer, item};

/// Live Dota 7.42a (`build 7029`): Tier-1 Keen-Eyed (`+100` cast range) raises Blink Dagger's
/// `GetEffectiveCastRange` from `1200` to `1300`.
#[test]
#[ignore = "pv3 RED: Keen-Eyed cast range bonus is omitted from told item reach: live Blink Dagger reports 1300 with Tier-1 Keen-Eyed, dotaoss reports 1200"]
fn keen_eyed_cast_range_bonus_appears_in_told_reach() {
    let (s, [bare, keen]) = TestServer::arena([
        Seat::rad(HeroId::LION).item("item_blink"),
        Seat::rad(HeroId::LION)
            .east(300)
            .item("item_blink")
            .neutral(2, "item_brick", Some(item("item_enhancement_keen_eyed"))),
    ])
    .passive()
    .build();
    // Control: bare Blink Dagger reports 1200.
    assert_eq!(s.view(bare).item("item_blink").range().unwrap(), 1200);
    assert_eq!(s.view(keen).item("item_blink").range().unwrap(), 1300);
}
