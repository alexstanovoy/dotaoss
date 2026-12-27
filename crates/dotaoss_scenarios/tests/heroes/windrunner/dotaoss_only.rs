//! What the client is told of Windranger beside live Dota 7.42a build 7029: a view is no `observe()`
//! property, so each value here was read off live by script and is quoted where it is compared.

use dotaoss_proto::{AbilityId as Ab, EffectId as Ef, HeroId};
use dotaoss_scenarios::Build as _;
use dotaoss_testkit::{DurationExt, Seat, SeatHandle, TestServer, arena_east};

/// The rows of `effect` on a hero, in order: its full length in ticks and its count.
fn rows(s: &TestServer, seat: SeatHandle, effect: Ef) -> Vec<(Option<u32>, Option<u32>)> {
    s.view(seat)
        .effects
        .iter()
        .filter(|row| row.id == effect)
        .map(|row| (row.ticks_total.map(|t| t.count()), row.stacks))
        .collect()
}

#[test]
#[ignore = "pv3 RED: every stack of Tailwind is an icon of its own, in live Dota 7029 there is one that counts: after two casts live tells one row of 2, dotaoss two of 1"]
fn tailwind_is_one_icon_with_a_count() {
    let (mut s, [windranger, axe]) = TestServer::arena([
        Seat::rad(HeroId::WINDRUNNER)
            .level(12)
            .learn(Ab::POWERSHOT, 4)
            .learn(Ab::WINDRUN, 4),
        Seat::dire(HeroId::AXE).east(600),
    ])
    .passive()
    .facing_each_other()
    .build();
    s.advance(100.ms());
    s.hero(windranger).cast(Ab::WINDRUN).until_cast();
    s.hero(windranger)
        .cast_on(Ab::POWERSHOT, arena_east(600))
        .until_cast();
    s.advance(1100.ms());
    s.observe(windranger).has_effect(Ef::TAILWIND).assert_true();
    s.observe(axe).alive.assert_true();
    assert_eq!(rows(&s, windranger, Ef::TAILWIND), [(Some(75), Some(2))]);
}

#[test]
#[ignore = "pv3 RED: Shackleshot's told reach leaves out the holder's cast range bonuses: live \
            1000 with an Aether Lens, Rust 800"]
fn windrunner_shackleshot_reach_includes_an_aether_lens() {
    let (mut s, [wr]) = TestServer::arena([Seat::rad(HeroId::WINDRUNNER)
        .level(7)
        .learn(Ab::SHACKLESHOT, 1)])
    .build();
    let reach = |s: &TestServer| s.view(wr).ability(Ab::SHACKLESHOT).range();
    // Control: bare Shackleshot reach is 800.
    assert_eq!(reach(&s), Some(800));
    s.hero(wr).item("item_aether_lens");
    s.advance(100.ms());
    assert_eq!(reach(&s), Some(1000));
}

#[test]
#[ignore = "pv3 RED: Gale Force puts no modifier row on pushed enemies: live \
            modifier_windrunner_gale_force (dur 0.50s), Rust none"]
fn windrunner_gale_force_shows_its_modifier_on_pushed_enemies() {
    let (mut s, [wr, axe]) = TestServer::arena([
        Seat::rad(HeroId::WINDRUNNER).level(12).shard(),
        Seat::dire(HeroId::AXE).east(400),
    ])
    .passive()
    .build();
    s.advance(100.ms());
    s.hero(wr)
        .cast_vector(Ab::GALE_FORCE, arena_east(400), arena_east(700))
        .until_cast();
    s.advance(500.ms());
    // Control: Gale Force pushed Axe east.
    assert!(s.view(axe).pos.x > arena_east(400).x);
    // Live Dota 7029 applies `modifier_windrunner_gale_force` (dur=0.50s) to pushed enemies.
    assert!(
        s.view(axe)
            .effects
            .iter()
            .any(|row| row.id.key() == Some("modifier_windrunner_gale_force")),
        "expected modifier_windrunner_gale_force on pushed enemy: {:?}",
        s.view(axe)
            .effects
            .iter()
            .map(|r| r.id.key())
            .collect::<Vec<_>>()
    );
}
