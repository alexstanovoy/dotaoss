//! What the client is told of Mana Draught beside live Dota 7.42a build 7029: a view is no `observe()`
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
#[ignore = "pv3 RED: Mana Draught is told under a name no tooltip has: live Dota 7029 shows modifier_mana_draught_regeneration, dotaoss modifier_item_mana_draught_regeneration"]
fn the_draught_goes_by_the_name_its_tooltip_has() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).neutral(2, "item_mana_draught", None),
        Seat::dire(HeroId::AXE).east(1500),
    ])
    .passive()
    .build();
    s.hero(lina).set_vitals(None, Some(100));
    s.advance(100.ms());
    s.hero(lina).use_neutral().until_cast();
    s.advance(100.ms());
    s.observe(lina).alive.assert_true();
    assert_eq!(told(&s, lina), ["modifier_mana_draught_regeneration"]);
}
