//! What the client is told about Linken's Sphere: how far Transfer Spellblock reaches in its
//! holder's hands (Dota 7.42a, build 7029).

use dotaoss_proto::HeroId;
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: Linken's Sphere ItemView cast_range omits Aether Lens bonus (live 7029 GetEffectiveCastRange 900, dotaoss 700)"]
fn sphere_reach_includes_an_aether_lens() {
    // Live Dota 7029 (`GetEffectiveCastRange`): 700 base, 900 with Aether Lens.
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).item("item_sphere")]).build();
    let reach = |s: &TestServer| s.view(lion).item("item_sphere").range().unwrap();
    assert_eq!(reach(&s), 700);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 900);
}
