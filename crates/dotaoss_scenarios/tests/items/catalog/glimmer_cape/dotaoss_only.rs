//! What the client is told of Glimmer Cape beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_core::{Laying, StatDelta, effect_stat};
use dotaoss_proto::{EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, item};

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

#[test]
#[ignore = "pv3 RED: Glimmer Cape's told item reach omits cast range bonuses: live 800 with an Aether Lens, dotaoss 600"]
fn glimmer_cape_reach_includes_an_aether_lens() {
    // Live Dota 7029 `GetEffectiveCastRange`: 600 base, 800 with Aether Lens.
    let (mut s, [lion]) = TestServer::arena([Seat::rad(HeroId::LION).item("item_glimmer_cape")])
        .passive()
        .build();
    let reach = |s: &TestServer| {
        s.view(lion)
            .try_item("item_glimmer_cape")
            .unwrap()
            .range()
            .unwrap()
    };
    assert_eq!(reach(&s), 600);
    s.hero(lion).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), 800);
}

#[test]
#[ignore = "pv3 RED: Glimmer Cape active buff has no effect_stat row for its +20 flat move speed: live 20, Rust None"]
fn glimmer_cape_fade_tells_its_bonus_move_speed() {
    let laying = Laying::unbonused(0).with_item(item("item_glimmer_cape"), 1, 0);
    let told = effect_stat(Ef::GLIMMER_CAPE_FADE, &laying).map(|stat| stat.delta);
    assert_eq!(
        told,
        Some(StatDelta {
            move_speed: 20,
            ..StatDelta::ZERO
        })
    );
}
