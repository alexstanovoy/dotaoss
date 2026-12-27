//! What a player is told of how far Scythe of Vyse reaches.

use dotaoss_proto::{HeroId, StatusFlags};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{Seat, TestServer};

#[test]
#[ignore = "pv3 RED: an item's told reach leaves out what the owner's other items add, where Dota's counts it (live act 1000; dotaoss 800)"]
fn scythe_of_vyse_tells_its_reach_with_aether_lens() {
    // Dota 7029: `GetEffectiveCastRange` 800, and 1000 with the 200 of an Aether Lens, from where
    // a target 950 units away is hexed in both games.
    let (mut s, [lion, foe]) = TestServer::arena([
        Seat::rad(HeroId::LION)
            .level(20)
            .items(["item_sheepstick", "item_aether_lens"]),
        Seat::dire(HeroId::AXE).east(950).level(20),
    ])
    .passive()
    .build();
    let from = s.view(lion).pos;
    s.hero(lion).use_item_on("item_sheepstick", foe);
    s.wait_status(foe, StatusFlags::HEXED);
    // Control: used from where Lion stood.
    assert_eq!(s.view(lion).pos, from);
    assert_eq!(s.view(lion).item("item_sheepstick").range().unwrap(), 1000);
}
