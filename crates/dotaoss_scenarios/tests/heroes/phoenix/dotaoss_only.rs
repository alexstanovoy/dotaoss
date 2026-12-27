//! What the client is told about Phoenix: its bar while Sun Ray burns and its Fire Spirits' counter.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

#[test]
fn stop_takes_sun_rays_slot_while_it_burns() {
    let (mut s, [phoenix]) =
        TestServer::arena([Seat::rad(HeroId::PHOENIX).level(12).learn(Ab::SUN_RAY, 4)]).build();
    let bar = |s: &TestServer| -> Vec<Ab> {
        let hero = s.view(phoenix);
        let shown = hero.abilities.iter().filter(|a| a.visible());
        shown.map(|a| a.id).collect()
    };
    let around = |third| {
        [
            Ab::ICARUS_DIVE,
            Ab::FIRE_SPIRITS,
            third,
            Ab::SUN_RAY_TOGGLE_MOVE,
            Ab::SUPERNOVA,
        ]
    };
    assert_eq!(bar(&s), around(Ab::SUN_RAY));

    s.hero(phoenix)
        .cast_on(Ab::SUN_RAY, arena_east(900))
        .until_cast();
    s.advance(500.ms());
    assert_eq!(bar(&s), around(Ab::SUN_RAY_STOP));
}

#[test]
#[ignore = "pv3 RED: the Launch button tells no charges: live 4 after the cast, dotaoss 0"]
fn launch_fire_spirit_counts_the_spirits_left() {
    let (mut s, [phoenix]) = TestServer::arena([Seat::rad(HeroId::PHOENIX)
        .level(12)
        .learn(Ab::FIRE_SPIRITS, 4)])
    .build();
    s.hero(phoenix).cast(Ab::FIRE_SPIRITS).until_cast();
    s.advance(300.ms());
    assert!(s.view(phoenix).has_effect(Ef::FIRE_SPIRIT_COUNT));
    let launch = s.view(phoenix).ability(Ab::LAUNCH_FIRE_SPIRIT).charges();
    assert_eq!(launch, 4);
}

#[test]
#[ignore = "pv3 RED: Sun Ray's told reach omits cast range bonuses: live 1400 with an Aether Lens, dotaoss 1200"]
fn sun_ray_reach_includes_an_aether_lens() {
    // Live Dota 7029 `GetEffectiveCastRange`: 1200 base, 1400 with Aether Lens.
    let (mut s, [phoenix]) =
        TestServer::arena([Seat::rad(HeroId::PHOENIX).level(12).learn(Ab::SUN_RAY, 4)]).build();
    let reach = |s: &TestServer| s.view(phoenix).ability(Ab::SUN_RAY).range();
    assert_eq!(reach(&s), Some(1200));
    s.hero(phoenix).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(1400));
}
