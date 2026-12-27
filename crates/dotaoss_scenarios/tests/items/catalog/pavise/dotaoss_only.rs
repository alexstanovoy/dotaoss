//! What the client is told of Pavise beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the icon of Pavise counts what its barrier holds, which live Dota 7029 shows on the health bar alone: live tells no count (0), dotaoss 250"]
fn pavise_shows_no_count_beside_its_barrier() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_pavise"),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(lina).use_item_on("item_pavise", lina).until_cast();
    s.advance(100.ms());
    s.observe(lina).has_effect(Ef::PAVISE_SHIELD).assert_true();
    // Control: the barrier itself.
    assert_eq!(s.view(lina).barrier_remaining(Ef::PAVISE_SHIELD), 250);
    assert_eq!(s.view(lina).effect(Ef::PAVISE_SHIELD).unwrap().stacks, None);
}

#[test]
#[ignore = "pv3 RED: Pavise told reach omits Aether Lens cast range bonus (live GetEffectiveCastRange=1200; dotaoss view range=1000)"]
fn pavise_reach_includes_an_aether_lens() {
    let (mut s, [lina]) = TestServer::arena([Seat::rad(HeroId::LINA).item("item_pavise")]).build();
    let reach = |s: &TestServer| s.view(lina).item("item_pavise").range().unwrap();
    assert_eq!(reach(&s), 1000);
    s.hero(lina).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 1200);
}
