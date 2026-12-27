//! What the client is told of Abyssal Blade beside live Dota 7.42a build 7029: a view is no `observe()`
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
#[ignore = "pv3 RED: the stun of Overwhelm is told under a name no tooltip has: live Dota 7029 shows modifier_bashed, dotaoss modifier_abyssal_blade_stun"]
fn overwhelm_is_told_as_the_bash_it_is() {
    let (mut s, [axe, sven]) = TestServer::arena([
        Seat::rad(HeroId::AXE).item("item_abyssal_blade"),
        Seat::dire(HeroId::SVEN).east(150),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(axe)
        .use_item_on("item_abyssal_blade", sven)
        .until_cast();
    s.advance(100.ms());
    s.observe(sven).stunned.assert_true();
    assert_eq!(told(&s, sven), ["modifier_bashed"]);
}
