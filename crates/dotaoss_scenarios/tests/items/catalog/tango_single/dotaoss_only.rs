//! What the client is told about Tango (Shared) (`item_tango_single`), read off live
//! Dota 7.42a (build 7029).

use dotaoss_core::effect_def;
use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Tango (Shared) told reach leaves out an Aether Lens (live: 165 -> 365; dotaoss: 165 -> 165)"]
fn tango_single_reach_includes_an_aether_lens() {
    let (mut s, [lion]) =
        TestServer::arena([Seat::rad(HeroId::LION).item("item_tango_single")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_tango_single").range();
    assert_eq!(reach(&s), 165);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 365);
}

#[test]
#[ignore = "pv3 RED: Tango heal modifier has no effect_stat row for the health regen its tooltip prints (stock: 3.5/7.0 HP/s; dotaoss: None)"]
fn tango_heal_effect_has_the_regen_row_its_tooltip_prints() {
    assert!(effect_def(Ef::TANGO_HEAL).is_some_and(|def| def.stat.is_some()));
}
