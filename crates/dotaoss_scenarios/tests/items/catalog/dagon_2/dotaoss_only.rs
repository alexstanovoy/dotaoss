//! What the client of a hero with a Dagon 2 is told, read off live Dota 7.42a (build 7029) with
//! `GetCastRange` and `GetCastRangeBonus`.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// The nuke reaches 640 and the item adds 90 to every cast of its owner, its own as well.
#[test]
#[ignore = "pv3 RED: the reach told of Dagon 2 leaves out the 90 it adds itself: live reaches 730, dotaoss tells 640"]
fn dagon_2_tells_its_reach_with_its_own_bonus() {
    let (mut s, [sven, _]) = TestServer::arena([
        Seat::rad(HeroId::SVEN)
            .item("item_dagon_2")
            .item("item_black_king_bar"),
        Seat::dire(HeroId::LION).east(900),
    ])
    .passive()
    .build();
    s.advance(300.ms());
    // Control: an item that is used on nobody reaches nowhere, whatever the bonus.
    assert_eq!(s.view(sven).item("item_black_king_bar").range().unwrap(), 0);
    assert_eq!(s.view(sven).item("item_dagon_2").range().unwrap(), 730);
}
