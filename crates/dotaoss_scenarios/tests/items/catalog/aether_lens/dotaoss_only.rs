//! What the client of a hero with an Aether Lens is told, read off live Dota 7.42a (build 7029)
//! with `GetCastRange` and `GetCastRangeBonus`.

use dotaoss_proto::{AbilityId as Ab, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

/// The reach the client is told of Force Staff and of Lion's Hex.
fn told_reach(lens: bool) -> (i32, Option<i32>) {
    let mut lion = Seat::rad(HeroId::LION)
        .learn(Ab::HEX, 1)
        .item("item_force_staff");
    if lens {
        lion = lion.item("item_aether_lens");
    }
    let (mut s, [lion, _]) = TestServer::arena([lion, Seat::dire(HeroId::SVEN).east(900)])
        .passive()
        .build();
    s.advance(300.ms());
    let view = s.view(lion);
    let hex = view.as_view().abilities.iter().find(|a| a.id == Ab::HEX);
    (
        view.item("item_force_staff").range().unwrap(),
        hex.expect("Hex is on the bar").range(),
    )
}

#[test]
#[ignore = "pv3 RED: the reach told of an item leaves out the bonuses of its owner: Force Staff reaches 750 on live with an Aether Lens, dotaoss tells 550"]
fn the_reach_of_an_item_is_told_with_the_lens() {
    assert_eq!(told_reach(false).0, 550);
    assert_eq!(told_reach(true).0, 750);
}

#[test]
#[ignore = "pv3 RED: the reach told of an ability leaves out the bonuses of its owner: Hex reaches 775 on live with an Aether Lens, dotaoss tells 575"]
fn the_reach_of_an_ability_is_told_with_the_lens() {
    assert_eq!(told_reach(false).1, Some(575));
    assert_eq!(told_reach(true).1, Some(775));
}
