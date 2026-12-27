//! How long a spell keeps its spot in sight for the side of its caster.

use dotaoss_proto::{AbilityId as Ab, HeroId, Team};
use dotaoss_scenarios::Build as _;
use dotaoss_scenarios::helpers::fountain;
use dotaoss_testkit::{DurationExt, Seat, TestServer, arena_east};

/// Live 7029: the spot is in sight from the cast on for 5.7 s, 1.7 s to the blast and the
/// `vision_duration` of 4 s after it.
#[test]
fn a_sun_strike_keeps_its_spot_in_sight_for_four_seconds_after_the_blast() {
    let (mut s, [invoker, lina]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .at(fountain(Team::Radiant))
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)]),
        Seat::dire(HeroId::LINA).level(25).at(arena_east(900)),
    ])
    .with_fog()
    .passive()
    .build();
    for orb in [Ab::EXORT, Ab::EXORT, Ab::EXORT, Ab::INVOKE] {
        s.hero(invoker).cast(orb);
        s.advance(100.ms());
    }
    // Control: nobody of Invoker's side sees Lina, who stands 300 units from the spot.
    assert!(!s.can_see(invoker, lina));
    s.hero(invoker)
        .cast_on(Ab::SUN_STRIKE, arena_east(600))
        .until_cast();
    let seen = [1.0, 2.0, 2.0, 0.5, 0.5].map(|wait| {
        s.advance(wait.s());
        s.can_see(invoker, lina)
    });
    // After 1, 3, 5, 5.5 and 6 seconds.
    assert_eq!(seen, [true, true, true, true, false]);
}

/// Stock KV `invoker_sun_strike`: `vision_distance = 400` (`affected_by_aoe_increase = 1`),
/// `delay = 1.7`, `vision_duration = 4`. Sight is strictly bounded by 400 units both before and
/// after detonation, and widens to 460 units with Gleipnir (+60 AoE).
#[test]
fn a_sun_strike_grants_exact_400_vision_radius_pre_and_post_blast_and_scales_with_gleipnir() {
    let (mut s, [invoker, inside, outside, gleip_in, gleip_out]) = TestServer::arena([
        Seat::rad(HeroId::INVOKER)
            .level(25)
            .at(fountain(Team::Radiant))
            .skills(&[(Ab::QUAS, 7), (Ab::WEX, 7), (Ab::EXORT, 7)]),
        Seat::dire(HeroId::LINA).level(25).at(arena_east(980)), // 380u from east(600)
        Seat::dire(HeroId::LINA).level(25).at(arena_east(1020)), // 420u from east(600)
        Seat::dire(HeroId::LINA).level(25).at(arena_east(1040)), // 440u from east(600)
        Seat::dire(HeroId::LINA).level(25).at(arena_east(1080)), // 480u from east(600)
    ])
    .with_fog()
    .passive()
    .build();
    for orb in [Ab::EXORT, Ab::EXORT, Ab::EXORT, Ab::INVOKE] {
        s.hero(invoker).cast(orb);
        s.advance(100.ms());
    }
    let see =
        |s: &TestServer| [inside, outside, gleip_in, gleip_out].map(|u| s.can_see(invoker, u));
    assert_eq!(see(&s), [false; 4]);

    // Bare Sun Strike: 400u radius -> 380u visible, 420u dark (both pre-blast and post-blast).
    s.hero(invoker)
        .cast_on(Ab::SUN_STRIKE, arena_east(600))
        .until_cast();
    s.advance(800.ms()); // pre-blast (0.8s < 1.7s)
    assert_eq!(see(&s), [true, false, false, false]);
    s.advance(2.2.s()); // post-blast (3.0s, within 5.7s window)
    assert_eq!(see(&s), [true, false, false, false]);
    s.advance(3.2.s()); // expired (6.2s > 5.7s)
    assert_eq!(see(&s), [false; 4]);

    // Gleipnir (+60 AoE -> 460u): 380u, 420u, 440u visible; 480u stays dark.
    s.hero(invoker).item("item_gungir").refresh_hero(true, true);
    s.advance(100.ms());
    s.hero(invoker)
        .cast_on(Ab::SUN_STRIKE, arena_east(600))
        .until_cast();
    s.advance(800.ms());
    assert_eq!(see(&s), [true, true, true, false]);
    s.advance(2.2.s());
    assert_eq!(see(&s), [true, true, true, false]);
}
