//! What the client is told of Ethereal Blade beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer};

/// The modifiers told on a hero, in order.
fn told(s: &TestServer, seat: SeatHandle) -> Vec<&'static str> {
    s.view(seat)
        .effects
        .iter()
        .filter_map(|row| dotaoss_core::effect_def(row.id))
        .map(|def| def.key)
        .collect()
}

#[test]
#[ignore = "pv3 RED: Ether Blast is told as the Ghost Form of a Ghost Scepter: live Dota 7029 shows modifier_item_ethereal_blade_ethereal, dotaoss modifier_ghost_state"]
fn ether_blast_is_not_told_as_the_ghost_form_of_a_ghost_scepter() {
    let (mut s, [lina, sven]) = TestServer::arena([
        Seat::rad(HeroId::LINA)
            .item("item_ethereal_blade")
            .item("item_ghost"),
        Seat::rad(HeroId::SVEN).east(300),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_ethereal_blade", sven)
        .until_cast();
    s.advance(600.ms());
    s.observe(sven).ethereal.assert_true();
    assert_eq!(told(&s, sven), ["modifier_item_ethereal_blade_ethereal"]);
}
