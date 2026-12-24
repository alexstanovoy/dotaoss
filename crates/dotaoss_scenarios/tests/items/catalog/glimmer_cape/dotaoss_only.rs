//! What the client is told of Glimmer Cape beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::HeroId;
use dotaoss_testkit::{DurationExt, Seat, TestServer};

#[test]
#[ignore = "pv3 RED: the icon of Glimmer Cape counts what its barrier holds, which live Dota 7029 shows on the health bar alone: live tells no count (0), dotaoss 375"]
fn glimmer_cape_shows_no_count_beside_its_barrier() {
    let (mut s, [lina, _]) = TestServer::arena([
        Seat::rad(HeroId::LINA).item("item_glimmer_cape"),
        Seat::dire(HeroId::AXE).east(500),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(lina)
        .use_item_on("item_glimmer_cape", lina)
        .until_cast();
    s.advance(100.ms());
    s.observe(lina).alive.assert_true();
    let view = s.view(lina);
    let barrier = view.barriers.first().expect("control: the barrier itself");
    assert_eq!((barrier.remaining, barrier.maximum), (375, 375));
    assert_eq!(view.effect(barrier.effect.unwrap()).unwrap().stacks, None);
}
